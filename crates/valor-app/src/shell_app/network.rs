pub(super) mod selector;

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
    map.insert(input.to_owned(), col.to_cached(now));
    if let Ok(json) = serde_json::to_string(&map) {
        if let Err(error) = db.set_kv(ZIP_ARCHIVE_CACHE_KV, &json) {
            tracing::warn!(%error, "Could not persist network data");
        }
    }
}

fn record_zip_start(
    db: &valor_core::db::Database,
    input: &str,
    archive_url: &str,
    entry_offset: u64,
    data_start: u64,
) {
    let Ok(Some(json)) = db.get_kv(ZIP_ARCHIVE_CACHE_KV) else { return };
    let Ok(mut map) = serde_json::from_str::<HashMap<String, remote_zip::CachedCollection>>(&json) else { return };
    if let Some(col) = map.get_mut(input) {
        if let Some(arch) = col.archives.iter_mut().find(|a| a.url == archive_url) {
            if arch.starts.insert(entry_offset, data_start) != Some(data_start) {
                if let Ok(next) = serde_json::to_string(&map) {
                    if let Err(error) = db.set_kv(ZIP_ARCHIVE_CACHE_KV, &next) {
                        tracing::warn!(%error, "Could not persist network data");
                    }
                }
            }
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

struct SourcePicker {
    canonical_key: String,
    title: String,
    resume_secs: f64,
    audio_only: bool,
    options: Vec<valor_ui::media_stats::MediaSourceOption>,
    probe_rx: Option<mpsc::Receiver<ProbeResult>>,
}

#[derive(Default)]
pub(super) struct Network {
    next_markers: Option<NextMarkers>,
    pending: Option<mpsc::Receiver<Outcome>>,
    archive_hint: Option<mpsc::Receiver<()>>,
    loading_zip: bool,
    zip_preview: Option<selector::ZipPreview>,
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
    pub(super) fn refresh_availability(&self, state: &mut valor_ui::shell_state::ShellState) {
        let live: std::collections::HashSet<_> = self.stream.iter()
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

    // A failed archive may serve a whole season. Keep its history and the
    // persisted links intact, but stop offering this link during this session.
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
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }
    pub(super) fn open(&mut self, input: String) {
        self.resume = None;
        self.submit(input);
    }
    // The proxy classifies the source before we decide whether a saved
    // archive entry can be resumed. Retries use exactly the same probe.
    pub(super) fn submit(&mut self, input: String) {
        self.remember = true;
        self.input = input.clone();
        self.loading_zip = remote_zip::url_hints_zip(&input) || remote_zip::split_links(&input).len() > 1;
        let (tx, rx) = mpsc::channel();
        self.archive_hint = Some(rx);
        self.entries.clear();
        self.zip_preview = selector::ZipPreview::from_link(&input);
        self.selector_ui = selector::SelectorUiState::default();
        self.opening = false;
        self.run(move || {
            remote_zip::inspect_with_archive_hint(input, || { let _ = tx.send(()); }).map(|res| match res {
                InspectedSource::Direct(d) => NetOutcome::DirectPreview(d),
                InspectedSource::List(c) => NetOutcome::List(c),
            })
        });
    }
    fn accept_probe(&mut self, outcome: Outcome) {
        if matches!(outcome, Ok(NetOutcome::DirectPreview(_))) {
            // A direct link owns its own history, even when pasted into
            // another title's archive recovery dialog.
            self.resume = None;
            self.opening = false;
        }
        if !matches!(outcome, Ok(NetOutcome::List(_))) {
            self.zip_preview = None;
        }
        self.result = Some(outcome);
    }
    pub(super) fn resuming(&self) -> bool {
        self.resume.is_some()
    }
    pub(super) fn abort_resume(&mut self) {
        if self.resume.take().is_some() {
            self.pending = None;
            self.result = None;
        }
    }
    pub(super) fn cancel_resume(&mut self) {
        self.resume = None;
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
    valor_library::parser::parse_media_filename(&name.replace('\\', "/"))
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
                && !valor_player::is_generic_or_opaque_remote_title(&parsed.title))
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
    r.tmdb_id = tmdb_id;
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
        let fp = valor_core::network_history::key(&media.url);
        let ov = self.state.tmdb_overrides.get(&fp).cloned();
        let tmdb_id = self
            .state
            .media_telemetry
            .get(&fp)
            .and_then(|t| t.tmdb_id);
        let mut r = direct_item(media, ov.as_ref(), tmdb_id);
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
            if let Some(ov) = self.state.tmdb_overrides.get(&r.fingerprint) {
                if let Some(title) = &ov.title { r.title = title.clone(); }
                r.series_name = ov.series_title.clone();
                r.season_number = ov.season_number;
                r.episode_number = ov.episode_number;
                r.year = ov.year.or(r.year);
                let tv = r.series_name.is_some();
                r.kind = if tv { "episode" } else { "movie" }.into();
                r.media_kind = Some(if tv { "series" } else { "movie" }.into());
            }
            if let Some(id) = self.state.media_telemetry.get(&r.fingerprint).and_then(|t| t.tmdb_id) {
                r.tmdb_id = Some(id);
            }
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
        // Fast path: if the local ZIP proxy is already alive for this episode,
        // start playback immediately and verify the saved link in the background.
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
            // Fast restart path: if a fresh cached ZIP index exists (within
            // retention_minutes), spawn the local proxy immediately against the
            // warm playback-v1 disk cache and verify the link in the background.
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
                    // Even a cached index may require remote local-header reads.
                    // Keep those off the UI thread and reuse normal open handling.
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
            // Reopen the saved link in the background while showing the normal
            // playback opening state — only show a dialog if validation fails.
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

    /// Maps each played URL onto its canonical media key without removing earlier
    /// URLs so users can compare saved speed & quality across all links played.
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
        // For ephemeral local ZIP/torrent proxy routes, key by the saved source URL if available.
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

    /// Probes remote source options in the background (TTFB latency + throughput)
    /// and opens a clean Source Picker modal when 2+ links exist for the same media
    /// (combining live library sources with all previously played saved link stats).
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
        // Merge in any previously played alternate URLs mapped to the same canonical media key.
        let mut seen_urls: std::collections::HashSet<String> = options
            .iter()
            .map(|o| o.url_or_path.clone())
            .collect();
        for stat in self.network.link_stats.values() {
            if !canonical_key.is_empty() && stat.canonical_key == canonical_key {
                // Hydrate live options with previously observed speed/latency stats.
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
        let (tx, rx) = mpsc::channel();
        for (idx, opt) in options.iter_mut().enumerate() {
            if opt.is_local {
                continue;
            }
            let probe_url = if opt.url_or_path.contains("/valor-zip/") {
                self.network
                    .saved
                    .get(&opt.fingerprint)
                    .map(|s| s.as_ref().split_whitespace().next().unwrap_or_default().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| opt.url_or_path.clone())
            } else {
                opt.url_or_path.clone()
            };
            if !probe_url.starts_with("http://") && !probe_url.starts_with("https://") {
                continue;
            }
            opt.probe_state = valor_ui::media_stats::SourceProbeState::Checking;
            let tx = tx.clone();
            std::thread::spawn(move || {
                let res = probe_source_speed(&probe_url);
                let _ = tx.send((idx, res));
            });
        }
        drop(tx);
        self.network.source_picker = Some(SourcePicker {
            canonical_key,
            title,
            resume_secs,
            audio_only,
            options,
            probe_rx: Some(rx),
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

        let mut chosen: Option<valor_ui::media_stats::MediaSourceOption> = None;
        let mut cancel = false;
        let accent = egui::Color32::from_rgb(229, 9, 20);
        let best_speed_idx = picker
            .options
            .iter()
            .enumerate()
            .filter_map(|(i, o)| o.speed_kbps.map(|s| (i, s)))
            .max_by_key(|&(_, s)| s)
            .map(|(i, _)| i);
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
        let modal = egui::Modal::new(egui::Id::unique("source_picker_modal"))
            .backdrop_color(egui::Color32::from_black_alpha(170))
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(20, 20, 20))
                    .stroke(egui::Stroke::new(1., egui::Color32::from_rgb(48, 48, 48)))
                    .inner_margin(egui::Margin::same(24))
                    .corner_radius(egui::CornerRadius::same(4)),
            )
            .show(ctx, |ui| {
                let w = (ctx.content_rect().width() - 72.).clamp(300., 580.);
                ui.set_width(w);
                ui.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.label(
                            egui::RichText::new("CHOOSE SOURCE")
                                .size(10.5)
                                .strong()
                                .color(accent),
                        );
                        ui.label(egui::RichText::new(&picker.title).size(19.).strong());
                        let sub = if picker.resume_secs > 0. {
                            format!(
                                "{} sources · Resume at {}:{:02}",
                                picker.options.len(),
                                picker.resume_secs as u64 / 60,
                                picker.resume_secs as u64 % 60
                            )
                        } else {
                            format!("{} sources available", picker.options.len())
                        };
                        ui.label(
                            egui::RichText::new(sub)
                                .size(12.5)
                                .color(egui::Color32::from_gray(168)),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        let (cr, resp) = ui.allocate_exact_size(egui::vec2(32., 32.), egui::Sense::click());
                        let p = ui.painter();
                        p.circle_filled(
                            cr.center(),
                            15.,
                            egui::Color32::from_gray(if resp.hovered() || resp.has_focus() { 66 } else { 38 }),
                        );
                        let c = cr.center();
                        let s = egui::Stroke::new(1.7, egui::Color32::WHITE);
                        p.line_segment([c + egui::vec2(-5., -5.), c + egui::vec2(5., 5.)], s);
                        p.line_segment([c + egui::vec2(-5., 5.), c + egui::vec2(5., -5.)], s);
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Close (Esc)")
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
                ui.add_space(12.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() * 0.55).max(200.))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        let now = chrono::Utc::now().timestamp();
                        for (i, opt) in picker.options.iter().enumerate() {
                            let is_best = best_speed_idx == Some(i) && !opt.is_local;
                            let is_last_used = last_used_idx == Some(i);
                            let saved_stat = lookup_stat(opt);
                            let last_played_unix = lookup_last_played(opt);
                            let added_unix = saved_stat.map(|s| s.added_unix).filter(|&t| t > 0);
                            let display_url = if opt.url_or_path.contains("/valor-zip/") {
                                self.network
                                    .saved
                                    .get(&opt.fingerprint)
                                    .map(|s| {
                                        s.as_ref()
                                            .lines()
                                            .map(str::trim)
                                            .find(|l| !l.is_empty())
                                            .unwrap_or_default()
                                            .to_owned()
                                    })
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| opt.url_or_path.clone())
                            } else {
                                opt.url_or_path.clone()
                            };
                            let display_host = valor_ui::media_stats::inspect_url(&display_url).host;
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 84.),
                                egui::Sense::click(),
                            );
                            let resp = resp.on_hover_text(&display_url);
                            let p = ui.painter_at(rect);
                            let fill = if resp.hovered() {
                                egui::Color32::from_rgb(42, 42, 46)
                            } else if is_best {
                                egui::Color32::from_rgb(20, 32, 26)
                            } else {
                                egui::Color32::from_rgb(26, 26, 30)
                            };
                            let stroke = if is_best {
                                egui::Stroke::new(1.2, egui::Color32::from_rgb(78, 204, 128))
                            } else if is_last_used {
                                egui::Stroke::new(1.2, egui::Color32::from_rgb(88, 156, 240))
                            } else {
                                egui::Stroke::new(1., egui::Color32::from_rgb(48, 48, 54))
                            };
                            p.rect_filled(rect, 8, fill);
                            p.rect_stroke(rect, 8, stroke, egui::StrokeKind::Inside);

                            let left_x = rect.left() + 14.;
                            let left_w = (rect.width() - 154.).max(120.);
                            // Top line: Quality + HDR + codec + size + optional LAST USED pill
                            let title_font = egui::FontId::proportional(14.5);
                            let short_title = valor_ui::ui_helpers::truncate_text_exact(
                                &p,
                                &opt.label,
                                title_font.clone(),
                                if is_last_used { (left_w - 84.).max(60.) } else { left_w },
                            );
                            let tg = p.layout_no_wrap(short_title, title_font, egui::Color32::WHITE);
                            let title_w = tg.size().x;
                            p.galley(egui::pos2(left_x, rect.top() + 12.), tg, egui::Color32::WHITE);
                            if is_last_used {
                                let badge = egui::Rect::from_min_size(
                                    egui::pos2(left_x + title_w + 10., rect.top() + 12.),
                                    egui::vec2(72., 18.),
                                );
                                p.rect_filled(badge, 4, egui::Color32::from_rgb(36, 98, 178));
                                p.text(
                                    badge.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "LAST USED",
                                    egui::FontId::proportional(9.5),
                                    egui::Color32::WHITE,
                                );
                            }
                            // Middle line: Added date + Used relative age + real host
                            let mut sub_parts = Vec::new();
                            if let Some(ts) = added_unix {
                                if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
                                    sub_parts.push(format!("Added {}", dt.format("%b %d, %Y")));
                                }
                            }
                            if let Some(t) = last_played_unix {
                                let ago = (now - t).max(0);
                                let age = if ago < 60 {
                                    "just now".into()
                                } else if ago < 3600 {
                                    format!("{}m ago", ago / 60)
                                } else if ago < 86400 {
                                    format!("{}h ago", ago / 3600)
                                } else {
                                    format!("{}d ago", ago / 86400)
                                };
                                sub_parts.push(format!("Used {age}"));
                            } else {
                                sub_parts.push("Never played".into());
                            }
                            if !display_host.is_empty() {
                                sub_parts.push(display_host);
                            } else if !opt.host.is_empty() {
                                sub_parts.push(opt.host.clone());
                            }
                            if opt.is_tokenized {
                                sub_parts.push("Tokenized".into());
                            }
                            if let Some(exp) = opt.expires_at_unix {
                                let delta = exp - now;
                                if delta <= 0 {
                                    sub_parts.push("Expired".into());
                                } else if delta < 3600 {
                                    sub_parts.push(format!("{}m left", delta / 60));
                                } else {
                                    sub_parts.push(format!("{}h left", delta / 3600));
                                }
                            }
                            let meta_font = egui::FontId::proportional(11.5);
                            let short_sub = valor_ui::ui_helpers::truncate_text_exact(
                                &p,
                                &sub_parts.join("  ·  "),
                                meta_font.clone(),
                                left_w,
                            );
                            p.text(
                                egui::pos2(left_x, rect.top() + 43.),
                                egui::Align2::LEFT_CENTER,
                                short_sub,
                                meta_font,
                                egui::Color32::from_gray(172),
                            );
                            // Bottom line: the real origin link itself
                            let url_font = egui::FontId::monospace(10.5);
                            let short_url = valor_ui::ui_helpers::truncate_text_exact(
                                &p,
                                &display_url,
                                url_font.clone(),
                                left_w,
                            );
                            p.text(
                                egui::pos2(left_x, rect.top() + 64.),
                                egui::Align2::LEFT_CENTER,
                                short_url,
                                url_font,
                                egui::Color32::from_gray(132),
                            );

                            // Right side: live speed / latency probe result
                            let right_x = rect.right() - 14.;
                            match &opt.probe_state {
                                valor_ui::media_stats::SourceProbeState::Checking => {
                                    let sr = egui::Rect::from_center_size(
                                        egui::pos2(right_x - 80., rect.center().y),
                                        egui::Vec2::splat(14.),
                                    );
                                    egui::Spinner::new().color(accent).paint_at(ui, sr);
                                    p.text(
                                        egui::pos2(right_x, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        "Testing…",
                                        egui::FontId::proportional(11.5),
                                        egui::Color32::from_gray(180),
                                    );
                                }
                                valor_ui::media_stats::SourceProbeState::Ready => {
                                    if opt.is_local {
                                        p.text(
                                            egui::pos2(right_x, rect.center().y),
                                            egui::Align2::RIGHT_CENTER,
                                            "Instant · Local",
                                            egui::FontId::proportional(12.5),
                                            egui::Color32::from_rgb(138, 224, 162),
                                        );
                                    } else {
                                        let spd = opt
                                            .speed_kbps
                                            .map(valor_ui::media_stats::fmt_speed_kbps)
                                            .unwrap_or_else(|| "Ready".into());
                                        let lat = opt
                                            .latency_ms
                                            .map(|ms| format!("{ms} ms"))
                                            .unwrap_or_default();
                                        p.text(
                                            egui::pos2(right_x, rect.center().y - 9.),
                                            egui::Align2::RIGHT_CENTER,
                                            if is_best { format!("Fastest · {spd}") } else { spd },
                                            egui::FontId::proportional(12.5),
                                            if is_best {
                                                egui::Color32::from_rgb(138, 224, 162)
                                            } else {
                                                egui::Color32::WHITE
                                            },
                                        );
                                        if !lat.is_empty() {
                                            p.text(
                                                egui::pos2(right_x, rect.center().y + 10.),
                                                egui::Align2::RIGHT_CENTER,
                                                lat,
                                                egui::FontId::proportional(11.),
                                                egui::Color32::from_gray(165),
                                            );
                                        }
                                    }
                                }
                                valor_ui::media_stats::SourceProbeState::Failed(msg) => {
                                    p.text(
                                        egui::pos2(right_x, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        msg,
                                        egui::FontId::proportional(11.5),
                                        egui::Color32::from_rgb(255, 130, 120),
                                    );
                                }
                                valor_ui::media_stats::SourceProbeState::Idle => {}
                            }

                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                chosen = Some(opt.clone());
                            }
                        }
                    });
            });
        if let Some(opt) = chosen {
            let url = opt.url_or_path;
            let secs = picker.resume_secs;
            let audio_only = picker.audio_only;
            if url.starts_with("http://") || url.starts_with("https://") {
                let matched = self
                    .state
                    .all_remote_items
                    .iter()
                    .find(|r| r.matches_stream(&url))
                    .cloned();
                let title = matched.as_ref().map(|r| r.playback_title()).unwrap_or_default();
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
        } else if !cancel && !modal.should_close() {
            self.network.source_picker = Some(picker);
        }
    }

    pub(super) fn poll_network(&mut self, parent: &egui::Ui) {
        let ctx = parent.ctx();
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
        // A metadata picker can hide dialogs but must not stall a ready stream.
        if self.matcher.is_none() {
            self.poll_source_picker(ctx);
        }
        if let Some((target, input, rx)) = self.network.bg_check.take() {
            if self.network.pending.is_some() || self.network.input != *input {
                // Never replace a newer selection with a stale verification.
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
                        // Saved link is still valid (or worker ended); keep playing uninterrupted.
                    }
                    Ok(Err(err)) => {
                        // Never wipe saved links or mark a live/warm series Unavailable
                        // from a transient background probe error.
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
        if let Some(rx) = &net.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60))
                }
                r => {
                    net.pending = None;
                    if let Some(start) = net.pending_since {
                        tracing::debug!(elapsed_ms = start.elapsed().as_millis() as u64,
                            archive = net.loading_zip, "Remote inspection complete");
                    }
                    let outcome = r.unwrap_or(Err("Unable to inspect this stream."));
                    if let Err(error) = &outcome {
                        let input = net.input.clone();
                        net.reject_saved_link(&input, error, &mut self.state);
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
                    net.opening = true;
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
        if net.pending.is_none() && net.result.is_none() {
            return;
        }
        if matches!(net.result, Some(Ok(NetOutcome::Play(_)))) {
            let Some(Ok(NetOutcome::Play(stream))) = net.result.take() else { unreachable!() };
            let url = stream.url.clone();
            let paths = stream.urls.iter().map(PathBuf::from).collect();
            let start_index = stream.index;
            if let Some((a_url, e_off, d_start)) = stream.cached_start() {
                record_zip_start(&self.db, &net.input, &a_url, e_off, d_start);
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
        if self.matcher.is_some() { return; }
        // A selected archive entry still uses the player's opening screen.
        // Initial link inspection stays in the selector through every outcome.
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
        let mut paste_retry = false;
        let mut search_tmdb = None;
        let mut apply_tmdb: Option<selector::TmdbMatchItem> = None;
        let has_tmdb_key = !self.tmdb_token.trim().is_empty();
        let modal = stream_ui::contents(parent, reduced, |ui| {
            match &net.result {
                None => {
                    cancel = if let Some(preview) = &mut net.zip_preview {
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
                    if let Some(page) = remote_zip::provider_page(&net.input) {
                        ui.hyperlink_to("Open file page in browser", page);
                    }
                    retry_open = retry;
                    paste_retry = paste_new;
                    edit = change;
                    cancel = dismiss;
                }
                Some(Ok(NetOutcome::List(a))) => {
                    let parts = a.entries.iter().map(|e| e.part + 1).max().unwrap_or_default();
                    let items: Vec<_> = a
                        .entries
                        .iter()
                        .map(|e| {
                            let info = identify(&e.name);
                            let mut detail = formatted_size(e.size);
                            if parts > 1 {
                                detail = format!("Part {} · {detail}", e.part + 1);
                            }
                            if let Some(res) = info.resolution.filter(|s| !s.is_empty()) {
                                detail.push_str(&format!(" · {res}"));
                            }
                            selector::SelectorItem {
                                raw_name: e.name.clone(),
                                display_name: info.title,
                                fingerprint: item(&e.name, e.size, String::new()).fingerprint,
                                detail,
                                supported: e.supported,
                            }
                        })
                        .collect();
                    net.selector_ui.total_bytes = a.entries.iter().map(|e|e.size).try_fold(0u64,u64::checked_add);
                    net.selector_ui.prepare(&items, &self.state, &self.positions);
                    if let Some(preview) = net.zip_preview.take() {
                        preview.reconcile(&items, &mut net.selector_ui);
                    }
                    let action = selector::show_with_tmdb(
                        ui,
                        &items,
                        parts,
                        true,
                        reduced,
                        &self.positions,
                        &mut net.remember,
                        &mut net.selector_ui,
                        &mut self.textures,
                        has_tmdb_key,
                    );
                    cancel = action.close;
                    edit = action.add_part;
                    pick = action.pick;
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
        if retry_open {
            net.submit(net.input.clone());
            return;
        }
        if paste_retry {
            match clipboard::read() {
                Ok(link) => net.submit(link),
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
                matches!(net.result, Some(Ok(NetOutcome::List(_)))),
            ));
            cancel = true;
        }
        if cancel || modal.should_close() {
            if !edit {
                net.resume = None;
            }
            net.pending = None;
            net.zip_preview = None;
            net.result = None;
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
                    let seconds = net.selector_ui.position(&self.positions, &fp)
                        .filter(|p| !p.completed).map_or(0., |p| p.position_secs);
                    net.resume = Some((fp, seconds));
                    net.opening = true;
                    let cache = self.state.settings.network_cache;
                    net.run(move || a.select_with_cache(i, cache).map(NetOutcome::from));
                }
                Some(Ok(NetOutcome::DirectPreview(media))) => {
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
                    let resume_secs = self.resume_secs_for(std::path::Path::new(&media.url));
                    self.open_remote_media(media.url, resume_secs, Some(reg));
                }
                _ => {}
            }
        }
    }
}

fn probe_source_speed(url: &str) -> Result<(u32, u32), &'static str> {
    remote_zip::probe_speed(url)
}

fn should_expire_zip_stream(retention_minutes: i32, elapsed: std::time::Duration) -> bool {
    retention_minutes <= 0
        || elapsed >= std::time::Duration::from_secs(retention_minutes as u64 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        server.join().unwrap();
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
fn remote_episode_tokens_and_movie_numbers() {
    for (name, season, ep) in [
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

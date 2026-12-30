
use crate::shell_state::TmdbSeriesInfo;
use crate::ui_kit::tokens;
use chrono::{Datelike, Duration, Local, NaiveDate};
use egui::{Color32, Context, FontId, Galley};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use valor_core::models::{MediaItem, WatchSession};

const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "avi", "ts", "mov", "webm", "m4v", "wmv", "flv", "mpg", "mpeg",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Show,
    Movie,
    Video,
}

/// One playback session retained for analytics after same-day aggregation.
#[derive(Debug, Clone)]
pub struct HistorySessionRow {
    pub session_id: String,
    pub start_time: chrono::DateTime<chrono::Local>,
    pub watched_secs: u32,
    pub start_pos_secs: u32,
    pub end_pos_secs: u32,
}

/// Watch-history entry aggregated per media fingerprint within one day.
/// `watched_secs` is accumulated playback duration this day;
/// `paused_at_secs` / `progress` come from the saved playback position
/// (latest session end), never from accumulated watch time.
#[derive(Debug, Clone)]
pub struct HistoryItem {
    pub id: u64,
    pub session_id: String,
    pub fingerprint: String,
    pub title: String,
    pub episode: Option<String>,
    pub plays: u32,
    pub watched_secs: u32,
    pub duration_secs: u32,
    pub paused_at_secs: u32,
    pub progress: f32,
    pub file_path: PathBuf,
    pub parent_folder_str: String,
    pub rating: Option<f32>,
    pub marked_done: bool,
    pub trakt_watched: bool,
    pub day: NaiveDate,
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<u32>,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    pub kind: MediaKind,
    pub overview: String,
    pub backdrop_path: Option<PathBuf>,
    pub poster_path: Option<PathBuf>,
    pub thumbnail_path: Option<PathBuf>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub source_label: String,
    pub series_key: Option<String>,
    pub last_watched: chrono::DateTime<chrono::Local>,
    pub sessions: Vec<HistorySessionRow>,
    pub episode_title: Option<String>,
}

impl HistoryItem {
    // Rows can outlive the library snapshot when a file is deleted externally.
    pub fn playback_unavailable(&self) -> Option<&'static str> {
        if self.fingerprint.starts_with("torrent-") {
            self.file_path.as_os_str().is_empty().then_some("Torrent")
        } else if valor_core::network_history::is_network(&self.fingerprint)
            || self.fingerprint.starts_with("zip-")
        {
            self.file_path.as_os_str().is_empty().then_some("Temporary")
        } else {
            (!self.file_path.is_file()).then_some("Missing")
        }
    }

    /// Resolves the playable target for Resume/Replay, keeping in-memory
    /// temporary stream links resumable until expiry and persisted torrent
    /// magnets/`.torrent` links resumable across restarts.
    pub fn resolve_resume_target(
        &self,
        live_temp_links: &HashMap<String, (String, Option<i64>)>,
        saved_torrent_links: &HashMap<String, String>,
        now_unix: i64,
    ) -> Result<PathBuf, &'static str> {
        if self.playback_unavailable().is_none() {
            return Ok(self.file_path.clone());
        }
        if saved_torrent_links.contains_key(&self.fingerprint) {
            // Multiple files share a magnet. Preserve the file index until the
            // shell has resolved the saved source into a live proxy URL.
            if let Some((hash, id)) = self.fingerprint.strip_prefix("torrent-")
                .and_then(|s| s.rsplit_once('-'))
                .filter(|(hash, id)| !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    && id.parse::<usize>().is_ok())
            {
                return Ok(PathBuf::from(format!("http://127.0.0.1:0/valor-torrent/{hash}/{id}/stream")));
            }
        }
        if let Some((url, expires_at)) = live_temp_links.get(&self.fingerprint) {
            if expires_at.is_none_or(|exp| exp > now_unix) {
                return Ok(PathBuf::from(url));
            }
            return Err("Expired");
        }
        Err(self.playback_unavailable().unwrap_or("Missing"))
    }
}

#[derive(Debug, Clone)]
pub struct DayGroup {
    pub date: NaiveDate,
    pub total_secs: u32,
    pub sessions: u32,
    pub videos: u32,
    pub items: Vec<HistoryItem>,
}

#[derive(Debug, Clone)]
pub struct MostWatchedItem {
    pub title: String,
    pub fingerprint: String,
    pub watched_secs: u32,
    pub thumbnail_path: Option<PathBuf>,
    pub backdrop_path: Option<PathBuf>,
    pub poster_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct HistoryStats {
    pub unique_items: usize,
    pub unique_items_prev: usize,
    pub total_watch_secs: u32,
    pub total_watch_secs_prev: u32,
    pub active_days_year: usize,
    pub streak_days: u32,
    pub streak_recent: Vec<bool>,
}

impl Default for HistoryStats {
    fn default() -> Self {
        Self {
            unique_items: 0,
            unique_items_prev: 0,
            total_watch_secs: 0,
            total_watch_secs_prev: 0,
            active_days_year: 0,
            streak_days: 0,
            streak_recent: vec![false; 7],
        }
    }
}

#[derive(Debug, Clone)]
pub struct HistoryDayStat {
    pub date: NaiveDate,
    pub watch_secs: u32,
    pub session_count: u32,
}

#[derive(Debug, Clone)]
pub struct HistoryState {
    pub day_groups: Vec<DayGroup>,
    pub heatmap_counts: HashMap<NaiveDate, u32>,
    pub day_stats: HashMap<NaiveDate, HistoryDayStat>,
    pub total_sessions_year: u32,
    pub total_watch_secs: u32,
    pub total_titles_logged: usize,
    pub selected_year: i32,
    pub trakt_connected: bool,
    pub stats: HistoryStats,
    pub most_watched: Vec<MostWatchedItem>,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            day_groups: Vec::new(),
            heatmap_counts: HashMap::new(),
            day_stats: HashMap::new(),
            total_sessions_year: 0,
            total_watch_secs: 0,
            total_titles_logged: 0,
            selected_year: Local::now().date_naive().year(),
            trakt_connected: false,
            stats: HistoryStats::default(),
            most_watched: Vec::new(),
        }
    }
}

pub fn parent_folder(path: &Path) -> PathBuf {
    let is_video_file = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| VIDEO_EXTENSIONS.iter().any(|v| v.eq_ignore_ascii_case(ext)));
    if is_video_file {
        // A remote server may report Windows paths to a Unix client.
        #[cfg(unix)]
        if let Some((parent, _)) = path.to_str().filter(|s| !s.contains('/'))
            .and_then(|s| s.rsplit_once('\\'))
        {
            return PathBuf::from(parent);
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                return parent.to_path_buf();
            }
        }
    }
    path.to_path_buf()
}

pub fn elide_left(
    ctx: &Context,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Arc<Galley> {
    elide(ctx, text, font, color, max_w, ElideSide::Left)
}

pub fn elide_right(
    ctx: &Context,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
) -> Arc<Galley> {
    elide(ctx, text, font, color, max_w, ElideSide::Right)
}

enum ElideSide { Left, Right }

fn elide(
    ctx: &Context,
    text: &str,
    font: FontId,
    color: Color32,
    max_w: f32,
    side: ElideSide,
) -> Arc<Galley> {
    let measure = |s: &str| -> Arc<Galley> {
        let mut job = egui::text::LayoutJob::single_section(
            s.to_owned(),
            egui::text::TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
        job.wrap.max_width = f32::INFINITY;
        job.wrap.max_rows = 1;
        ctx.fonts_mut(|f| f.layout_job(job))
    };

    let full = measure(text);
    if full.size().x <= max_w || max_w <= 8.0 {
        return full;
    }

    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if chars.is_empty() {
        return full;
    }

    if matches!(side, ElideSide::Left) {
        let mut lo = 1usize;
        let mut hi = chars.len();
        let mut best: Option<Arc<Galley>> = None;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let byte_idx = chars[mid].0;
            let candidate = format!("…{}", &text[byte_idx..]);
            let g = measure(&candidate);
            if g.size().x <= max_w {
                best = Some(g);
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        return if let Some(g) = best {
            g
        } else if let Some((last_idx, _)) = chars.last() {
            measure(&format!("…{}", &text[*last_idx..]))
        } else {
            measure("…")
        };
    }

    let mut lo = 1usize;
    let mut hi = chars.len();
    let mut best: Option<Arc<Galley>> = None;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let end_byte = if mid < chars.len() {
            chars[mid].0
        } else {
            text.len()
        };
        let candidate = format!("{}...", &text[..end_byte]);
        let g = measure(&candidate);
        if g.size().x <= max_w {
            best = Some(g);
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best.unwrap_or_else(|| measure("..."))
}

pub fn format_duration_short(secs: u32) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h {m}m")
    }
}

fn parse_title_and_episode(raw_title: &str, item: Option<&MediaItem>) -> (String, Option<String>) {
    if let Some(m) = item {
        if let (Some(s), Some(e)) = (m.season_number, m.episode_number) {
            let ep = format!("S{s:02}E{e:02}");
            let clean = raw_title
                .replace(&ep, "")
                .replace(&ep.to_lowercase(), "")
                .trim()
                .to_string();
            return (
                if clean.is_empty() {
                    m.title.clone()
                } else {
                    clean
                },
                Some(ep),
            );
        }
    }
    let upper = raw_title.to_uppercase();
    if let Some(pos) = upper.find('S') {
        let bytes = upper.as_bytes();
        if pos + 5 < bytes.len()
            && bytes[pos + 1].is_ascii_digit()
            && bytes[pos + 2].is_ascii_digit()
            && bytes[pos + 3] == b'E'
            && bytes[pos + 4].is_ascii_digit()
            && bytes[pos + 5].is_ascii_digit()
        {
            let ep = upper[pos..pos + 6].to_string();
            let clean = format!("{}{}", &raw_title[..pos], &raw_title[pos + 6..])
                .trim()
                .to_string();
            return (
                if clean.is_empty() {
                    raw_title.to_string()
                } else {
                    clean
                },
                Some(ep),
            );
        }
    }
    (raw_title.trim().to_string(), None)
}

fn series_title_from_item(item: &MediaItem) -> String {
    if let Some(series_id) = item.series_id.as_deref().filter(|s| !s.trim().is_empty()) {
        return series_id.to_string();
    }
    let title = item.title.trim();
    if let Some(pos) = title.rfind(" S") {
        let rest = &title[pos + 2..];
        if rest.chars().take(2).all(|c| c.is_ascii_digit()) {
            return title[..pos].trim().to_string();
        }
    }
    title.to_string()
}

fn classify_kind(
    item: &HistoryItem,
    has_series: bool,
    series_items_present: bool,
    is_movie: bool,
) -> MediaKind {
    if has_series || item.season_number.is_some() || item.episode.is_some() {
        return MediaKind::Show;
    }
    if is_movie {
        return MediaKind::Movie;
    }
    if series_items_present {
        return MediaKind::Video;
    }
    if item.file_path.as_os_str().is_empty() {
        MediaKind::Video
    } else {
        MediaKind::Movie
    }
}

/// Legacy sessions store positions, not an elapsed-playback counter. Bound the
/// forward position delta by elapsed time so rewinds and seeks do not become
/// hours of watched time. This remains an estimate for paused/sped-up playback.
fn session_watch_secs(session: &WatchSession, since: chrono::DateTime<chrono::Utc>) -> f64 {
    let forward = (session.end_pos_secs - session.start_pos_secs).max(0.0);
    let elapsed = (session.end_time - since).num_milliseconds().max(0) as f64 / 1000.0;
    forward.min(elapsed)
}

pub fn most_watched_in_range(groups: &[DayGroup], days: i64) -> Vec<MostWatchedItem> {
    let today = Local::now().date_naive();
    let start = today - Duration::days(days - 1);
    let mut entries: HashMap<String, MostWatchedItem> = HashMap::new();
    for group in groups.iter().filter(|g| g.date >= start && g.date <= today) {
        for item in &group.items {
            let entry = entries.entry(item.fingerprint.clone()).or_insert_with(|| MostWatchedItem {
                title: item.episode.as_ref().map(|ep| format!("{} · {ep}", item.title)).unwrap_or_else(|| item.title.clone()),
                fingerprint: item.fingerprint.clone(),
                watched_secs: 0,
                thumbnail_path: item.thumbnail_path.clone(),
                backdrop_path: item.backdrop_path.clone(),
                poster_path: item.poster_path.clone(),
            });
            entry.watched_secs = entry.watched_secs.saturating_add(item.watched_secs);
        }
    }
    let mut entries: Vec<_> = entries.into_values().filter(|e| e.watched_secs > 0).collect();
    entries.sort_by(|a, b| b.watched_secs.cmp(&a.watched_secs).then_with(|| a.title.cmp(&b.title)));
    entries.truncate(5);
    entries
}

#[allow(clippy::too_many_arguments)]
pub fn build_history_snapshot(
    sessions: &[WatchSession],
    items: &[MediaItem],
    tmdb_cache: &HashMap<String, TmdbSeriesInfo>,
    details: &HashMap<String, TmdbSeriesInfo>,
    trakt_watched_keys: &HashSet<String>,
    confirmed_marks: &HashSet<String>,
    removed_session_ids: &HashSet<String>,
    selected_year: i32,
    trakt_connected: bool,
) -> Arc<HistoryState> {
    snapshot_with_durations(sessions,items,tmdb_cache,details,trakt_watched_keys,confirmed_marks,
        removed_session_ids,selected_year,trakt_connected,&HashMap::new())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn snapshot_with_durations(
    sessions: &[WatchSession],
    items: &[MediaItem],
    tmdb_cache: &HashMap<String, TmdbSeriesInfo>,
    details: &HashMap<String, TmdbSeriesInfo>,
    trakt_watched_keys: &HashSet<String>,
    confirmed_marks: &HashSet<String>,
    removed_session_ids: &HashSet<String>,
    selected_year: i32,
    trakt_connected: bool,
    durations: &HashMap<String, u32>,
) -> Arc<HistoryState> {
    let mut item_by_fp: HashMap<&str, &MediaItem> = HashMap::with_capacity(items.len());
    for item in items {
        item_by_fp.insert(item.fingerprint.as_str(), item);
    }

    let fingerprint_series: HashSet<&str> = items
        .iter()
        .filter_map(|i| i.series_id.as_deref())
        .collect();

    let mut active_sessions: Vec<&WatchSession> = sessions
        .iter()
        .filter(|s| {
            let low = s.item_title.to_lowercase();
            !low.contains("$recycle.bin") && !low.starts_with("$r")
        })
        .collect();

    // A progress save shares its opening timestamp with every other save
    // in that playback. Sum only the time since the previous checkpoint, and
    // drop the entire play if any checkpoint in it was removed.
    active_sessions.sort_by(|a,b| (&a.fingerprint, a.start_time, a.end_time)
        .cmp(&(&b.fingerprint, b.start_time, b.end_time)));
    let mut seconds = HashMap::new();
    let mut plays = Vec::new();
    for group in active_sessions.chunk_by(|a,b| a.start_time == b.start_time && a.fingerprint == b.fingerprint) {
        if group.iter().any(|s| removed_session_ids.contains(&s.id)) {
            continue;
        }
        let mut play = (*group.last().unwrap()).clone();
        play.start_pos_secs = group[0].start_pos_secs;
        let mut since = play.start_time;
        let mut watched = 0.;
        for save in group {
            watched += session_watch_secs(save, since);
            since = save.end_time;
        }
        seconds.insert(group.last().unwrap().id.as_str(), watched.round() as u32);
        plays.push(play);
    }
    plays.sort_by_key(|s| std::cmp::Reverse((s.end_time, s.start_time)));
    let active_sessions = plays;
    let watched_time = |s: &WatchSession| seconds[s.id.as_str()];

    let find_tmdb = |title: &str| -> Option<&TmdbSeriesInfo> {
        let key = crate::shell_state::ShellState::tmdb_cache_key(title);
        if let Some(info) = tmdb_cache.get(title) {
            return Some(info);
        }
        tmdb_cache
            .iter()
            .find(|(k, _)| crate::shell_state::ShellState::tmdb_cache_key(k.as_str()) == key)
            .map(|(_, v)| v)
    };

    let today = Local::now().date_naive();
    let is_current_year = selected_year == today.year();
    let jan1 = NaiveDate::from_ymd_opt(selected_year, 1, 1).unwrap_or(today);
    let mut heatmap_counts: HashMap<NaiveDate, u32> = HashMap::new();
    let mut day_stats: HashMap<NaiveDate, HistoryDayStat> = HashMap::new();
    let mut total_sessions_year: u32 = 0;
    let mut total_watch_secs: u32 = 0;

    for s in &active_sessions {
        let d = s.start_time.with_timezone(&Local).date_naive();
        let watched = watched_time(s);
        total_watch_secs = total_watch_secs.saturating_add(watched);
        let stat = day_stats.entry(d).or_insert(HistoryDayStat {
            date: d,
            watch_secs: 0,
            session_count: 0,
        });
        stat.watch_secs = stat.watch_secs.saturating_add(watched);
        stat.session_count = stat.session_count.saturating_add(1);

        let in_range = if is_current_year {
            d >= jan1 && d <= today
        } else {
            d.year() == selected_year
        };
        if in_range {
            *heatmap_counts.entry(d).or_insert(0) += 1;
            total_sessions_year += 1;
        }
    }

    let last30_start = today - Duration::days(29);
    let prev30_start = today - Duration::days(59);
    let prev30_end = today - Duration::days(30);
    let mut unique_now: HashSet<&str> = HashSet::new();
    let mut unique_prev: HashSet<&str> = HashSet::new();
    let mut watch_now: u32 = 0;
    let mut watch_prev: u32 = 0;
    for s in &active_sessions {
        let d = s.start_time.with_timezone(&Local).date_naive();
        if d >= last30_start && d <= today {
            unique_now.insert(s.fingerprint.as_str());
            watch_now = watch_now.saturating_add(
                watched_time(s)
            );
        } else if d >= prev30_start && d <= prev30_end {
            unique_prev.insert(s.fingerprint.as_str());
            watch_prev = watch_prev.saturating_add(
                watched_time(s)
            );
        }
    }

    let mut streak_days: u32 = 0;
    let mut cursor = today;
    if day_stats.contains_key(&cursor) {
        while day_stats.contains_key(&cursor) {
            streak_days = streak_days.saturating_add(1);
            cursor -= Duration::days(1);
        }
    } else {
        cursor = today - Duration::days(1);
        while day_stats.contains_key(&cursor) {
            streak_days = streak_days.saturating_add(1);
            cursor -= Duration::days(1);
        }
    }
    let streak_recent: Vec<bool> = (0..7u32)
        .rev()
        .map(|back| day_stats.contains_key(&(today - Duration::days(back as i64))))
        .collect();
    let active_days_year = heatmap_counts.len();

    let stats = HistoryStats {
        unique_items: unique_now.len(),
        unique_items_prev: unique_prev.len(),
        total_watch_secs: watch_now,
        total_watch_secs_prev: watch_prev,
        active_days_year,
        streak_days,
        streak_recent,
    };

    let mut groups_map: HashMap<NaiveDate, Vec<HistoryItem>> = HashMap::new();
    let mut day_fp_index: HashMap<(NaiveDate, String), usize> = HashMap::new();
    let mut most_map: HashMap<String, MostWatchedItem> = HashMap::new();

    for (idx, s) in active_sessions.iter().enumerate() {
        let day = s.start_time.with_timezone(&Local).date_naive();
        let network = valor_core::network_history::is_network(&s.fingerprint)
            || s.fingerprint.starts_with("zip-")
            || s.fingerprint.starts_with("torrent-");
        // A title alone cannot identify a deleted episode or a replacement file.
        let media = item_by_fp.get(s.fingerprint.as_str()).copied();
        let (title, episode) = parse_title_and_episode(&s.item_title, media);
        let watched = watched_time(s);

        let duration = media.map(|m| m.duration.max(0.0).round() as u32).filter(|d| *d > 0)
            .or_else(|| durations.get(&s.fingerprint).copied()).unwrap_or(0);
        let paused = s.end_pos_secs.max(0.0).round() as u32;
        let progress = if duration > 0 { (paused as f32 / duration as f32).clamp(0.0, 1.0) } else { 0.0 };
        let started_local = s.start_time.with_timezone(&Local);

        let most = most_map
            .entry(s.fingerprint.clone())
            .or_insert_with(|| MostWatchedItem {
                title: episode.as_ref().map(|ep| format!("{title} · {ep}")).unwrap_or_else(|| title.clone()),
                fingerprint: s.fingerprint.clone(),
                watched_secs: 0,
                thumbnail_path: None,
                backdrop_path: None,
                poster_path: None,
            });
        most.watched_secs = most.watched_secs.saturating_add(watched);

        let day_items = groups_map.entry(day).or_default();
        let key = (day, s.fingerprint.clone());
        if let Some(&existing_idx) = day_fp_index.get(&key) {
            let existing = &mut day_items[existing_idx];
            existing.watched_secs = existing.watched_secs.saturating_add(watched);
            existing.plays = existing.plays.saturating_add(1);
            existing.duration_secs = existing.duration_secs.max(duration);
            existing.progress = if existing.duration_secs > 0 {
                (existing.paused_at_secs as f32 / existing.duration_secs as f32).clamp(0.0, 1.0)
            } else { 0.0 };
            existing.marked_done = existing.marked_done || existing.progress >= 0.90;
            existing.sessions.push(HistorySessionRow {
                session_id: s.id.clone(),
                start_time: started_local,
                watched_secs: watched,
                start_pos_secs: s.start_pos_secs.max(0.0).round() as u32,
                end_pos_secs: paused,
            });
            continue;
        }

        let file_path = if network && valor_core::network_history::reusable(&s.fingerprint) {
            PathBuf::from(&s.fingerprint)
        } else {
            media.filter(|m| !m.is_missing).map(|m| PathBuf::from(&m.file_path)).unwrap_or_default()
        };
        let parent_folder_str = if network || file_path.as_os_str().is_empty() {
            String::new()
        } else {
            parent_folder(&file_path).to_string_lossy().to_string()
        };

        let title_key = crate::shell_state::ShellState::tmdb_cache_key(&title);
        let info = details.get(&s.fingerprint).or_else(|| tmdb_cache
            .iter()
            .find(|(k, _)| crate::shell_state::ShellState::tmdb_cache_key(k.as_str()) == title_key)
            .map(|(_, info)| info));
        let rating = info
            .map(|i| i.vote_average)
            .filter(|r| *r > 0.0)
            .or_else(|| info.and_then(|i| i.imdb_rating).filter(|r| *r > 0.0));
        let series_key = media
            .map(series_title_from_item)
            .filter(|k| !k.trim().is_empty());
        let info_for_series = details.get(&s.fingerprint).or_else(|| series_key.as_deref().and_then(find_tmdb)).or(info);
        let backdrop_path = info_for_series.and_then(|i| i.backdrop_path.clone());
        let poster_path = info_for_series.and_then(|i| i.poster_path.clone());
        let imdb_id = info_for_series.and_then(|i| i.imdb_id.clone());
        let tmdb_id = info_for_series
            .map(|i| i.tmdb_id)
            .filter(|id| *id > 0)
            .map(|id| id as u32);
        let season_number = media.and_then(|m| m.season_number);
        let episode_number = media.and_then(|m| m.episode_number);
        let (derived_season, derived_episode) = parse_episode_nums(episode.as_deref());
        let season_number = season_number.or(derived_season);
        let episode_number = episode_number.or(derived_episode);
        let episode_detail = season_number.zip(episode_number)
            .and_then(|key| info_for_series?.episode_details.get(&key));
        let overview = episode_detail.map(|detail| &detail.overview)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| info_for_series.map(|info| &info.overview)).cloned().unwrap_or_default();
        let episode_title = match (season_number, episode_number) {
            (Some(s_num), Some(e_num)) => info_for_series.and_then(|i| {
                i.episode_titles
                    .get(&(s_num, e_num))
                    .cloned()
                    .filter(|t| !t.trim().is_empty())
            }),
            _ => None,
        };
        let width = media.and_then(|m| m.width).filter(|w| *w > 0);
        let height = media.and_then(|m| m.height).filter(|h| *h > 0);
        let video_codec = media
            .and_then(|m| m.video_codec.clone())
            .filter(|c| !c.trim().is_empty());
        let audio_codec = media
            .and_then(|m| m.audio_codec.clone())
            .filter(|c| !c.trim().is_empty());
        let source_label = if network {
            "Network".to_owned()
        } else {
            media.map(|m| format_source_label(&m.file_path, width, height)).unwrap_or_default()
        };
        let has_series = series_key
            .as_deref()
            .map(|k| fingerprint_series.contains(k))
            .unwrap_or(false)
            || info_for_series
                .map(|i| i.media_type.eq_ignore_ascii_case("tv"))
                .unwrap_or(false);
        let scratch = HistoryItem {
            id: idx as u64 + 1,
            session_id: s.id.clone(),
            fingerprint: s.fingerprint.clone(),
            title: title.clone(),
            episode: episode.clone(),
            plays: 1,
            watched_secs: watched,
            duration_secs: duration,
            paused_at_secs: paused,
            progress,
            file_path,
            parent_folder_str,
            rating,
            marked_done: false,
            trakt_watched: false,
            day,
            imdb_id,
            tmdb_id,
            season_number,
            episode_number,
            kind: MediaKind::Movie,
            overview,
            backdrop_path,
            poster_path,
            thumbnail_path: None,
            width,
            height,
            video_codec,
            audio_codec,
            source_label,
            series_key: series_key.clone(),
            last_watched: started_local,
            sessions: Vec::new(),
            episode_title,
        };
        let kind = match media.and_then(|m| m.peer_metadata).map(|m| m.category) {
            Some(valor_core::models::MediaCategory::Series) => MediaKind::Show,
            Some(valor_core::models::MediaCategory::Movie) => MediaKind::Movie,
            Some(valor_core::models::MediaCategory::OtherMedia) => MediaKind::Video,
            None => classify_kind(&scratch, has_series, false, false),
        };
        let thumbnail_path = crate::media_pages::thumbnail_path(&s.fingerprint);
        let marked_done = (network && s.completed) || confirmed_marks.contains(&s.fingerprint) || progress >= 0.90;
        let matches_trakt = |id: &str| match season_number.zip(episode_number) {
            Some((season, episode)) => trakt_watched_keys.contains(&format!("episode:{id}:{season}:{episode}")),
            None => trakt_watched_keys.contains(id),
        };
        let trakt_watched_flag = confirmed_marks.contains(&s.fingerprint)
            || trakt_watched_keys.contains(&s.fingerprint)
            || matches_trakt(&title.to_lowercase())
            || tmdb_id.is_some_and(|id| matches_trakt(&format!("tmdb:{id}")));
        let item = HistoryItem {
            kind,
            thumbnail_path,
            marked_done,
            trakt_watched: trakt_watched_flag,
            sessions: vec![HistorySessionRow {
                session_id: s.id.clone(),
                start_time: started_local,
                watched_secs: watched,
                start_pos_secs: s.start_pos_secs.max(0.0).round() as u32,
                end_pos_secs: paused,
            }],
            ..scratch
        };

        if most.thumbnail_path.is_none() {
            most.thumbnail_path = item.thumbnail_path.clone();
        }
        if most.backdrop_path.is_none() {
            most.backdrop_path = item.backdrop_path.clone();
        }
        if most.poster_path.is_none() {
            most.poster_path = item.poster_path.clone();
        }

        day_fp_index.insert(key, day_items.len());
        day_items.push(item);
    }

    let mut day_groups: Vec<DayGroup> = groups_map
        .into_iter()
        .map(|(date, items)| {
            let total_secs: u32 = items.iter().map(|i| i.watched_secs).sum();
            let sessions: u32 = items.iter().map(|i| i.plays).sum();
            let videos = items.len() as u32;
            DayGroup {
                date,
                total_secs,
                sessions,
                videos,
                items,
            }
        })
        .collect();

    day_groups.sort_by_key(|item| std::cmp::Reverse(item.date));
    for group in &mut day_groups {
        group.items.sort_by_key(|item| std::cmp::Reverse(item.last_watched));
    }

    let mut most_watched: Vec<MostWatchedItem> = most_map.into_values().collect();
    most_watched.sort_by_key(|item| std::cmp::Reverse(item.watched_secs));
    most_watched.truncate(5);

    let _ = tokens::ACCENT;
    Arc::new(HistoryState {
        day_groups,
        heatmap_counts,
        day_stats,
        total_sessions_year,
        total_watch_secs,
        total_titles_logged: active_sessions.len(),
        selected_year,
        trakt_connected,
        stats,
        most_watched,
    })
}

fn parse_episode_nums(episode: Option<&str>) -> (Option<u32>, Option<u32>) {
    let Some(ep) = episode else { return (None, None) };
    let upper = ep.trim().to_uppercase();
    let Some(pos) = upper.find('S') else { return (None, None) };
    let rest = &upper[pos + 1..];
    let mut season_digits = String::new();
    let mut chars = rest.chars().peekable();
    for c in chars.by_ref() {
        if c.is_ascii_digit() {
            season_digits.push(c);
        } else {
            break;
        }
    }
    if season_digits.is_empty() || chars.next() != Some('E') {
        return (None, None);
    }
    let mut ep_digits = String::new();
    for c in chars {
        if c.is_ascii_digit() {
            ep_digits.push(c);
        } else {
            break;
        }
    }
    (
        season_digits.parse().ok(),
        ep_digits.parse().ok(),
    )
}

fn format_source_label(file_path: &str, width: Option<u32>, height: Option<u32>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let (Some(w), Some(h)) = (width, height) {
        let label = if h >= 2160 {
            "2160p"
        } else if h >= 1080 {
            "1080p"
        } else if h >= 720 {
            "720p"
        } else if w >= 3840 {
            "2160p"
        } else if w >= 1920 {
            "1080p"
        } else if w >= 1280 {
            "720p"
        } else {
            return String::new();
        };
        parts.push(label.to_string());
    }
    let lower = file_path.to_lowercase();
    if lower.contains("web-dl") || lower.contains("webdl") {
        parts.push("WEB-DL".to_string());
    } else if lower.contains("webrip") {
        parts.push("WEBRip".to_string());
    } else if lower.contains("bluray") || lower.contains("blu-ray") {
        parts.push("BluRay".to_string());
    } else if lower.contains("hdtv") {
        parts.push("HDTV".to_string());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput};

    #[test]
    fn test_parent_folder_variants() {
        let f = Path::new(r"F:\Presumed.Innocent.S01.Com\Presumed.Innocent.S01E01.mkv");
        assert_eq!(parent_folder(f), PathBuf::from(r"F:\Presumed.Innocent.S01.Com"));
        let d = Path::new(r"F:\movies\Kdrama\stranger s1 2017");
        assert_eq!(parent_folder(d), PathBuf::from(r"F:\movies\Kdrama\stranger s1 2017"));
        let r = Path::new(r"/");
        assert_eq!(parent_folder(r), PathBuf::from(r"/"));
        let unc = Path::new(r"\\NAS\Media\Movie.mp4");
        assert_eq!(parent_folder(unc), PathBuf::from(r"\\NAS\Media"));
        let long_name = "a".repeat(100);
        let long_path = PathBuf::from(format!(r"F:\{long_name}\video.mkv"));
        assert_eq!(parent_folder(&long_path), PathBuf::from(format!(r"F:\{long_name}")));
    }

    #[test]
    fn test_elide_left_keeps_rightmost_segments() {
        let ctx = Context::default();
        ctx.begin_pass(RawInput::default());
        let font = FontId::monospace(11.5);
        let long_path = r"F:\Presumed.Innocent.S01.2160p.ATVP.WEB-DL\Kdrama\stranger s1 2017";
        let g = elide_left(&ctx, long_path, font, Color32::WHITE, 180.0);
        assert!(g.size().x <= 215.0);
        let rendered: String = g.rows.iter().map(|r| r.text()).collect();
        assert!(rendered.starts_with('…') && rendered.ends_with("stranger s1 2017"));
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
    }

    #[test]
    fn test_elide_right_keeps_start_and_ends_with_dots() {
        let ctx = Context::default();
        ctx.begin_pass(RawInput::default());
        let font = FontId::monospace(11.5);
        let long_path = r"F:\Presumed.Innocent.S01.2160p.ATVP.WEB-DL\Kdrama\stranger s1 2017";
        let g = elide_right(&ctx, long_path, font, Color32::WHITE, 210.0);
        assert!(g.size().x <= 215.0);
        let rendered: String = g.rows.iter().map(|r| r.text()).collect();
        assert!(rendered.starts_with(r"F:\Presumed") && rendered.ends_with("..."));
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
    }

    #[test]
    fn test_format_duration_short() {
        assert_eq!(format_duration_short(4), "4s");
        assert_eq!(format_duration_short(24), "24s");
        assert_eq!(format_duration_short(480), "8m");
        assert_eq!(format_duration_short(5100), "1h 25m");
        assert_eq!(format_duration_short(7200), "2h 0m");
    }
}

#[cfg(test)]
mod watch_time_tests {
    use super::*;

    fn session(start: f64, end: f64, elapsed: i64) -> WatchSession {
        let now = chrono::Utc::now();
        WatchSession {
            id: "session".into(), fingerprint: "episode".into(), collection_id: None,
            item_title: "Made in Korea S01E04".into(),
            start_time: now - Duration::seconds(elapsed), end_time: now,
            start_pos_secs: start, end_pos_secs: end, completed: false, stopped_early: true,
        }
    }

    #[test]
    fn trakt_row_shows_pending_until_confirmed() {
        use crate::history::{row, trakt::TraktSyncEvent};
        use egui::{pos2, vec2, Event, PointerButton, Pos2, Rect};
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut textures = crate::texture_cache::LruTextureCache::new();
        let mut shell = crate::shell_state::ShellState::new();
        let session = session(0., 45., 45);
        let mut frame = |shell: &crate::shell_state::ShellState, click: Option<(Pos2, bool)>| {
            let state = &shell.history_ui;
            let snap = build_history_snapshot(
                std::slice::from_ref(&session),
                &[],
                &HashMap::new(),
                &HashMap::new(),
                &state.trakt.watched_keys,
                &state.trakt.confirmed_marks,
                &HashSet::new(),
                Local::now().year(),
                true,
            );
            let item = &snap.day_groups[0].items[0];
            let mut result = row::RowOutcome::None;
            let events = click
                .map(|(pos, pressed)| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Default::default(),
                        },
                    ]
                })
                .unwrap_or_default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 700.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let rect = Rect::from_min_size(
                        pos2(30., 30.),
                        vec2(1100., row::measure_row_height(1.)),
                    );
                    result = row::render_history_row(shell, ui, &mut textures, rect, item, true, 1.);
                },
            );
            out.textures_delta.clear();
            let check = out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Circle(c) if c.radius == 8.5 || c.fill == row::SUCCESS => Some((c.center, c.fill)),
                _ => None,
            });
            (result, check)
        };
        let (pos, fill) = frame(&shell, None).1.unwrap();
        assert_ne!(fill, row::SUCCESS);
        for (dx, info) in [(-80., true), (-40., false)] {
            let point = pos + vec2(dx, 0.);
            frame(&shell, Some((point, true)));
            let out = frame(&shell, Some((point, false))).0;
            match out {
                row::RowOutcome::OpenDetails(fp) if info => assert_eq!(fp, session.fingerprint),
                row::RowOutcome::ToggleBookmark(fp) if !info => assert_eq!(fp, session.fingerprint),
                _ => panic!("unexpected icon action {out:?}"),
            }
        }
        frame(&shell, Some((pos, true)));
        let row::RowOutcome::MarkTrakt(payload) = frame(&shell, Some((pos, false))).0 else {
            panic!("missing watch action")
        };
        let fp = payload.fingerprint.clone();
        assert!(matches!(
            shell.history_ui.request_watch(payload.clone(), false),
            crate::shell::ShellAction::MarkTraktWatched(_)
        ));
        assert_eq!(
            shell.history_ui.request_watch(payload, false),
            crate::shell::ShellAction::None
        );
        let pending = frame(&shell, None).1;
        assert!(pending.is_none());
        frame(&shell, Some((pos, true)));
        assert!(matches!(
            frame(&shell, Some((pos, false))).0,
            row::RowOutcome::None
        ));
        shell.history_ui
            .trakt
            .apply_event(TraktSyncEvent::MarkSucceeded { fingerprint: fp });
        assert_eq!(frame(&shell, None).1.unwrap().1, row::SUCCESS);
    }

    #[test]
    fn history_retains_artwork_after_removal_and_accepts_archive_routes() {
        let play = session(0., 45., 45);
        let mut details = HashMap::new();
        details.insert(play.fingerprint.clone(), TmdbSeriesInfo {
            poster_path: Some("poster.jpg".into()),
            overview: "Retained overview".into(),
            ..Default::default()
        });
        let snap = build_history_snapshot(&[play], &[], &HashMap::new(), &details,
            &HashSet::new(), &HashSet::new(), &HashSet::new(), Local::now().year(), false);
        let mut row = snap.day_groups[0].items[0].clone();
        assert_eq!(row.overview,"Retained overview");
        assert_eq!(row.poster_path,Some("poster.jpg".into()));
        assert_eq!(row.playback_unavailable(),Some("Missing"));
        row.fingerprint="zip-episode".into();
        row.file_path="http://127.0.0.1:0/valor-zip/zip-episode".into();
        assert_eq!(row.playback_unavailable(),None);
    }

    #[test]
    fn deleted_file_keeps_history_but_disables_playback() {
        let snapshot = build_history_snapshot(&[session(0., 45., 45)], &[], &HashMap::new(), &HashMap::new(),
            &HashSet::new(), &HashSet::new(), &HashSet::new(), Local::now().year(), false);
        let mut item = snapshot.day_groups[0].items[0].clone();
        assert_eq!(item.paused_at_secs, 45);
        assert_eq!(item.playback_unavailable(), Some("Missing"));
        item.file_path = std::env::current_exe().unwrap();
        assert_eq!(item.playback_unavailable(), None);
        item.file_path = item.file_path.join("missing.mkv");
        assert_eq!(item.playback_unavailable(), Some("Missing"));
    }

    #[test]
    fn remote_history_link_opens_the_source_and_keeps_credentials_offscreen() {
        use egui::{pos2, vec2, Event, PointerButton, Rect};
        let mut play = session(0., 45., 45);
        play.fingerprint = "zip-test".into();
        let snap = snapshot_with_durations(&[play], &[], &HashMap::new(), &HashMap::new(),
            &HashSet::new(), &HashSet::new(), &HashSet::new(), Local::now().year(), false,
            &[("zip-test".into(), 90)].into());
        let item = &snap.day_groups[0].items[0];
        assert_eq!(item.progress, 0.5);
        let url = "https://example.org/movie.zip?token=private";
        let mut state = crate::shell_state::ShellState::new();
        state.history_zip_links.insert("zip-test".into(), Arc::new(url.to_owned()));
        let ctx = egui::Context::default();
        let pos = pos2(20.,20.);
        let mut opened = Vec::new();
        for frame in 0..3 {
            let mut input = egui::RawInput::default();
            input.events.push(Event::PointerMoved(pos));
            if frame > 0 {
                input.events.push(Event::PointerButton {pos, button:PointerButton::Primary,
                    pressed:frame==1, modifiers:Default::default()});
            }
            let mut out = ctx.run_ui(input, |ui| {
                opened.extend(super::super::source_links(ui, &state, item, Rect::from_min_size(pos2(10.,10.),vec2(430.,20.)),Color32::WHITE));
            });
            out.textures_delta.clear();
            assert!(!out.shapes.iter().any(|s|matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("private"))));
        }
        assert_eq!(opened, [url]);
    }

    #[test]
    fn network_history_restores_only_reusable_links() {
        for url in ["https://example.org/video?id=42", "https://example.org/video?expires=20"] {
            let mut stream = session(0., 45., 45);
            stream.fingerprint = url.into();
            let snapshot = build_history_snapshot(&[stream], &[], &HashMap::new(), &HashMap::new(),
                &HashSet::new(), &HashSet::new(), &HashSet::new(), Local::now().year(), false);
            let item = &snapshot.day_groups[0].items[0];
            assert_eq!(item.paused_at_secs, 45);
            assert_eq!(item.file_path.to_str(), Some(if url.contains("expires") { "" } else { url }));
        assert!(item.parent_folder_str.is_empty());
        }
    }

    #[test]
    fn temporary_link_remains_resumable_until_expiry() {
        let mut stream = session(0., 45., 45);
        stream.fingerprint = "temporary-stream:abc123".into();
        let snapshot = build_history_snapshot(
            &[stream],
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            Local::now().year(),
            false,
        );
        let item = &snapshot.day_groups[0].items[0];
        let mut live = HashMap::new();
        let mut torrents = HashMap::new();
        assert_eq!(item.resolve_resume_target(&live, &torrents, 1_000), Err("Temporary"));
        live.insert(
            "temporary-stream:abc123".into(),
            ("https://example.org/v.mp4?exp=2000".into(), Some(2_000)),
        );
        assert_eq!(
            item.resolve_resume_target(&live, &torrents, 1_500),
            Ok(PathBuf::from("https://example.org/v.mp4?exp=2000"))
        );
        assert_eq!(item.resolve_resume_target(&live, &torrents, 2_000), Err("Expired"));
        live.insert(
            "temporary-stream:abc123".into(),
            ("https://example.org/v.mp4?token=abc".into(), None),
        );
        assert_eq!(
            item.resolve_resume_target(&live, &torrents, 9_999),
            Ok(PathBuf::from("https://example.org/v.mp4?token=abc"))
        );

        let mut t = session(0., 120., 120);
        t.fingerprint = "torrent-deadbeef-0".into();
        let tsnap = build_history_snapshot(
            &[t],
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            Local::now().year(),
            false,
        );
        let titem = &tsnap.day_groups[0].items[0];
        assert_eq!(titem.playback_unavailable(), Some("Torrent"));
        torrents.insert(
            "torrent-deadbeef-0".into(),
            "magnet:?xt=urn:btih:deadbeef".into(),
        );
        assert_eq!(
            titem.resolve_resume_target(&live, &torrents, 1_000),
            Ok(PathBuf::from("http://127.0.0.1:0/valor-torrent/deadbeef/0/stream"))
        );
        let mut second = titem.clone();
        second.fingerprint = "torrent-deadbeef-7".into();
        torrents.insert(second.fingerprint.clone(), torrents[&titem.fingerprint].clone());
        let target = second.resolve_resume_target(&live, &torrents, 1_000).unwrap();
        let (hash, file, _) = valor_cast::torrent::parse_stream_url(target.to_str().unwrap()).unwrap();
        assert_eq!((hash.as_str(), file), ("deadbeef", 7));
    }

    #[test]
    fn seeks_and_rewinds_do_not_inflate_watch_time() {
        let watch = |s: &WatchSession| session_watch_secs(s, s.start_time).round() as u32;
        assert_eq!(watch(&session(3600.0, 0.0, 10)), 0);
        assert_eq!(watch(&session(0.0, 3600.0, 10)), 10);
        assert_eq!(watch(&session(60.0, 90.0, 35)), 30);
    }

    #[test]
    fn checkpoints_count_as_one_opening_and_keep_latest_position() {
        let first = session(0., 20., 20);
        let mut saves = vec![];
        for i in 0..288 {
            let mut s = first.clone();
            s.id = i.to_string();
            s.end_time += Duration::seconds(i * 20);
            s.start_pos_secs = (i * 20) as f64;
            s.end_pos_secs = s.start_pos_secs + 20.;
            saves.push(s);
        }
        let snap = build_history_snapshot(&saves, &[], &HashMap::new(), &HashMap::new(),
            &HashSet::new(), &HashSet::new(), &HashSet::new(), first.start_time.with_timezone(&Local).year(), false);
        let day = &snap.day_groups[0];
        assert_eq!(day.sessions, 1);
        assert_eq!(day.items[0].plays, 1);
        assert_eq!(day.items[0].sessions.len(), 1);
        assert_eq!(day.items[0].paused_at_secs, 5760);
        assert_eq!(day.total_secs, 5760);
    }

    #[test]
    fn repeated_sessions_keep_latest_resume_and_distinct_episode_labels() {
        let mut earlier = session(0.0, 60.0, 60);
        earlier.id = "earlier".into();
        earlier.start_time -= Duration::minutes(5);
        earlier.end_time -= Duration::minutes(5);
        let latest = session(0.0, 10.0, 10);
        let snapshot = build_history_snapshot(&[earlier, latest], &[], &HashMap::new(), &HashMap::new(),
            &HashSet::new(), &HashSet::new(), &HashSet::new(), Local::now().year(), false);
        let item = &snapshot.day_groups[0].items[0];
        assert_eq!(item.watched_secs, 70);
        assert_eq!(item.paused_at_secs, 10);
        assert_eq!(item.plays, 2);
        let most = most_watched_in_range(&snapshot.day_groups, 30);
        assert_eq!(most.len(), 1);
        assert!(most[0].title.contains("S01E04"));
        let mut older = snapshot.day_groups.clone();
        older[0].date = Local::now().date_naive() - Duration::days(45);
        assert!(most_watched_in_range(&older, 30).is_empty());
        assert_eq!(most_watched_in_range(&older, 90).len(), 1);
    }
}

use crate::shell_state::{ServerMediaItem, TmdbSeriesInfo};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use valor_core::models::{Bookmark, MediaItem, PlaybackPosition};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SeriesSource {
    #[default]
    Local,
    ValorPeer,
    Jellyfin,
    Plex,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct EpisodeInfo {
    pub id: String,
    #[serde(default)]
    pub fingerprint: String,
    pub number: u32,
    pub title: String,
    pub description: String,
    pub thumbnail_url: Option<String>,
    pub duration: f64,
    pub resume_position: f64,
    pub watched_fraction: f32,
    pub is_current: bool,
    /// False when this episode is only known from TMDB metadata and the
    /// file is not present locally (or on the connected server). The UI
    /// still lists it — greyed out, "Not downloaded" — but must not
    /// offer it for playback. Defaults to false for old serialized
    /// data; builders always set it explicitly.
    #[serde(default)]
    pub is_available: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SeasonInfo {
    pub season_number: u32,
    pub title: String,
    pub episodes: Vec<EpisodeInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SeriesData {
    pub series_title: String,
    pub current_season: u32,
    pub current_episode_number: u32,
    pub current_episode_title: String,
    pub current_episode_description: String,
    pub seasons: Vec<SeasonInfo>,
    pub next_episode: Option<EpisodeInfo>,
    pub intro_marker: Option<(f64, Option<f64>)>,
    pub credits_start: Option<f64>,
    pub source: SeriesSource,
}

impl SeriesData {
    pub fn has_episodes(&self) -> bool {
        self.seasons.iter().any(|s| !s.episodes.is_empty())
    }

    pub fn effective_credits_start(&self, duration: f64) -> Option<f64> {
        if let Some(cs) = self.credits_start {
            return Some(cs.max(0.0));
        }
        if duration > 25.0 {
            let fallback_offset = (duration * 0.02).max(20.0).min(duration * 0.5);
            Some((duration - fallback_offset).max(0.0))
        } else {
            None
        }
    }
}

pub fn norm_path_eq(a: &str, b: &str) -> bool {
    norm_path_str(a) == norm_path_str(b)
}

fn norm_path_str(p: &str) -> String {
    let stripped = p
        .split_once("&t=")
        .or_else(|| p.split_once("?t="))
        .map(|(head, _)| head)
        .unwrap_or(p);
    stripped.replace('\\', "/").to_ascii_lowercase()
}

fn lookup_tmdb<'a>(
    tmdb_cache: &'a HashMap<String, TmdbSeriesInfo>,
    series_key: &str,
) -> Option<&'a TmdbSeriesInfo> {
    // Same canonical shape the cache is written with: raw keys here are
    // series ids / parsed titles ("The Bear", "the.bear.s01", ...), so a
    // plain lowercase get() missed whenever the shapes differed.
    let want = crate::shell_state::ShellState::tmdb_cache_key(series_key);
    if want.is_empty() {
        return None;
    }
    tmdb_cache
        .iter()
        .find(|(k, _)| crate::shell_state::ShellState::tmdb_cache_key(k.as_str()) == want)
        .map(|(_, info)| info)
        .or_else(|| {
            tmdb_cache
                .values()
                .find(|info| crate::shell_state::ShellState::tmdb_cache_key(&info.name) == want)
        })
}

fn episode_text(info: Option<&TmdbSeriesInfo>, season: u32, episode: u32, fallback: &str) -> (String, String) {
    let detail = info.and_then(|i| i.episode_details.get(&(season, episode)));
    let title = detail.map(|d| d.title.trim()).filter(|s| !s.is_empty())
        .or_else(|| info?.episode_titles.get(&(season, episode)).map(|t| t.trim()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| fallback.trim());
    let title = if title.is_empty() { format!("Episode {episode}") } else { title.to_owned() };
    let description = detail.map(|d| d.overview.trim()).filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| info.map(|i| i.overview.trim()).filter(|s| !s.is_empty())
            .map(|overview| format!("Series overview · {overview}")))
        .unwrap_or_default();
    (title, description)
}

fn compute_progress(
    fingerprint: &str,
    duration: f64,
    positions: &HashMap<String, PlaybackPosition>,
) -> (f64, f32) {
    if let Some(pos) = positions.get(fingerprint) {
        let dur = if duration > 0.0 {
            duration
        } else {
            pos.duration_secs.max(0.0)
        };
        let frac = if pos.completed {
            1.0
        } else if dur > 0.0 {
            (pos.position_secs / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        (pos.position_secs.max(0.0), frac)
    } else {
        (0.0, 0.0)
    }
}

fn extract_markers(bookmarks: &[Bookmark]) -> (Option<(f64, Option<f64>)>, Option<f64>) {
    let mut intro_marker = None;
    let mut credits_start = None;
    for bm in bookmarks {
        let cat = bm.category.trim().to_ascii_lowercase();
        if intro_marker.is_none() && (cat == "intro" || cat == "recap") {
            intro_marker = Some((bm.start_secs.max(0.0), bm.end_secs));
        } else if credits_start.is_none() && (cat == "credits" || cat == "outro") {
            credits_start = Some(bm.start_secs.max(0.0));
        }
    }
    (intro_marker, credits_start)
}

fn compute_next_episode(
    seasons: &[SeasonInfo],
    current_season: u32,
    current_ep_num: u32,
    current_id: &str,
) -> Option<EpisodeInfo> {
    let mut found_current = false;
    for season in seasons {
        for ep in &season.episodes {
            if found_current {
                // Only auto-advance to an episode that can actually be
                // played; a TMDB-only episode must never be queued.
                if ep.is_available {
                    return Some(ep.clone());
                }
                continue;
            }
            if ep.is_current
                || (season.season_number == current_season && ep.number == current_ep_num)
                || (!current_id.is_empty() && norm_path_str(&ep.id) == norm_path_str(current_id))
            {
                found_current = true;
            }
        }
    }
    None
}

/// Merge TMDB's full episode list into a locally-built season map:
/// episodes present in `present` (local files / server items) stay
/// playable; every other TMDB episode is appended as
/// `is_available = false` so the UI can list it greyed-out instead of
/// silently dropping it (the old behaviour dropped ep 1–2 when only
/// ep 3 was on disk). Seasons/numbers with no local file at all still
/// appear, marked unavailable.
fn append_unavailable_tmdb_episodes(
    by_season: &mut BTreeMap<u32, Vec<EpisodeInfo>>,
    tmdb: Option<&TmdbSeriesInfo>,
) {
    let Some(tmdb) = tmdb else { return };
    for ((s_num, e_num), detail) in &tmdb.episode_details {
        let eps = by_season.entry(*s_num).or_default();
        if eps.iter().any(|e| e.number == *e_num) {
            continue;
        }
        let title = if detail.title.trim().is_empty() {
            format!("Episode {e_num}")
        } else {
            detail.title.clone()
        };
        eps.push(EpisodeInfo {
            id: String::new(),
            fingerprint: String::new(),
            number: *e_num,
            title,
            description: detail.overview.clone(),
            thumbnail_url: detail
                .still_path
                .as_deref()
                .and_then(crate::media_pages::still_path_for)
                .map(|p| p.to_string_lossy().to_string())
                .or_else(|| detail.still_path.clone()),
            duration: detail.runtime_mins.map(|m| m as f64 * 60.0).unwrap_or(0.0),
            resume_position: 0.0,
            watched_fraction: 0.0,
            is_current: false,
            is_available: false,
        });
    }
}

pub fn build_series_data(
    current_path: Option<&Path>,
    local_items: &[MediaItem],
    remote_items: &[ServerMediaItem],
    positions: &HashMap<String, PlaybackPosition>,
    bookmarks: &[Bookmark],
    tmdb_cache: &HashMap<String, TmdbSeriesInfo>,
) -> Option<SeriesData> {
    let cur_path = current_path?;
    let cur_str = cur_path.to_string_lossy();
    let cur_norm = norm_path_str(&cur_str);
    let (intro_marker, credits_start) = extract_markers(bookmarks);

    if let Some(cur_remote) = remote_items.iter().find(|r| {
        r.matches_stream(&cur_str) || norm_path_str(&r.stream_url) == cur_norm
            || r.resolutions
                .iter()
                .any(|(_, u)| norm_path_str(u) == cur_norm)
    }) {
        let series_name = cur_remote
            .series_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        let source = match cur_remote.server_kind.to_ascii_lowercase().as_str() {
            "jellyfin" => SeriesSource::Jellyfin,
            "plex" => SeriesSource::Plex,
            _ => SeriesSource::ValorPeer,
        };
        let tmdb = lookup_tmdb(tmdb_cache, series_name);
        let cur_season = cur_remote.season_number.unwrap_or(1);
        let cur_ep_num = cur_remote.episode_number.unwrap_or(1);

        let mut by_season: BTreeMap<u32, Vec<EpisodeInfo>> = BTreeMap::new();
        for r in remote_items {
            if r.server_id != cur_remote.server_id {
                continue;
            }
            let Some(r_series) = r.series_name.as_deref().map(str::trim) else {
                continue;
            };
            if match (cur_remote.tmdb_id, r.tmdb_id) {
                (Some(a), Some(b)) => a != b,
                _ => !r_series.eq_ignore_ascii_case(series_name),
            } {
                continue;
            }
            let s_num = r.season_number.unwrap_or(1);
            let e_num = r.episode_number.unwrap_or(1);
            let is_cur = r.id == cur_remote.id || norm_path_str(&r.stream_url) == cur_norm;
            let (resume_position, watched_fraction) =
                compute_progress(&r.fingerprint, r.duration_secs, positions);
            let tmdb_ep = tmdb.and_then(|t| t.episode_details.get(&(s_num, e_num)));
            let (mut title, description) = episode_text(tmdb, s_num, e_num, &r.title);
            if let Some(name) = r.episode_title.as_ref().filter(|n| !n.is_empty()) {
                title.clone_from(name);
            }
            let thumb_url = tmdb_ep
                .and_then(|d| d.still_path.as_deref())
                .and_then(crate::media_pages::still_path_for)
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string())
                .or_else(|| r.thumb_url.clone());

            by_season.entry(s_num).or_default().push(EpisodeInfo {
                id: r.stream_url.clone(),
                fingerprint: r.fingerprint.clone(),
                number: e_num,
                title,
                description,
                thumbnail_url: thumb_url,
                duration: r.duration_secs,
                resume_position,
                watched_fraction,
                is_current: is_cur,
                // Remote items come from a connected server's cached
                // inventory — playable via its stream URL.
                is_available: r.playable(),
            });
        }

        append_unavailable_tmdb_episodes(&mut by_season, tmdb);

        let seasons: Vec<SeasonInfo> = by_season
            .into_iter()
            .map(|(season_number, mut episodes)| {
                episodes.sort_by(|a, b| {
                    a.number
                        .cmp(&b.number)
                        .then_with(|| b.is_current.cmp(&a.is_current))
                        .then_with(|| a.title.cmp(&b.title))
                });
                episodes.dedup_by(|a, b| a.number == b.number);
                SeasonInfo {
                    season_number,
                    title: format!("Season {season_number}"),
                    episodes,
                }
            })
            .collect();

        if seasons.is_empty() {
            return None;
        }
        let (cur_ep_title, cur_ep_desc) = seasons
            .iter()
            .flat_map(|s| s.episodes.iter())
            .find(|e| e.is_current)
            .map(|e| (e.title.clone(), e.description.clone()))
            .unwrap_or_else(|| (cur_remote.title.clone(), String::new()));

        let next_episode = compute_next_episode(&seasons, cur_season, cur_ep_num, &cur_remote.stream_url);
        let series_title = tmdb
            .map(|t| t.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| series_name.to_string());

        return Some(SeriesData {
            series_title,
            current_season: cur_season,
            current_episode_number: cur_ep_num,
            current_episode_title: cur_ep_title,
            current_episode_description: cur_ep_desc,
            seasons,
            next_episode,
            intro_marker,
            credits_start,
            source,
        });
    }

    let cur_local = local_items
        .iter()
        .find(|it| norm_path_str(&it.file_path) == cur_norm)?;
    if crate::view_models::needs_episode_mapping(cur_local) { return None; }
    let series_id = cur_local
        .series_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;

    let tmdb = lookup_tmdb(tmdb_cache, series_id);
    let series_title = tmdb
        .map(|t| t.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| series_id.to_string());
    let cur_season = cur_local.season_number.unwrap_or(1);
    let cur_ep_num = cur_local.episode_number.unwrap_or(1);

    let mut by_season: BTreeMap<u32, Vec<EpisodeInfo>> = BTreeMap::new();
    for item in local_items {
        if item.is_missing || crate::view_models::needs_episode_mapping(item) {
            continue;
        }
        let Some(it_series) = item.series_id.as_deref().map(str::trim) else {
            continue;
        };
        if !it_series.eq_ignore_ascii_case(series_id) {
            continue;
        }
        let s_num = item.season_number.unwrap_or(1);
        let e_num = item.episode_number.unwrap_or(1);
        let is_cur = item.id == cur_local.id || norm_path_str(&item.file_path) == cur_norm;
        let (resume_position, watched_fraction) =
            compute_progress(&item.fingerprint, item.duration, positions);
        let tmdb_ep = tmdb.and_then(|t| t.episode_details.get(&(s_num, e_num)));
        let (title, description) = episode_text(tmdb, s_num, e_num, &item.title);
        let thumb_url = tmdb_ep
            .and_then(|d| d.still_path.as_deref())
            .and_then(crate::media_pages::still_path_for)
            .filter(|p| p.is_file())
            .or_else(|| crate::media_pages::thumbnail_path(&item.fingerprint))
            .map(|p| p.to_string_lossy().to_string())
            .or_else(|| {
                tmdb_ep
                    .and_then(|d| d.still_path.clone())
                    .filter(|sp| !sp.trim().is_empty())
            });

        by_season.entry(s_num).or_default().push(EpisodeInfo {
            id: item.file_path.clone(),
            fingerprint: item.fingerprint.clone(),
            number: e_num,
            title,
            description,
            thumbnail_url: thumb_url,
            duration: item.duration,
            resume_position,
            watched_fraction,
            is_current: is_cur,
            // Local inventory row (is_missing rows are skipped above):
            // the file is on disk, so this episode is playable.
            is_available: true,
        });
    }

    append_unavailable_tmdb_episodes(&mut by_season, tmdb);

    let seasons: Vec<SeasonInfo> = by_season
        .into_iter()
        .map(|(season_number, mut episodes)| {
            episodes.sort_by(|a, b| {
                a.number
                    .cmp(&b.number)
                    .then_with(|| b.is_current.cmp(&a.is_current))
                    .then_with(|| a.title.cmp(&b.title))
            });
            episodes.dedup_by(|a, b| a.number == b.number);
            SeasonInfo {
                season_number,
                title: format!("Season {season_number}"),
                episodes,
            }
        })
        .collect();

    if seasons.is_empty() {
        return None;
    }

    let (cur_ep_title, cur_ep_desc) = seasons
        .iter()
        .flat_map(|s| s.episodes.iter())
        .find(|e| e.is_current)
        .map(|e| (e.title.clone(), e.description.clone()))
        .unwrap_or_else(|| (cur_local.title.clone(), String::new()));

    let next_episode = compute_next_episode(&seasons, cur_season, cur_ep_num, &cur_local.file_path);

    Some(SeriesData {
        series_title,
        current_season: cur_season,
        current_episode_number: cur_ep_num,
        current_episode_title: cur_ep_title,
        current_episode_description: cur_ep_desc,
        seasons,
        next_episode,
        intro_marker,
        credits_start,
        source: SeriesSource::Local,
    })
}

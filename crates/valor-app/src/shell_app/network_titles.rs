use super::*;

pub(super) fn title(url: &str, resolved: Option<&str>) -> Option<String> {
    if !url.contains("://") {
        let name = resolved.filter(|s| {
            !s.trim().is_empty()
                && !s.contains("://")
                && !s.contains('?')
                && s.len() <= 240
                && !matches!(s.trim(), "Temporary stream" | "Network media" | "Remote media")
                && !valor_player::is_generic_or_opaque_remote_title(s)
        })?;
        let clean = valor_player::clean_remote_media_title(name);
        return (!valor_player::is_generic_or_opaque_remote_title(&clean)).then_some(clean);
    }
    let name = valor_player::display_name_from_url(url);
    let name = resolved
        .filter(|s| {
            !matches!(s.trim(), "Temporary stream" | "Network media" | "Remote media")
                && !valor_player::is_generic_or_opaque_remote_title(s)
        })
        .unwrap_or(&name);
    let host = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if name == host
        || name.contains("://")
        || name.contains('?')
        || name.len() > 240
        || valor_player::is_generic_or_opaque_remote_title(name)
    {
        return None;
    }
    let clean = valor_player::clean_remote_media_title(name);
    (!valor_player::is_generic_or_opaque_remote_title(&clean)).then_some(clean)
}

pub(super) fn parse(name: &str) -> valor_library::parser::ParsedFilename {
    valor_library::parser::parse_media_filename(&format!("{}.mkv", name.replace(" · ", " ")))
}

impl ValorShellApp {
    pub(super) fn resolved_network_title(&self, fp: &str, actual_url: Option<&str>) -> Option<String> {
        let tmdb_name = self
            .state
            .tmdb_library_details
            .get(fp)
            .map(|d| d.name.as_str())
            .filter(|s| !s.trim().is_empty());
        let cached = actual_url
            .and_then(|u| self.remote_name_cache.get(u).and_then(|v| v.as_deref()))
            .or_else(|| self.remote_name_cache.get(fp).and_then(|v| v.as_deref()));
        let source = actual_url.unwrap_or(fp);
        title(source, tmdb_name).or_else(|| title(source, cached))
    }

    pub(super) fn rebuild_network_tiles(&mut self) {
        let mut built = Vec::new();
        for session in &self.sessions {
            let fp = &session.fingerprint;
            if !valor_core::network_history::is_network(fp) {
                continue;
            }
            let saved = self.state.history_metadata.get(fp);
            let Some(p) = self.positions.get(fp) else {
                continue;
            };
            if p.position_secs <= 0. {
                continue;
            }
            let now_unix = chrono::Utc::now().timestamp();
            let reusable = valor_core::network_history::reusable(fp);
            let live_url = if reusable {
                Some(fp.as_str())
            } else if let Some((url, exp)) = self.state.live_temp_links.get(fp) {
                exp.is_none_or(|e| e > now_unix).then_some(url.as_str())
            } else {
                self.remote_stream_urls
                    .get(fp)
                    .map(String::as_str)
                    .filter(|u| {
                        valor_ui::media_stats::inspect_url(u)
                            .expires_at_unix
                            .is_none_or(|e| e > now_unix)
                    })
            };
            if let Some(saved) = saved.filter(|_| live_url.is_none()) {
                let mut tile = saved.clone();
                tile.file_path.clear();
                tile.is_missing = true;
                tile.duration = p.duration_secs;
                tile.updated_at = p.updated_at;
                tile.peer_metadata = None;
                built.push((fp.clone(), tile));
                continue;
            }
            let Some(file_path) = live_url else { continue };
            let raw_title = self
                .remote_name_cache
                .get(file_path)
                .and_then(|v| v.as_deref())
                .or_else(|| self.remote_name_cache.get(fp).and_then(|v| v.as_deref()))
                .and_then(|n| title(file_path, Some(n)))
                .or_else(|| saved.and_then(|item| title(fp, Some(&item.title))))
                .or_else(|| title(file_path, None))
                .or_else(|| title(fp, Some(&session.item_title)));
            let raw_parsed = raw_title.as_deref().map(parse);
            let resolved = self
                .resolved_network_title(fp, Some(file_path))
                .or_else(|| raw_title.clone())
                .unwrap_or_else(|| "Network media".into());
            let parsed = parse(&resolved);
            let season = parsed.season.or_else(|| raw_parsed.as_ref().and_then(|r| r.season));
            let episode = parsed.episode.or_else(|| raw_parsed.as_ref().and_then(|r| r.episode));
            let tmdb_is_tv = self
                .state
                .tmdb_library_details
                .get(fp)
                .is_some_and(|d| d.media_type == "tv");
            let is_series = episode.is_some() || season.is_some() || tmdb_is_tv;
            let series_title = if parsed.title.trim().is_empty() || parsed.title == "Network media" {
                raw_parsed.as_ref().map(|r| r.title.clone()).unwrap_or_else(|| parsed.title.clone())
            } else {
                parsed.title
            };
            built.push((
                fp.clone(),
                valor_core::models::MediaItem {
                    id: session.id.clone(),
                    fingerprint: fp.clone(),
                    file_path: file_path.to_owned(),
                    title: series_title.clone(),
                    duration: p.duration_secs,
                    size_bytes: 0,
                    width: None,
                    height: None,
                    is_hdr: false,
                    video_codec: None,
                    audio_codec: None,
                    series_id: is_series.then_some(series_title),
                    season_number: season,
                    episode_number: episode,
                    is_missing: false,
                    created_at: p.updated_at,
                    updated_at: p.updated_at,
                    peer_metadata: None,
                },
            ));
        }
        self.state.bump_data_revision();
        let tiles = &mut self.state.network_tiles;
        tiles.clear();
        for (fp, item) in built {
            tiles.entry(fp).or_insert(item);
        }
    }
}

#[test]
fn extracts_episode_without_url_parameters() {
    let name = title(
        "https://example.org/Severance.S01E02.1080p.mkv?quality=hd",
        None,
    )
    .unwrap();
    let parsed = parse(&name);
    assert_eq!((parsed.season, parsed.episode), (Some(1), Some(2)));
    assert!(!parsed.title.contains("quality"));
    assert!(title("https://example.org/", None).is_none());
}

#[test]
fn preserves_episode_when_tmdb_name_strips_episode_tag() {
    let parsed_raw = parse(&title(
        "https://example.org/Our.Sticky.Love.S01E02.2160p.WEB-DL.mkv",
        None,
    ).unwrap());
    let parsed_tmdb = parse("Our Sticky Love");
    let season = parsed_tmdb.season.or(parsed_raw.season);
    let episode = parsed_tmdb.episode.or(parsed_raw.episode);
    assert_eq!((season, episode), (Some(1), Some(2)));
    assert_eq!(parsed_tmdb.title, "Our Sticky Love");
}

#[test]
fn preserves_resolved_title_for_temporary_stream_key() {
    let key = "temporary-stream:deadbeef";
    assert!(title(key, None).is_none());
    assert!(title(key, Some("Temporary stream")).is_none());
    assert_eq!(
        title(key, Some("Dune.Part.Two.2024.1080p")).as_deref(),
        Some("Dune Part Two (2024)")
    );
}

pub(super) fn title_pattern(title: &str) -> Option<regex::Regex> {
    let words: Vec<_> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.chars().map(|c| c.to_string()).collect::<Vec<_>>().join("['’]?"))
        .collect();
    if words.is_empty() {
        return None;
    }
    let sep = r"[^\p{L}\p{N}]";
    regex::Regex::new(&format!(
        r"(?i)\A{sep}*{}{sep}*\z",
        words.join(&format!("{sep}+"))
    ))
    .ok()
}

fn remote_hit(
    results: &[serde_json::Value],
    pattern: &regex::Regex,
    year: Option<u32>,
) -> Option<u64> {
    let mut ranked = results.iter().filter_map(|hit| {
        let id = hit["id"].as_u64().filter(|id| *id > 0)?;
        let similarity = ["title", "name", "original_title", "original_name"].iter()
            .enumerate().filter(|(_, key)| hit[**key].as_str().is_some_and(|s| pattern.is_match(s)))
            .map(|(i, _)| if i < 2 { 2 } else { 1 }).max()?;
        let distance = if let Some(y) = year {
            let release = ["release_date", "first_air_date"].iter()
                .find_map(|key| hit[*key].as_str()?.get(..4)?.parse::<u32>().ok())?;
            y.abs_diff(release)
        } else { 0 };
        if distance > 1 { return None; }
        Some((id, (1 - distance, similarity), hit["popularity"].as_f64().unwrap_or_default()))
    }).collect::<Vec<_>>();
    ranked.sort_by(|a,b| b.1.cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)));
    let best = ranked.first()?;
    if year.is_none() && ranked.iter().any(|r| r.0 != best.0) { return None; }
    Some(best.0)
}

pub(super) fn search_id(token: &str, kind: &str, title: &str, year: Option<u32>) -> Option<u64> {
    if valor_player::is_generic_or_opaque_remote_title(title) && !is_numeric_title(title) {
        return None;
    }
    let pattern = title_pattern(title)?;
    type Cache = std::collections::HashMap<(String, String, Option<u32>), Option<u64>>;
    static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> = std::sync::LazyLock::new(Default::default);
    let key = (kind.to_owned(), title.to_lowercase(), year);
    if let Some(id) = CACHE.lock().ok()?.get(&key).copied() { return id; }
    let mut url = format!(
        "https://api.themoviedb.org/3/search/{kind}?query={}",
        url_encode_query(title)
    );
    let unfiltered = url.clone();
    if let Some(year) = year {
        let field = if kind == "tv" {
            "first_air_date_year"
        } else {
            "primary_release_year"
        };
        url.push_str(&format!("&{field}={year}"));
    }
    let search = tmdb_get_json(token, &url)?;
    let mut id = remote_hit(search["results"].as_array()?, &pattern, year);
    if id.is_none() && year.is_some() {
        let retry = tmdb_get_json(token, &unfiltered)?;
        id = remote_hit(retry["results"].as_array()?, &pattern, year);
    }
    if let Ok(mut cache) = CACHE.lock() {
        if cache.len() >= 256 { cache.clear(); }
        cache.insert(key, id);
    }
    id
}

pub(super) fn is_numeric_title(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit())
}

#[test]
fn remote_match_requires_unique_full_title_and_year() {
    use serde_json::json;
    let hits = [
        json!({"id":1,"title":"Dark Matter Returns","popularity":1000}),
        json!({"id":2,"name":"Dark Matter","first_air_date":"2015-06-12"}),
        json!({"id":3,"name":"Other","original_name":"Dark: Matter","first_air_date":"2024-05-08"}),
    ];
    let pattern = title_pattern("DARK.matter").unwrap();
    assert_eq!(remote_hit(&hits, &pattern, Some(2024)), Some(3));
    assert_eq!(remote_hit(&hits, &pattern, None), None);
    assert_eq!(remote_hit(&hits, &pattern, Some(2000)), None);
    assert_eq!(remote_hit(&hits[..1], &pattern, None), None);
    assert!(title_pattern("Dont Move").unwrap().is_match("Don't Move"));
    assert!(!title_pattern("It").unwrap().is_match("Titanic"));
    assert!(title_pattern("...").is_none());
}

pub(super) fn is_remote(item: &valor_core::models::MediaItem) -> bool {
    valor_core::network_history::is_network(&item.file_path)
        || item.fingerprint.starts_with("zip-")
        || item.fingerprint.starts_with("torrent-")
}

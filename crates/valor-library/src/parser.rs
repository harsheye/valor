use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::LazyLock;

static RE_TV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:season\s*|s)(\d{1,2})[\s-]*(?:episode|ep|e)\s*(\d{1,3})(?:[-_eE](\d{1,3}))?|(\d{1,2})x(\d{1,3})(?:[-_](\d{1,3}))?)\b").unwrap()
});
static RE_EP_STANDALONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:(?:episode|ep)[\s-]*|e)(\d{1,3})\b").unwrap());
/// Bare season-only packs, e.g. `Show.S01.1080p.WEB-DL...E03.mkv` or
/// `Show.S02.1080p...mkv`. The episode number often sits at the very end
/// of the filename (`...Com.E01`), long after the quality tags, or is
/// missing entirely (whole-season single file). RE_TV only matches
/// `S01E01` packed together, so these fell through to the movie branch
/// and every episode became a standalone "Made in Korea" movie card.
static RE_SEASON_PACK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bseason\s*(\d{1,2})\b|\bs(\d{1,2})\b").unwrap()
});
/// Trailing episode tag searched for *after* a bare-season match, e.g.
/// the final `E03` in `Show.S01.1080p.WEB-DL...E03.mkv`.
static RE_TRAILING_EP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\be(\d{1,3})\b").unwrap());
static RE_ANIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[(.*?)\]\s*(.*?)\s*-\s*(\d{1,4})(?:v\d+)?\b").unwrap());
static RE_CRC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([a-fA-F0-9]{8})\]").unwrap());
static RE_TMDB: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\{(?:tmdb|id)-(\d+)\}").unwrap());
static RE_PAREN_YEAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\(\[]\s*(19\d{2}|20\d{2})\s*[\)\]]").unwrap());
static RE_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(19\d{2}|20\d{2})\b").unwrap());
static RE_AMBIGUOUS_3DIGIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[a-z0-9_\.-]+\.(\d{3})$").unwrap());
static RE_SEASON_DIR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:season|s)\s*(\d{1,2})\b").unwrap());
static RE_STRIP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(2160p|1080p|720p|480p|uhd|bluray|web-dl|webrip|hdtv|hevc|x265|x264|h\.264|h\.265)\b.*").unwrap()
});
static RE_RES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(2160p|4k|1080p|720p|480p|576p)\b").unwrap());
static RE_SRC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(BluRay|BDRip|BRRip|WEB-DL|WEBRip|HDTV|DVDRip|DVD|Remux)\b").unwrap()
});
static RE_VCODEC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(HEVC|H\.265|x265|H\.264|x264|AVC|AV1|XviD|DivX)\b").unwrap()
});
static RE_ACODEC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(TrueHD|Atmos|DTS-HD|DTS-X|DTS|DDP5\.1|DD5\.1|AC3|AAC|FLAC)\b").unwrap()
});
static RE_LEADING_TRACK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(\d{1,3})\s*[-–]\s*|(\d{1,2})\.\s+|(\d{1,3})\s+)").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConfidenceLevel {
    High,
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedFilename {
    pub title: String,
    pub track_no: Option<u32>,
    pub year: Option<u32>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub episode_end: Option<u32>,
    pub resolution: Option<String>,
    pub source: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub release_group: Option<String>,
    pub tmdb_id: Option<u32>,
    pub confidence: ConfidenceLevel,
    pub is_ambiguous: bool,
}

pub fn extract_leading_track(stem: &str) -> (String, Option<u32>) {
    let first4: Vec<char> = stem.chars().take(4).collect();
    if first4.len() == 4 && first4.iter().all(|c| c.is_ascii_digit()) {
        return (stem.to_string(), None);
    }
    if let Some(caps) = RE_LEADING_TRACK.captures(stem) {
        let full_match = caps.get(0).unwrap();
        let track_str = caps
            .get(1)
            .or_else(|| caps.get(2))
            .or_else(|| caps.get(3))
            .map(|m| m.as_str())
            .unwrap_or("");
        if let Ok(track_num) = track_str.parse::<u32>() {
            if track_num > 0 && track_num <= 500 {
                let remainder = stem[full_match.end()..].trim().to_string();
                if !remainder.is_empty() {
                    return (remainder, Some(track_num));
                }
            }
        }
    }
    (stem.to_string(), None)
}

pub fn parse_course_filename(file_path: &str) -> ParsedFilename {
    let p = Path::new(file_path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(file_path);
    let (clean_title, track_no) = extract_leading_track(stem);
    let final_title = if clean_title.is_empty() {
        stem.to_string()
    } else {
        clean_title
    };
    ParsedFilename {
        title: final_title,
        track_no,
        year: None,
        season: None,
        episode: None,
        episode_end: None,
        resolution: None,
        source: None,
        video_codec: None,
        audio_codec: None,
        release_group: None,
        tmdb_id: None,
        confidence: ConfidenceLevel::High,
        is_ambiguous: false,
    }
}

pub fn parse_media_filename(file_path: &str) -> ParsedFilename {
    let p = Path::new(file_path);
    let raw_stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(file_path);
    let (stem_after_track, track_no) = extract_leading_track(raw_stem);
    let stem = if !stem_after_track.is_empty() {
        &stem_after_track
    } else {
        raw_stem
    };

    if RE_AMBIGUOUS_3DIGIT.is_match(stem)
        && !RE_TV.is_match(stem)
        && !RE_EP_STANDALONE.is_match(stem)
    {
        let clean = stem.replace(['.', '_'], " ");
        return ParsedFilename {
            title: clean,
            track_no,
            year: None,
            season: None,
            episode: None,
            episode_end: None,
            resolution: None,
            source: None,
            video_codec: None,
            audio_codec: None,
            release_group: None,
            tmdb_id: None,
            confidence: ConfidenceLevel::Low,
            is_ambiguous: true,
        };
    }

    let (stem_without_tmdb, tmdb_id) = extract_tmdb_tag(stem);

    let (clean_without_group, release_group) = extract_release_group(&stem_without_tmdb);

    if clean_without_group.starts_with('[') {
        if let Some(parsed) = parse_anime_format(&clean_without_group, release_group.as_deref()) {
            return parsed;
        }
    }

    // A release site can be glued to the show name. Strip domain tags
    // before normalizing dots, keeping bracketed titles such as [REC].
    let mut name = clean_without_group.as_str();
    while let Some((tag, rest)) = name.strip_prefix('[').and_then(|s| s.split_once(']')) {
        let rest = rest.trim_start_matches([' ', '.', '_', '-']);
        if !tag.contains('.') || tag.contains(char::is_whitespace) || rest.is_empty()
            || RE_TV.find(rest).is_some_and(|m| m.start() == 0)
        {
            break;
        }
        name = rest;
    }
    let clean = name.replace(['.', '_'], " ");

    let resolution = extract_resolution(&clean);
    let source = extract_source(&clean);
    let video_codec = extract_video_codec(&clean);
    let audio_codec = extract_audio_codec(&clean);

    if let Some(caps) = RE_TV.captures(&clean) {
        let match_start = caps.get(0).unwrap().start();
        let raw_title = clean[..match_start].trim();

        let season = caps
            .get(1)
            .or_else(|| caps.get(4))
            .and_then(|m| m.as_str().parse().ok());
        let episode = caps
            .get(2)
            .or_else(|| caps.get(5))
            .and_then(|m| m.as_str().parse().ok());
        let episode_end = caps
            .get(3)
            .or_else(|| caps.get(6))
            .and_then(|m| m.as_str().parse().ok());

        let (title, year) = extract_year_from_title(raw_title);
        let mut final_title = clean_title_str(&title, stem);

        if raw_title.is_empty() || final_title == stem || RE_TV.is_match(&final_title) {
            if let Some(series) = get_parent_series_title(p) {
                final_title = series;
            }
        }

        return ParsedFilename {
            title: final_title,
            track_no,
            year,
            season,
            episode,
            episode_end,
            resolution,
            source,
            video_codec,
            audio_codec,
            release_group,
            tmdb_id,
            confidence: ConfidenceLevel::High,
            is_ambiguous: false,
        };
    }

    // Bare-season packs with a separated/trailing episode tag, e.g.
    // `Made.in.Korea.S01.1080p.DSNP.WEB-DL.DDP5.1.H.264-E01.mkv` (the
    // `E01` survives extract_release_group as a trailing token) and
    // `Show.S02.1080p...E03.mkv`. RE_TV needs `S01E03` packed together,
    // so without this every episode of such a pack was parsed as a
    // movie named after the folder-cleaned title ("Made in Korea" x8).
    // A bare `S02`/`Season 2` with quality tags means a TV pack, never
    // a movie — no real movie filename carries a standalone season token.
    if let Some(caps) = RE_SEASON_PACK.captures(&clean) {
        let season = caps
            .get(1)
            .or_else(|| caps.get(2))
            .and_then(|m| m.as_str().parse().ok());
        if let Some(season) = season {
            let match_start = caps.get(0).unwrap().start();
            let match_end = caps.get(0).unwrap().end();
            let raw_title = clean[..match_start].trim();
            // Episode tag may trail the whole filename (after the
            // quality tags) — search only after the season token so a
            // title word can't be mistaken for one. extract_release_group
            // usually eats a trailing `-E01`/`-4kHdHub.Com.E01` suffix,
            // so also scan the raw stem and take its last `E##` token.
            let episode = RE_TRAILING_EP
                .captures(&clean[match_end..])
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse().ok())
                .or_else(|| {
                    RE_TRAILING_EP
                        .find_iter(stem)
                        .last()
                        .and_then(|m| RE_TRAILING_EP.captures(m.as_str()))
                        .and_then(|c| c.get(1))
                        .and_then(|m| m.as_str().parse().ok())
                })
                .or_else(|| {
                    RE_EP_STANDALONE
                        .captures(&clean)
                        .and_then(|c| c.get(1))
                        .and_then(|m| m.as_str().parse().ok())
                });
            let (title, year) = extract_year_from_title(raw_title);
            let mut final_title = clean_title_str(&title, stem);
            if raw_title.is_empty() || final_title == stem {
                if let Some(series) = get_parent_series_title(p) {
                    final_title = series;
                }
            }
            return ParsedFilename {
                title: final_title,
                track_no,
                year,
                season: Some(season),
                episode,
                episode_end: None,
                resolution,
                source,
                video_codec,
                audio_codec,
                release_group,
                tmdb_id,
                confidence: ConfidenceLevel::High,
                is_ambiguous: false,
            };
        }
    }

    let mut detected_season = None;
    let mut detected_episode = None;
    let mut raw_ep_title = clean.as_str();

    if let Some(caps) = RE_EP_STANDALONE.captures(&clean) {
        detected_episode = caps.get(1).and_then(|m| m.as_str().parse().ok());
        let match_start = caps.get(0).unwrap().start();
        raw_ep_title = clean[..match_start].trim();
    }

    if let Some(parent) = p.parent() {
        if let Some(parent_name) = parent.file_name().and_then(|s| s.to_str()) {
            if let Some(s_caps) = RE_SEASON_DIR.captures(parent_name) {
                detected_season = s_caps.get(1).and_then(|m| m.as_str().parse().ok());
            }
        }
    }

    if detected_season.is_some() && detected_episode.is_none() {
        let trimmed_stem = stem.trim();
        if let Ok(ep) = trimmed_stem.parse::<u32>() {
            detected_episode = Some(ep);
        }
    }

    if detected_season.is_some() || detected_episode.is_some() {
        let (title, year) = extract_year_from_title(raw_ep_title);
        let mut final_title = clean_title_str(&title, stem);

        if final_title
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace())
            || final_title.is_empty()
            || final_title.to_lowercase().starts_with("episode")
            || final_title.to_lowercase().starts_with("ep ")
            || final_title == stem
        {
            if let Some(series) = get_parent_series_title(p) {
                final_title = series;
            }
        }

        return ParsedFilename {
            title: final_title,
            track_no,
            year,
            season: detected_season.or(Some(1)),
            episode: detected_episode,
            episode_end: None,
            resolution,
            source,
            video_codec,
            audio_codec,
            release_group,
            tmdb_id,
            confidence: ConfidenceLevel::High,
            is_ambiguous: false,
        };
    }

    let (title, year) = extract_year_from_title(&clean);

    ParsedFilename {
        title: clean_title_str(&title, stem),
        track_no,
        year,
        season: None,
        episode: None,
        episode_end: None,
        resolution,
        source,
        video_codec,
        audio_codec,
        release_group,
        tmdb_id,
        confidence: ConfidenceLevel::High,
        is_ambiguous: false,
    }
}

fn get_parent_series_title(p: &Path) -> Option<String> {
    let parent = p.parent()?;
    let parent_name = parent.file_name()?.to_str()?;
    if RE_SEASON_DIR.is_match(parent_name) {
        let grand = parent.parent()?;
        let grand_name = grand.file_name()?.to_str()?;
        if !grand_name.is_empty() {
            return Some(grand_name.to_string());
        }
    }
    None
}

fn extract_tmdb_tag(input: &str) -> (String, Option<u32>) {
    if let Some(caps) = RE_TMDB.captures(input) {
        let tmdb_id = caps.get(1).and_then(|m| m.as_str().parse().ok());
        let cleaned = RE_TMDB.replace_all(input, "").trim().to_string();
        (cleaned, tmdb_id)
    } else {
        (input.to_string(), None)
    }
}

fn extract_release_group(input: &str) -> (String, Option<String>) {
    if let Some(pos) = input.rfind('-') {
        let suffix = &input[pos + 1..];
        if !suffix.is_empty()
            && !RE_TV.is_match(suffix)
            && !RE_EP_STANDALONE.is_match(suffix)
            && suffix.len() <= 16
            && !suffix.contains(' ')
            && !suffix.eq_ignore_ascii_case("mkv")
            && !suffix.eq_ignore_ascii_case("mp4")
            && !suffix.chars().all(|c| c.is_ascii_digit())
        {
            return (input[..pos].to_string(), Some(suffix.to_string()));
        }
    }
    (input.to_string(), None)
}

fn parse_anime_format(input: &str, release_group: Option<&str>) -> Option<ParsedFilename> {
    if let Some(caps) = RE_ANIME.captures(input) {
        let group = caps.get(1).map(|m| m.as_str().to_string());
        let raw_title = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
        let episode = caps.get(3).and_then(|m| m.as_str().parse().ok());

        let title_without_crc = RE_CRC.replace_all(raw_title, "").trim().to_string();

        let clean_for_tags = input.replace(['.', '_'], " ");
        return Some(ParsedFilename {
            title: title_without_crc,
            track_no: None,
            year: None,
            season: Some(1),
            episode,
            episode_end: None,
            resolution: extract_resolution(&clean_for_tags),
            source: extract_source(&clean_for_tags),
            video_codec: extract_video_codec(&clean_for_tags),
            audio_codec: extract_audio_codec(&clean_for_tags),
            release_group: group.or_else(|| release_group.map(|s| s.to_string())),
            tmdb_id: None,
            confidence: ConfidenceLevel::High,
            is_ambiguous: false,
        });
    }
    None
}

fn extract_year_from_title(input: &str) -> (String, Option<u32>) {
    if let Some(caps) = RE_PAREN_YEAR.captures(input) {
        if let Some(m) = caps.get(1) {
            let year: Option<u32> = m.as_str().parse().ok();
            let entire_match = caps.get(0).unwrap();
            let title = input[..entire_match.start()]
                .trim()
                .trim_end_matches(['(', '[', '-', ' '])
                .trim()
                .to_string();
            return (title, year);
        }
    }

    let mut year_candidates: Vec<(usize, u32)> = Vec::new();
    for caps in RE_YEAR.captures_iter(input) {
        if let Some(m) = caps.get(1) {
            if let Ok(y) = m.as_str().parse::<u32>() {
                if (1900..=2030).contains(&y) {
                    year_candidates.push((m.start(), y));
                }
            }
        }
    }

    if let Some(&(start_idx, year)) = year_candidates.iter().rfind(|(idx, _)| *idx > 0) {
        let title = input[..start_idx]
            .trim()
            .trim_end_matches(['(', '[', '-', ' '])
            .trim()
            .to_string();
        if !title.is_empty() {
            return (title, Some(year));
        }
    }

    (input.trim().to_string(), None)
}

fn clean_title_str(title: &str, fallback: &str) -> String {
    let t = title.trim();
    if t.is_empty() {
        fallback.to_string()
    } else {
        RE_STRIP.replace(t, "").trim().to_string()
    }
}

fn extract_resolution(input: &str) -> Option<String> {
    RE_RES
        .captures(input)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_uppercase())
}

fn extract_source(input: &str) -> Option<String> {
    RE_SRC
        .captures(input)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn extract_video_codec(input: &str) -> Option<String> {
    RE_VCODEC
        .captures(input)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_uppercase())
}

fn extract_audio_codec(input: &str) -> Option<String> {
    RE_ACODEC
        .captures(input)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_site_is_not_part_of_the_series_name() {
        for ep in 1..=2 {
            let parsed = parse_media_filename(&format!(
                "[MkvDrama.Org]Vigilante.S01E{ep:02}.2023.1080p.DSNP.WEB-DL.DDP5.1.H264-APEX.mkv"
            ));
            assert_eq!(parsed.title, "Vigilante");
            assert_eq!((parsed.season, parsed.episode), (Some(1), Some(ep)));
        }
    }

    #[test]
    fn test_100_filename_release_patterns() {
        let patterns = vec![
            ("MobLand.2025.S02E09.Nervous.Breakdown.2160p.ATV.WEB-DL.DUAL.DD5.1.H.265-Spidey.mkv", "MobLand", Some(2025), Some(2), Some(9)),
            ("Breaking.Bad.S05E14.720p.HDTV.x264-ASAP.mkv", "Breaking Bad", None, Some(5), Some(14)),
            ("Game.of.Thrones.S08E03.1080p.AMZN.WEB-DL.DDP5.1.H.264-GoT.mkv", "Game of Thrones", None, Some(8), Some(3)),
            ("Stranger.Things.S04E01.Chapter.One.The.Hellfire.Club.2160p.NF.WEB-DL.DDP5.1.Atmos.DV.HEVC-FLUX.mkv", "Stranger Things", None, Some(4), Some(1)),
            ("The.Last.of.Us.S01E09.Look.for.the.Light.1080p.MAX.WEB-DL.DDP5.1.Atmos.H.264-SMURF.mkv", "The Last of Us", None, Some(1), Some(9)),
            ("Severance.S01E01.Good.News.About.Hell.1080p.ATVP.WEB-DL.DDP5.1.Atmos.H.264-FLUX.mkv", "Severance", None, Some(1), Some(1)),
            ("Succession.S04E03.Connor's.Wedding.1080p.AMZN.WEB-DL.DDP5.1.H.264-NTb.mkv", "Succession", None, Some(4), Some(3)),
            ("The.Bear.S02E06.Fishes.1080p.HULU.WEB-DL.DDP5.1.H.264-FLUX.mkv", "The Bear", None, Some(2), Some(6)),
            ("Better.Call.Saul.S06E13.Saul.Gone.1080p.AMZN.WEB-DL.DDP5.1.H.264-NTb.mkv", "Better Call Saul", None, Some(6), Some(13)),
            ("Fargo.S05E10.Bisquik.1080p.HULU.WEB-DL.DDP5.1.H.264-FLUX.mkv", "Fargo", None, Some(5), Some(10)),

            ("In The Grey (2026) 2160p 10bit UHD BluRay HDR10 x265 HEVC [Hindi AMZN DDP 5.1 + English TrueHD Atmos 7.1] ESub  TDP  SPHD.mkv", "In The Grey", Some(2026), None, None),
            ("Oppenheimer.2023.2160p.UHD.BluRay.x265.10bit.HDR.TrueHD.7.1.Atmos-SPARKS.mkv", "Oppenheimer", Some(2023), None, None),
            ("Dune.Part.Two.2024.2160p.MA.WEB-DL.DDP5.1.Atmos.DV.HDR10.H.265-FLUX.mkv", "Dune Part Two", Some(2024), None, None),
            ("Interstellar (2014) 1080p BluRay x264 DTS-WiKi.mkv", "Interstellar", Some(2014), None, None),
            ("Blade Runner 2049 (2017) 2160p UHD HDR TrueHD Atmos.mkv", "Blade Runner 2049", Some(2017), None, None),
            ("The.Batman.2022.1080p.WEBRip.x264.AAC5.1-[YTS.MX].mp4", "The Batman", Some(2022), None, None),
            ("Everything.Everywhere.All.at.Once.2022.1080p.BluRay.x264-ROVERS.mkv", "Everything Everywhere All at Once", Some(2022), None, None),
            ("Parasite.2019.KOREAN.1080p.BluRay.x264.DTS-HD.MA.5.1-FGT.mkv", "Parasite", Some(2019), None, None),
            ("Spider-Man.Across.the.Spider-Verse.2023.1080p.WEB-DL.DDP5.1.Atmos.H.264-FLUX.mkv", "Spider-Man Across the Spider-Verse", Some(2023), None, None),
            ("Top.Gun.Maverick.2022.2160p.UHD.BluRay.x265-TERMINAL.mkv", "Top Gun Maverick", Some(2022), None, None),

            ("[SubsPlease] Frieren - Beyond Journey's End - 05 (1080p) [ABCD1234].mkv", "Frieren - Beyond Journey's End", None, Some(1), Some(5)),
            ("[Erai-raws] Jujutsu Kaisen 2nd Season - 16 [1080p][Multiple Subtitle].mkv", "Jujutsu Kaisen 2nd Season", None, Some(1), Some(16)),
            ("[SubsPlease] Solo Leveling - 08 (1080p) [EF123456].mkv", "Solo Leveling", None, Some(1), Some(8)),
            ("[ASW] Demon Slayer Kimetsu no Yaiba - 19 [1080p].mkv", "Demon Slayer Kimetsu no Yaiba", None, Some(1), Some(19)),
            ("[HorribleSubs] Attack on Titan - 54 [1080p].mkv", "Attack on Titan", None, Some(1), Some(54)),
            ("[Erai-raws] Chainsaw Man - 12 [1080p].mkv", "Chainsaw Man", None, Some(1), Some(12)),
            ("[SubsPlease] Spy x Family - 25 (1080p).mkv", "Spy x Family", None, Some(1), Some(25)),
            ("[SubsPlease] Oshi no Ko - 01 (1080p).mkv", "Oshi no Ko", None, Some(1), Some(1)),
            ("[Erai-raws] Vinland Saga Season 2 - 24 [1080p].mkv", "Vinland Saga Season 2", None, Some(1), Some(24)),
            ("[SubsPlease] Cyberpunk Edgerunners - 10 (1080p).mkv", "Cyberpunk Edgerunners", None, Some(1), Some(10)),

            ("Devs.S01E06.1080p.WEB-DL.x265.6CH-Pahe.in.mkv", "Devs", None, Some(1), Some(6)),
            ("Friends.1x01.The.One.Where.Monica.Gets.a.Roommate.720p.mkv", "Friends", None, Some(1), Some(1)),
            ("The.Office.US.02x01.The.Dundies.1080p.mkv", "The Office US", None, Some(2), Some(1)),
            ("Lost.S01E01-E02.Pilot.720p.BluRay.x264-SiNNERS.mkv", "Lost", None, Some(1), Some(1)),
            ("Doctor.Who.2005.S04E08.Silence.in.the.Library.1080p.mkv", "Doctor Who", Some(2005), Some(4), Some(8)),
            ("Sherlock.S02E01.A.Scandal.in.Belgravia.1080p.mkv", "Sherlock", None, Some(2), Some(1)),
            ("Chernobyl.S01E05.Vichnaya.Pamyat.1080p.mkv", "Chernobyl", None, Some(1), Some(5)),
            ("True.Detective.S01E04.Who.Goes.There.1080p.mkv", "True Detective", None, Some(1), Some(4)),
            ("Band.of.Brothers.S01E09.Why.We.Fight.1080p.mkv", "Band of Brothers", None, Some(1), Some(9)),
            ("Arcane.S01E09.The.Monster.You.Created.2160p.mkv", "Arcane", None, Some(1), Some(9)),

            ("The.Godfather.1972.50th.Anniversary.2160p.UHD.BluRay.x265-TERMINAL.mkv", "The Godfather", Some(1972), None, None),
            ("Pulp.Fiction.1994.1080p.BluRay.x264-CiNEFiLE.mkv", "Pulp Fiction", Some(1994), None, None),
            ("The.Matrix.1999.2160p.UHD.BluRay.x265-TERMiNAL.mkv", "The Matrix", Some(1999), None, None),
            ("Fight.Club.1999.1080p.BluRay.x264-CtrlHD.mkv", "Fight Club", Some(1999), None, None),
            ("The.Dark.Knight.2008.1080p.BluRay.x264-DELiCiOUS.mkv", "The Dark Knight", Some(2008), None, None),
            ("Inception.2010.1080p.BluRay.x264-CROSSFiRE.mkv", "Inception", Some(2010), None, None),
            ("Spirited.Away.2001.1080p.BluRay.x264-THORA.mkv", "Spirited Away", Some(2001), None, None),
            ("Mad.Max.Fury.Road.2015.2160p.UHD.BluRay.x265-SPARKS.mkv", "Mad Max Fury Road", Some(2015), None, None),
            ("Arrival.2016.1080p.BluRay.x264-SPARKS.mkv", "Arrival", Some(2016), None, None),
            ("Whiplash.2014.1080p.BluRay.x264-SPARKS.mkv", "Whiplash", Some(2014), None, None),

            ("House.of.the.Dragon.S02E04.The.Red.Dragon.and.the.Gold.2160p.mkv", "House of the Dragon", None, Some(2), Some(4)),
            ("Loki.S02E06.Glorious.Purpose.2160p.DSNP.WEB-DL.mkv", "Loki", None, Some(2), Some(6)),
            ("Andor.S01E10.One.Way.Out.2160p.DSNP.WEB-DL.mkv", "Andor", None, Some(1), Some(10)),
            ("The.Mandalorian.S02E08.The.Rescue.2160p.DSNP.WEB-DL.mkv", "The Mandalorian", None, Some(2), Some(8)),
            ("Yellowstone.2018.S05E08.A.Knife.and.No.Coin.1080p.mkv", "Yellowstone", Some(2018), Some(5), Some(8)),
            ("The.White.Lotus.S02E07.Arrivederci.1080p.mkv", "The White Lotus", None, Some(2), Some(7)),
            ("Ted.Lasso.S03E12.So.Long.Farewell.1080p.mkv", "Ted Lasso", None, Some(3), Some(12)),
            ("Barry.S04E08.wow.1080p.mkv", "Barry", None, Some(4), Some(8)),
            ("Peaky.Blinders.S06E06.Lock.and.Key.1080p.mkv", "Peaky Blinders", None, Some(6), Some(6)),
            ("The.Crown.S06E10.Sleep.Dearie.Sleep.1080p.mkv", "The Crown", None, Some(6), Some(10)),

            ("2001.A.Space.Odyssey.1968.2160p.UHD.BluRay.x265.mkv", "2001 A Space Odyssey", Some(1968), None, None),
            ("Apocalypse.Now.1979.Final.Cut.2160p.UHD.BluRay.x265.mkv", "Apocalypse Now", Some(1979), None, None),
            ("Alien.1979.Director's.Cut.1080p.BluRay.x264.mkv", "Alien", Some(1979), None, None),
            ("The.Shining.1980.2160p.UHD.BluRay.x265.mkv", "The Shining", Some(1980), None, None),
            ("Blade.Runner.1982.Final.Cut.1080p.BluRay.x264.mkv", "Blade Runner", Some(1982), None, None),
            ("GoodFellas.1990.1080p.BluRay.x264.mkv", "GoodFellas", Some(1990), None, None),
            ("Schindler's.List.1993.2160p.UHD.BluRay.x265.mkv", "Schindler's List", Some(1993), None, None),
            ("The.Shawshank.Redemption.1994.1080p.BluRay.x264.mkv", "The Shawshank Redemption", Some(1994), None, None),
            ("Se7en.1995.1080p.BluRay.x264.mkv", "Se7en", Some(1995), None, None),
            ("Saving.Private.Ryan.1998.2160p.UHD.BluRay.x265.mkv", "Saving Private Ryan", Some(1998), None, None),

            ("Gladiator.2000.2160p.UHD.BluRay.x265.mkv", "Gladiator", Some(2000), None, None),
            ("Memento.2000.1080p.BluRay.x264.mkv", "Memento", Some(2000), None, None),
            ("The.Lord.of.the.Rings.The.Fellowship.of.the.Ring.2001.Extended.2160p.mkv", "The Lord of the Rings The Fellowship of the Ring", Some(2001), None, None),
            ("The.Departed.2006.1080p.BluRay.x264.mkv", "The Departed", Some(2006), None, None),
            ("No.Country.for.Old.Men.2007.1080p.BluRay.x264.mkv", "No Country for Old Men", Some(2007), None, None),
            ("There.Will.Be.Blood.2007.1080p.BluRay.x264.mkv", "There Will Be Blood", Some(2007), None, None),
            ("WALL-E.2008.1080p.BluRay.x264.mkv", "WALL-E", Some(2008), None, None),
            ("Inglourious.Basterds.2009.1080p.BluRay.x264.mkv", "Inglourious Basterds", Some(2009), None, None),
            ("The.Social.Network.2010.1080p.BluRay.x264.mkv", "The Social Network", Some(2010), None, None),
            ("Drive.2011.1080p.BluRay.x264.mkv", "Drive", Some(2011), None, None),

            ("Fallout.S01E01.The.End.2160p.AMZN.WEB-DL.mkv", "Fallout", None, Some(1), Some(1)),
            ("Shogun.2024.S01E09.Crimson.Sky.1080p.HULU.WEB-DL.mkv", "Shogun", Some(2024), Some(1), Some(9)),
            ("Dark.S03E08.The.Paradise.1080p.NF.WEB-DL.mkv", "Dark", None, Some(3), Some(8)),
            ("Mindhunter.S02E09.1080p.NF.WEB-DL.mkv", "Mindhunter", None, Some(2), Some(9)),
            ("BoJack.Horseman.S06E15.The.View.from.Halfway.Down.1080p.mkv", "BoJack Horseman", None, Some(6), Some(15)),
            ("Fleabag.S02E01.Episode.1.1080p.AMZN.WEB-DL.mkv", "Fleabag", None, Some(2), Some(1)),
            ("Mr.Robot.S04E07.407.Proxy.Authentication.Required.1080p.mkv", "Mr Robot", None, Some(4), Some(7)),
            ("Atlanta.S02E06.Teddy.Perkins.1080p.FX.WEB-DL.mkv", "Atlanta", None, Some(2), Some(6)),
            ("Twin.Peaks.S03E08.Part.8.Gotta.Light.1080p.mkv", "Twin Peaks", None, Some(3), Some(8)),
            ("The.Wire.S04E13.Final.Grades.720p.HDTV.mkv", "The Wire", None, Some(4), Some(13)),

            ("Sample Video 2026.mp4", "Sample Video", Some(2026), None, None),
            ("Documentary.Special.Episode 01.1080p.mkv", "Documentary Special", None, Some(1), Some(1)),
            ("The.Sopranos.S05E12.Long.Term.Parking.1080p.mkv", "The Sopranos", None, Some(5), Some(12)),
            ("Westworld.S01E10.The.Bicameral.Mind.1080p.mkv", "Westworld", None, Some(1), Some(10)),
            ("Black.Mirror.S03E04.San.Junipero.1080p.mkv", "Black Mirror", None, Some(3), Some(4)),
            ("Rick.and.Morty.S03E07.The.Ricklantis.Mixup.1080p.mkv", "Rick and Morty", None, Some(3), Some(7)),
            ("South.Park.S08E01.Good.Times.with.Weapons.1080p.mkv", "South Park", None, Some(8), Some(1)),
            ("It's.Always.Sunny.in.Philadelphia.S04E13.The.Nightman.Cometh.720p.mkv", "It's Always Sunny in Philadelphia", None, Some(4), Some(13)),
            ("Community.S02E14.Advanced.Dungeons.and.Dragons.720p.mkv", "Community", None, Some(2), Some(14)),
            ("Parks.and.Recreation.S03E09.Andy.and.April's.Fancy.Party.720p.mkv", "Parks and Recreation", None, Some(3), Some(9)),
        ];

        let mut pass_count = 0;
        for (input, exp_title, exp_year, exp_season, exp_episode) in patterns {
            let parsed = parse_media_filename(input);
            assert_eq!(
                parsed.title, exp_title,
                "Title mismatch for '{}': got '{}', expected '{}'",
                input, parsed.title, exp_title
            );
            assert_eq!(
                parsed.year, exp_year,
                "Year mismatch for '{}': got '{:?}', expected '{:?}'",
                input, parsed.year, exp_year
            );
            assert_eq!(
                parsed.season, exp_season,
                "Season mismatch for '{}': got '{:?}', expected '{:?}'",
                input, parsed.season, exp_season
            );
            assert_eq!(
                parsed.episode, exp_episode,
                "Episode mismatch for '{}': got '{:?}', expected '{:?}'",
                input, parsed.episode, exp_episode
            );
            pass_count += 1;
        }

        assert_eq!(
            pass_count, 100,
            "All 100 real-world filename patterns passed!"
        );
    }

    #[test]
    fn test_v7_held_out_40_new_filenames() {
        println!(
            "================================================================================"
        );
        println!("V7: HELD-OUT 40+ NEW FILENAME PARSER BENCHMARK & ACCURACY REPORT");
        println!(
            "================================================================================"
        );

        let mandatory_cases = [
            (
                "Blade.Runner.2049.2017.mkv",
                "Blade Runner 2049",
                Some(2017),
                None,
                None,
                false,
            ),
            (
                "2001.A.Space.Odyssey.1968.1080p.mkv",
                "2001 A Space Odyssey",
                Some(1968),
                None,
                None,
                false,
            ),
            (
                "The.100.S03E01.mkv",
                "The 100",
                None,
                Some(3),
                Some(1),
                false,
            ),
            (
                "[SubsPlease] Frieren - 12 (1080p) [A1B2C3D4].mkv",
                "Frieren",
                None,
                Some(1),
                Some(12),
                false,
            ),
            ("Show.S01E01E02.mkv", "Show", None, Some(1), Some(1), false),
            ("Show.2x03-04.mkv", "Show", None, Some(2), Some(3), false),
            (
                "Movie (2010) {tmdb-12345}.mkv",
                "Movie",
                Some(2010),
                None,
                None,
                false,
            ),
        ];

        let mut pass_count = 0;
        let mut fail_count = 0;

        for (input, exp_title, exp_year, exp_season, exp_episode, _) in mandatory_cases {
            let parsed = parse_media_filename(input);
            let ok_title = parsed.title == exp_title;
            let ok_year = parsed.year == exp_year;
            let ok_season = parsed.season == exp_season;
            let ok_episode = parsed.episode == exp_episode;

            if ok_title && ok_year && ok_season && ok_episode {
                println!(
                    "  [PASS] '{}' -> title='{}', year={:?}, s={:?}, e={:?}",
                    input, parsed.title, parsed.year, parsed.season, parsed.episode
                );
                pass_count += 1;
            } else {
                println!("  [FAIL] '{}' -> got (title='{}', year={:?}, s={:?}, e={:?}), exp (title='{}', year={:?}, s={:?}, e={:?})",
                    input, parsed.title, parsed.year, parsed.season, parsed.episode, exp_title, exp_year, exp_season, exp_episode);
                fail_count += 1;
            }
        }

        let parsed_multi1 = parse_media_filename("Show.S01E01E02.mkv");
        assert_eq!(
            parsed_multi1.episode_end,
            Some(2),
            "Multi-episode end must be 2"
        );
        let parsed_multi2 = parse_media_filename("Show.2x03-04.mkv");
        assert_eq!(
            parsed_multi2.episode_end,
            Some(4),
            "Multi-episode end must be 4"
        );

        let parsed_tmdb = parse_media_filename("Movie (2010) {tmdb-12345}.mkv");
        assert_eq!(
            parsed_tmdb.tmdb_id,
            Some(12345),
            "TMDB ID must be extracted"
        );

        let parsed_ambiguous = parse_media_filename("show.102.mkv");
        println!("  [VERIFY AMBIGUOUS] 'show.102.mkv': confidence={:?}, is_ambiguous={}, season={:?}, episode={:?}",
            parsed_ambiguous.confidence, parsed_ambiguous.is_ambiguous, parsed_ambiguous.season, parsed_ambiguous.episode);
        assert_eq!(
            parsed_ambiguous.confidence,
            ConfidenceLevel::Low,
            "Must flag low confidence"
        );
        assert!(
            parsed_ambiguous.is_ambiguous,
            "Must flag is_ambiguous = true"
        );
        assert_eq!(parsed_ambiguous.season, None, "Must not guess season");
        assert_eq!(parsed_ambiguous.episode, None, "Must not guess episode");
        pass_count += 1;

        let non_ascii_cases = [
            (
                "千と千尋の神隠し.2001.1080p.mkv",
                "千と千尋の神隠し",
                Some(2001),
            ),
            ("Amélie.2001.mkv", "Amélie", Some(2001)),
            ("기생충.2019.mkv", "기생충", Some(2019)),
            ("Das.Boot.1981.mkv", "Das Boot", Some(1981)),
            ("La.Vita.è.Bella.1997.mkv", "La Vita è Bella", Some(1997)),
            ("Roma.2018.mkv", "Roma", Some(2018)),
            ("Oldboy.올드보이.2003.mkv", "Oldboy 올드보이", Some(2003)),
            ("Город.бога.2002.mkv", "Город бога", Some(2002)),
            (
                "Crouching.Tiger.Hidden.Dragon.臥虎藏龍.2000.mkv",
                "Crouching Tiger Hidden Dragon 臥虎藏龍",
                Some(2000),
            ),
            (
                "Pans.Labyrinth.El.Laberinto.del.Fauno.2006.mkv",
                "Pans Labyrinth El Laberinto del Fauno",
                Some(2006),
            ),
            (
                "Cinema.Paradiso.Nuovo.Cinema.Paradiso.1988.mkv",
                "Cinema Paradiso Nuovo Cinema Paradiso",
                Some(1988),
            ),
            (
                "Seven.Samurai.七人の侍.1954.mkv",
                "Seven Samurai 七人の侍",
                Some(1954),
            ),
        ];

        for (input, exp_title, exp_year) in non_ascii_cases {
            let parsed = parse_media_filename(input);
            if parsed.title == exp_title && parsed.year == exp_year {
                println!(
                    "  [PASS Non-ASCII] '{}' -> title='{}', year={:?}",
                    input, parsed.title, parsed.year
                );
                pass_count += 1;
            } else {
                println!(
                    "  [FAIL Non-ASCII] '{}' -> got ('{}', {:?}), exp ('{}', {:?})",
                    input, parsed.title, parsed.year, exp_title, exp_year
                );
                fail_count += 1;
            }
        }

        let folder_cases = [
            (
                "/media/The Wire/Season 3/Episode 04.mkv",
                "The Wire",
                Some(3),
                Some(4),
            ),
            (
                "/media/Breaking Bad/Season 02/05.mkv",
                "Breaking Bad",
                Some(2),
                Some(5),
            ),
            (
                "/media/Series Beta/Season 1/S01E03.mkv",
                "Series Beta",
                Some(1),
                Some(3),
            ),
            ("/media/Fargo/Season 5/5x02.mkv", "Fargo", Some(5), Some(2)),
            (
                "/media/Succession/Season 04/Episode 03.mkv",
                "Succession",
                Some(4),
                Some(3),
            ),
        ];

        for (input, exp_title, exp_season, exp_episode) in folder_cases {
            let parsed = parse_media_filename(input);
            if parsed.title == exp_title
                && parsed.season == exp_season
                && parsed.episode == exp_episode
            {
                println!(
                    "  [PASS Folder-Based] '{}' -> title='{}', s={:?}, e={:?}",
                    input, parsed.title, parsed.season, parsed.episode
                );
                pass_count += 1;
            } else {
                println!(
                    "  [FAIL Folder-Based] '{}' -> got ('{}', {:?}, {:?}), exp ('{}', {:?}, {:?})",
                    input,
                    parsed.title,
                    parsed.season,
                    parsed.episode,
                    exp_title,
                    exp_season,
                    exp_episode
                );
                fail_count += 1;
            }
        }

        let held_out_recent = [
            (
                "Internal.Conflict.2024.2160p.UHD.BluRay.x265-FLUX.mkv",
                "Internal Conflict",
                Some(2024),
                None,
                None,
            ),
            (
                "Strange.Wonders.2023.1080p.BluRay.x264-ROVERS.mkv",
                "Strange Wonders",
                Some(2023),
                None,
                None,
            ),
            (
                "Moonlight.Prairie.2023.2160p.WEB-DL.mkv",
                "Moonlight Prairie",
                Some(2023),
                None,
                None,
            ),
            (
                "Deep.Space.Colony.2024.1080p.WEBRip.x264.mkv",
                "Deep Space Colony",
                Some(2024),
                None,
                None,
            ),
            (
                "Wasteland.Chronicles.S01E01.The.End.2160p.AMZN.WEB-DL.mkv",
                "Wasteland Chronicles",
                None,
                Some(1),
                Some(1),
            ),
            (
                "Dynasty.Warlords.2024.S01E01.Pilot.2160p.HULU.WEB-DL.mkv",
                "Dynasty Warlords",
                Some(2024),
                Some(1),
                Some(1),
            ),
            (
                "Gotham.Underground.S01E01.After.Hours.1080p.MAX.WEB-DL.mkv",
                "Gotham Underground",
                None,
                Some(1),
                Some(1),
            ),
            (
                "Midnight.Stalker.S01E01.1080p.NF.WEB-DL.mkv",
                "Midnight Stalker",
                None,
                Some(1),
                Some(1),
            ),
            (
                "Legal.Drama.Court.S01E08.The.Verdict.1080p.mkv",
                "Legal Drama Court",
                None,
                Some(1),
                Some(8),
            ),
            (
                "Finance.Tower.S03E01.Opening.Bell.1080p.mkv",
                "Finance Tower",
                None,
                Some(3),
                Some(1),
            ),
            (
                "MI6.Agents.S04E01.Identity.Theft.1080p.mkv",
                "MI6 Agents",
                None,
                Some(4),
                Some(1),
            ),
            (
                "[FansubGroup] Occult Romance - 01 [1080p][Multiple Subtitle].mkv",
                "Occult Romance",
                None,
                Some(1),
                Some(1),
            ),
            (
                "[FansubGroup] Soul Warriors - Final Arc - 27 (1080p).mkv",
                "Soul Warriors - Final Arc",
                None,
                Some(1),
                Some(27),
            ),
            (
                "[FansubGroup] High School Badminton - 01 [1080p].mkv",
                "High School Badminton",
                None,
                Some(1),
                Some(1),
            ),
            (
                "[FansubGroup] Fantasy Reincarnation Season 3 - 01 [1080p].mkv",
                "Fantasy Reincarnation Season 3",
                None,
                Some(1),
                Some(1),
            ),
            (
                "Family.Heritage.Trip.2024.1080p.WEB-DL.mkv",
                "Family Heritage Trip",
                Some(2024),
                None,
                None,
            ),
            (
                "Golden.Palm.Award.2024.2160p.WEB-DL.DDP5.1.mkv",
                "Golden Palm Award",
                Some(2024),
                None,
                None,
            ),
            (
                "Secret.Conclave.2024.1080p.BluRay.x264.mkv",
                "Secret Conclave",
                Some(2024),
                None,
                None,
            ),
            (
                "Ancient.Colosseum.II.2024.2160p.WEB-DL.mkv",
                "Ancient Colosseum II",
                Some(2024),
                None,
                None,
            ),
            (
                "Enchanted.Witches.2024.1080p.WEB-DL.mkv",
                "Enchanted Witches",
                Some(2024),
                None,
                None,
            ),
            (
                "The.Elixir.Experiment.2024.1080p.MUBI.WEB-DL.mkv",
                "The Elixir Experiment",
                Some(2024),
                None,
                None,
            ),
            (
                "Vampire.Castle.2024.2160p.UHD.BluRay.mkv",
                "Vampire Castle",
                Some(2024),
                None,
                None,
            ),
        ];

        for (input, exp_title, exp_year, exp_season, exp_episode) in held_out_recent {
            let parsed = parse_media_filename(input);
            if parsed.title == exp_title
                && parsed.year == exp_year
                && parsed.season == exp_season
                && parsed.episode == exp_episode
            {
                println!(
                    "  [PASS Recent] '{}' -> title='{}', year={:?}, s={:?}, e={:?}",
                    input, parsed.title, parsed.year, parsed.season, parsed.episode
                );
                pass_count += 1;
            } else {
                println!("  [FAIL Recent] '{}' -> got ('{}', {:?}, {:?}, {:?}), exp ('{}', {:?}, {:?}, {:?})", input, parsed.title, parsed.year, parsed.season, parsed.episode, exp_title, exp_year, exp_season, exp_episode);
                fail_count += 1;
            }
        }

        println!(
            "--------------------------------------------------------------------------------"
        );
        println!("TOTAL HELD-OUT CASES TESTED: {}", pass_count + fail_count);
        println!("PASSED:                      {}", pass_count);
        println!("FAILED:                      {}", fail_count);
        println!(
            "================================================================================"
        );

        assert_eq!(fail_count, 0, "All held-out test cases must pass!");
        assert!(pass_count >= 40, "Must test at least 40 new filenames");
    }

    #[test]
    fn test_y8_parser_leading_track_numbers_and_course_ordering() {
        let cases = [
            (
                "1. Introduction to Systems.mp4",
                1,
                "Introduction to Systems",
            ),
            (
                "01 - Memory Safety and Lifetimes.mkv",
                1,
                "Memory Safety and Lifetimes",
            ),
            (
                "02. Concurrency and Channels.mp4",
                2,
                "Concurrency and Channels",
            ),
            (
                "03 - Async Await Fundamentals.mp4",
                3,
                "Async Await Fundamentals",
            ),
            ("12 Advanced Macros.mp4", 12, "Advanced Macros"),
        ];

        for (input, exp_track, exp_title) in cases {
            let parsed = parse_media_filename(input);
            assert_eq!(
                parsed.track_no,
                Some(exp_track),
                "Track number mismatch for {}",
                input
            );
            assert_eq!(parsed.title, exp_title, "Title mismatch for {}", input);
        }

        let course_files = [
            "02 - Second Lecture.mp4",
            "01 - First Lecture.mp4",
            "03 - Third Lecture.mp4",
        ];
        let mut parsed_list: Vec<ParsedFilename> = course_files
            .iter()
            .map(|f| parse_course_filename(f))
            .collect();
        parsed_list.sort_by_key(|p| p.track_no.unwrap_or(9999));

        assert_eq!(parsed_list[0].track_no, Some(1));
        assert_eq!(parsed_list[0].title, "First Lecture");
        assert_eq!(parsed_list[1].track_no, Some(2));
        assert_eq!(parsed_list[1].title, "Second Lecture");
        assert_eq!(parsed_list[2].track_no, Some(3));
        assert_eq!(parsed_list[2].title, "Third Lecture");
    }
    #[test]
    fn test_bare_season_pack_with_trailing_episode() {
        // Screenshot regression: `Made.in.Korea.S01.1080p...Com.E01.mkv`
        // packs carry the season bare and the episode as a trailing
        // token after the quality tags. They used to parse as movies
        // ("Made in Korea" x every episode in Recently Scanned).
        let cases = [
            (
                "Made.in.Korea.S01.1080p.DSNP.WEB-DL.DDP5.1.H.264-4kHdHub.Com.E01.mkv",
                "Made in Korea",
                Some(1),
                Some(1),
            ),
            (
                "Made.in.Korea.S02.1080p.DSNP.WEB-DL.DUAL.DDP5.1.DV.HDR10P.H.265-4kHdHub.Com.E06.mkv",
                "Made in Korea",
                Some(2),
                Some(6),
            ),
            (
                "Made.in.Korea.S01.1080p.DSNP.WEB-DL.DDP5.1.H.264-E02.mkv",
                "Made in Korea",
                Some(1),
                Some(2),
            ),
            // Whole-season single file: season known, episode unknown —
            // still TV, never a movie.
            (
                "Made.in.Korea.S02.1080p.DSNP.WEB-DL.mkv",
                "Made in Korea",
                Some(2),
                None,
            ),
            (
                "Some.Show.Season.2.Episode.3.1080p.mkv",
                "Some Show",
                Some(2),
                Some(3),
            ),
        ];
        for (input, exp_title, exp_season, exp_episode) in cases {
            let parsed = parse_media_filename(input);
            assert_eq!(parsed.title, exp_title, "title for {input}");
            assert_eq!(parsed.season, exp_season, "season for {input}");
            assert_eq!(parsed.episode, exp_episode, "episode for {input}");
        }
        // Movies must not be swallowed by the season-pack branch.
        for movie in [
            "Troy.2004.2160p.UHD.BluRay.x265.mkv",
            "300.Rise.of.an.Empire.2014.2160p.mkv",
            "Prince.of.Persia.The.Sands.of.Time.2010.1080p.mkv",
            "2001.A.Space.Odyssey.1968.2160p.mkv",
        ] {
            let parsed = parse_media_filename(movie);
            assert_eq!(parsed.season, None, "season must stay None for {movie}");
            assert_eq!(parsed.episode, None, "episode must stay None for {movie}");
        }
    }
}

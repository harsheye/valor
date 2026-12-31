use serde::{Deserialize, Serialize};
use valor_core::models::MediaItem;
use valor_player::PlayerSnapshot;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UrlMeta {
    pub is_remote: bool,
    pub scheme: String,
    pub host: String,
    pub filename: String,
    pub sanitized_url: String,
    pub link_kind: String,
    pub is_tokenized: bool,
    pub token_keys: Vec<String>,
    pub expires_at_unix: Option<i64>,
}

impl UrlMeta {
    pub fn expiry_label(&self, now_unix: i64) -> Option<(String, bool)> {
        let exp = self.expires_at_unix?;
        let delta = exp - now_unix;
        if delta <= 0 {
            return Some((format!("Expired {} ago", fmt_span(-delta)), true));
        }
        Some((format!("Expires in {}", fmt_span(delta)), delta < 1800))
    }
}

fn fmt_span(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 86400 {
        format!("{}d {}h", s / 86400, (s % 86400) / 3600)
    } else if s >= 3600 {
        format!("{}h {}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{}m", s / 60)
    } else {
        format!("{s}s")
    }
}

pub fn fmt_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "—".into();
    }
    let b = bytes as f64;
    if b >= 1_000_000_000.0 {
        format!("{:.2} GB", b / 1_000_000_000.0)
    } else if b >= 1_000_000.0 {
        format!("{:.1} MB", b / 1_000_000.0)
    } else if b >= 1_000.0 {
        format!("{:.0} KB", b / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}

pub(crate) fn transfer_labels(snapshot: &PlayerSnapshot) -> (String, String) {
    let Some(stats) = snapshot.transfer else {
        return ("—".into(), "—".into());
    };
    let format = |n| if n == 0 { "0 B".to_owned() } else { fmt_bytes(n) };
    let prefix = if stats.estimated { "≈ " } else { "" };
    (format!("{prefix}{}", format(stats.bytes)), format!("{}/s", format(stats.bytes_per_second)))
}

#[cfg(test)]
pub(crate) fn stats_buffer_ahead(snapshot: &valor_player::PlayerSnapshot) -> f64 {
    buffer_times(snapshot).0
}

pub(crate) fn buffer_times(snapshot: &PlayerSnapshot) -> (f64, f64, f64) {
    let mut ranges: Vec<_> = snapshot.ram_ranges.iter().chain(&snapshot.disk_ranges)
        .copied().filter(|(a,b)| a.is_finite() && b.is_finite() && b > a).collect();
    ranges.sort_unstable_by(|a,b| a.0.total_cmp(&b.0));
    let mut total = 0.;
    let mut end = 0_f64;
    let mut run_start = 0.;
    let mut back = 0.;
    for (start, stop) in ranges {
        if start > end { run_start = start; }
        total += (stop - start.max(end)).max(0.);
        end = end.max(stop);
        if run_start <= snapshot.position_secs && snapshot.position_secs <= end {
            back = snapshot.position_secs - run_start;
        }
    }
    let ahead =
    snapshot.ram_ranges.iter()
        .filter(|(s, e)| *s <= snapshot.position_secs && *e >= snapshot.position_secs)
        .map(|(_, e)| (e - snapshot.position_secs).max(0.0))
        .fold(0.0_f64, f64::max);
    (ahead, total, back)
}

pub(crate) fn can_download(snapshot: &PlayerSnapshot) -> bool {
    snapshot.path.as_deref().and_then(|p| p.to_str()).is_some_and(|url| {
        let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
        (path.starts_with("https://") || path.starts_with("http://"))
            && !path.ends_with(".m3u8") && !path.ends_with(".mpd") && !path.ends_with(".m3u")
            && !path.contains("/api/valor/hls/")
    })
}

pub fn fmt_speed_kbps(kbps: u32) -> String {
    if kbps == 0 {
        return "—".into();
    }
    if kbps >= 8_000 {
        format!("{:.1} MB/s", kbps as f64 / 8_000.0)
    } else if kbps >= 1_000 {
        format!("{:.1} Mbps", kbps as f64 / 1_000.0)
    } else {
        format!("{kbps} kbps")
    }
}

fn is_secret_key(lower: &str) -> bool {
    matches!(
        lower,
        "token"
            | "auth"
            | "authorization"
            | "sig"
            | "signature"
            | "x-amz-signature"
            | "x-amz-credential"
            | "x-amz-security-token"
            | "x-goog-signature"
            | "x-goog-credential"
            | "policy"
            | "key"
            | "api_key"
            | "apikey"
            | "access_token"
            | "jwt"
            | "hash"
            | "st"
            | "hdnts"
            | "se"
            | "sp"
            | "sv"
            | "sr"
    ) || lower.contains("token")
        || lower.contains("signature")
        || lower.contains("secret")
        || lower.contains("auth")
}

fn looks_like_token_segment(seg: &str) -> bool {
    if seg.contains("::") && seg.len() >= 24 {
        return true;
    }
    seg.len() >= 32
        && seg
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-' || b == b'_' || b == b':')
}

fn parse_amz_date(raw: &str) -> Option<i64> {
    // Format: YYYYMMDDTHHMMSSZ
    if raw.len() != 16 || !raw.ends_with('Z') || raw.as_bytes()[8] != b'T' {
        return None;
    }
    let dt = chrono::NaiveDateTime::parse_from_str(raw, "%Y%m%dT%H%M%SZ").ok()?;
    Some(dt.and_utc().timestamp())
}

fn parse_unix_like(val: &str) -> Option<i64> {
    let n: i64 = val.parse().ok()?;
    // Accept epoch seconds (2020..2100) or epoch milliseconds.
    if (1_577_836_800..=4_102_444_800).contains(&n) {
        Some(n)
    } else if (1_577_836_800_000..=4_102_444_800_000).contains(&n) {
        Some(n / 1000)
    } else {
        None
    }
}

pub fn inspect_url(raw: &str) -> UrlMeta {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return UrlMeta::default();
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_remote = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("rtsp://")
        || lower.starts_with("rtmp://")
        || lower.starts_with("magnet:?");
    if !is_remote {
        let filename = std::path::Path::new(trimmed)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(trimmed)
            .to_owned();
        return UrlMeta {
            is_remote: false,
            scheme: "local".into(),
            host: "This device".into(),
            filename,
            sanitized_url: trimmed.to_owned(),
            link_kind: "Local file".into(),
            is_tokenized: false,
            token_keys: Vec::new(),
            expires_at_unix: None,
        };
    }

    if lower.starts_with("magnet:?") {
        return UrlMeta {
            is_remote: true,
            scheme: "magnet".into(),
            host: "BitTorrent".into(),
            filename: "Magnet stream".into(),
            sanitized_url: "magnet:?•••".into(),
            link_kind: "Torrent".into(),
            is_tokenized: true,
            token_keys: vec!["infohash".into()],
            expires_at_unix: None,
        };
    }

    let (scheme, rest) = trimmed.split_once("://").unwrap_or(("http", trimmed));
    let scheme = scheme.to_ascii_lowercase();
    let without_frag = rest.split('#').next().unwrap_or(rest);
    let (before_query, query) = without_frag
        .split_once('?')
        .map_or((without_frag, ""), |(a, b)| (a, b));
    let (authority, path_part) = before_query
        .split_once('/')
        .map_or((before_query, ""), |(a, b)| (a, b));
    let host = authority.split('@').next_back().unwrap_or(authority).to_owned();

    let mut path_tokenized = false;
    let mut sanitized_segments = Vec::new();
    let mut last_raw_seg = "";
    for seg in path_part.split('/').filter(|s| !s.is_empty()) {
        last_raw_seg = seg;
        if looks_like_token_segment(seg) {
            path_tokenized = true;
            sanitized_segments.push("•••".to_owned());
        } else {
            sanitized_segments.push(seg.to_owned());
        }
    }
    let filename = if last_raw_seg.is_empty() {
        host.clone()
    } else {
        last_raw_seg
            .replace("%20", " ")
            .replace("%2E", ".")
            .replace("%2e", ".")
    };

    let mut token_keys = Vec::new();
    let mut sanitized_params = Vec::new();
    let mut expires_at_unix = None;
    let mut amz_date = None;
    let mut amz_expires = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let kl = k.to_ascii_lowercase();
        if matches!(kl.as_str(), "exp" | "expires" | "expire" | "e" | "validuntil") {
            if expires_at_unix.is_none() {
                expires_at_unix = parse_unix_like(v);
            }
        } else if kl == "x-amz-date" {
            amz_date = parse_amz_date(v);
        } else if kl == "x-amz-expires" {
            amz_expires = v.parse::<i64>().ok();
        }
        if is_secret_key(&kl) {
            if !token_keys.iter().any(|x: &String| x.eq_ignore_ascii_case(k)) {
                token_keys.push(k.to_owned());
            }
            sanitized_params.push(format!("{k}=•••"));
        } else if v.len() >= 28 && !v.chars().any(|c| c == '.' || c == '/') {
            if !token_keys.iter().any(|x: &String| x.eq_ignore_ascii_case(k)) {
                token_keys.push(k.to_owned());
            }
            sanitized_params.push(format!("{k}=•••"));
        } else {
            sanitized_params.push(pair.to_owned());
        }
    }
    if expires_at_unix.is_none() {
        if let (Some(start), Some(dur)) = (amz_date, amz_expires) {
            expires_at_unix = Some(start + dur);
        }
    }

    let is_tokenized = path_tokenized || !token_keys.is_empty() || expires_at_unix.is_some();
    let sanitized_path = if sanitized_segments.is_empty() {
        String::new()
    } else {
        format!("/{}", sanitized_segments.join("/"))
    };
    let sanitized_url = if sanitized_params.is_empty() {
        format!("{scheme}://{host}{sanitized_path}")
    } else {
        format!("{scheme}://{host}{sanitized_path}?{}", sanitized_params.join("&"))
    };

    let lower_path = path_part.to_ascii_lowercase();
    let link_kind = if lower_path.contains("valor-zip/") || lower_path.ends_with(".zip") {
        "Remote ZIP".to_owned()
    } else if lower_path.contains("valor-torrent/") || lower_path.ends_with(".torrent") {
        "Torrent stream".to_owned()
    } else if lower_path.ends_with(".m3u8") {
        "HLS stream".to_owned()
    } else if lower_path.ends_with(".mpd") {
        "DASH stream".to_owned()
    } else if scheme == "rtsp" || scheme == "rtmp" {
        "Live stream".to_owned()
    } else if lower_path.contains("/api/valor/stream/") {
        "Valor Share".to_owned()
    } else if host.contains("gofile") {
        "GoFile".to_owned()
    } else {
        "Direct HTTP".to_owned()
    };

    UrlMeta {
        is_remote: true,
        scheme,
        host,
        filename,
        sanitized_url,
        link_kind,
        is_tokenized,
        token_keys,
        expires_at_unix,
    }
}

#[derive(Debug, Clone, Default)]
pub struct PlayerStatsMeta {
    pub url: UrlMeta,
    pub original_url: String,
    pub archive_info: Option<String>,
    pub source_count: usize,
    pub file_size_bytes: u64,
    pub bitrate_hint_kbps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SourceProbeState {
    #[default]
    Idle,
    Checking,
    Ready,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct MediaSourceOption {
    pub url_or_path: String,
    pub fingerprint: String,
    pub label: String,
    pub host: String,
    pub quality: String,
    pub height: u32,
    pub size_bytes: u64,
    pub is_local: bool,
    pub is_hdr: bool,
    pub is_tokenized: bool,
    pub expires_at_unix: Option<i64>,
    pub codec: Option<String>,
    pub speed_kbps: Option<u32>,
    pub latency_ms: Option<u32>,
    pub probe_state: SourceProbeState,
}

impl MediaSourceOption {
    pub fn from_media_item(item: &MediaItem) -> Self {
        let meta = inspect_url(&item.file_path);
        let height = item.height.unwrap_or_else(|| parse_height_tag(&item.file_path).unwrap_or(0));
        let quality = quality_badge(height, &item.file_path, !meta.is_remote);
        let mut parts = vec![quality.clone()];
        if item.is_hdr {
            parts.push("HDR".into());
        }
        if let Some(c) = item.video_codec.as_deref().filter(|s| !s.is_empty()) {
            parts.push(c.to_ascii_uppercase());
        }
        if item.size_bytes > 0 {
            parts.push(fmt_bytes(item.size_bytes));
        }
        Self {
            url_or_path: item.file_path.clone(),
            fingerprint: item.fingerprint.clone(),
            label: parts.join(" · "),
            host: meta.host,
            quality,
            height,
            size_bytes: item.size_bytes,
            is_local: !meta.is_remote,
            is_hdr: item.is_hdr,
            is_tokenized: meta.is_tokenized,
            expires_at_unix: meta.expires_at_unix,
            codec: item.video_codec.clone(),
            speed_kbps: None,
            latency_ms: None,
            probe_state: if meta.is_remote {
                SourceProbeState::Idle
            } else {
                SourceProbeState::Ready
            },
        }
    }
}

fn parse_height_tag(s: &str) -> Option<u32> {
    let lower = s.to_ascii_lowercase();
    if lower.contains("2160p") || lower.contains("4k") || lower.contains("uhd") {
        Some(2160)
    } else if lower.contains("1440p") {
        Some(1440)
    } else if lower.contains("1080p") {
        Some(1080)
    } else if lower.contains("720p") {
        Some(720)
    } else if lower.contains("480p") {
        Some(480)
    } else {
        None
    }
}

fn quality_badge(height: u32, path: &str, is_local: bool) -> String {
    if height >= 2000 {
        "2160p".into()
    } else if height >= 1400 {
        "1440p".into()
    } else if height >= 1000 {
        "1080p".into()
    } else if height >= 700 {
        "720p".into()
    } else if height >= 450 {
        "480p".into()
    } else if let Some(h) = parse_height_tag(path) {
        format!("{h}p")
    } else if is_local {
        "Local".into()
    } else {
        "Auto".into()
    }
}

/// Canonical identity for deduplicating the same movie or episode across
/// multiple links/archives so it shares one card and one TMDB metadata entry.
pub fn canonical_media_key(item: &MediaItem, tmdb_id: Option<u64>) -> String {
    if let Some(id) = tmdb_id.filter(|&id| id != 0) {
        if let Some(ep) = item.episode_number {
            return format!("tmdb:{id}:s{}e{ep}", item.season_number.unwrap_or(1));
        }
        return format!("tmdb:{id}");
    }
    let raw_title = item
        .series_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&item.title);
    let norm: String = raw_title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if norm.is_empty() {
        return item.fingerprint.clone();
    }
    if let Some(ep) = item.episode_number {
        format!("title:{norm}:s{}e{ep}", item.season_number.unwrap_or(1))
    } else {
        format!("title:{norm}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_transfer_labels_distinguish_cached_idle_and_estimated() {
        let mut snap = PlayerSnapshot::default();
        assert_eq!(transfer_labels(&snap), ("—".into(), "—".into()));
        snap.transfer = Some(valor_player::TransferStats::default());
        assert_eq!(transfer_labels(&snap), ("0 B".into(), "0 B/s".into()));
        snap.transfer = Some(valor_player::TransferStats {
            bytes: 2_560_000_000, bytes_per_second: 8_500_000, estimated: true,
        });
        assert_eq!(transfer_labels(&snap), ("≈ 2.56 GB".into(), "8.5 MB/s".into()));
    }

    #[test]
    fn detects_tokenized_and_expiring_urls_without_leaking_secrets() {
        let now = 1_800_000_000;
        let url = format!(
            "https://cdn.example.com/16a363203c1b14b019e13a6fc6e0::1519f6739dbbb5191dc4e46089e8b0ad/Our.Sticky.Love.S01.2160p.part2.zip?token=SUPERSECRET123&exp={}",
            now + 7200
        );
        let meta = inspect_url(&url);
        assert!(meta.is_remote);
        assert!(meta.is_tokenized);
        assert_eq!(meta.host, "cdn.example.com");
        assert_eq!(meta.link_kind, "Remote ZIP");
        assert!(!meta.sanitized_url.contains("SUPERSECRET123"));
        assert!(!meta.sanitized_url.contains("16a363203c1b14b019e13a6fc6e0"));
        let (exp_lbl, warn) = meta.expiry_label(now).unwrap();
        assert!(exp_lbl.contains("2h"), "{exp_lbl}");
        assert!(!warn);
    }

    #[test]
    fn canonical_media_key_deduplicates_same_episode_across_links() {
        let make = |fp: &str, path: &str, title: &str| MediaItem {
            peer_metadata: None,
            id: fp.into(),
            fingerprint: fp.into(),
            file_path: path.into(),
            title: title.into(),
            duration: 3600.0,
            size_bytes: 0,
            width: None,
            height: None,
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: Some("Our Sticky Love".into()),
            season_number: Some(1),
            episode_number: Some(2),
            is_missing: false,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        let a = make("zip-1", "http://127.0.0.1:1/valor-zip/a.mkv", "Our Sticky Love");
        let b = make("http-2", "https://mirror.example.com/Our.Sticky.Love.S01E02.mkv", "Our Sticky Love");
        assert_eq!(canonical_media_key(&a, None), canonical_media_key(&b, None));
        assert_eq!(canonical_media_key(&a, Some(999)), canonical_media_key(&b, Some(999)));
    }

    #[test]
    fn shell_state_consolidates_duplicate_links_under_one_entry() {
        let mut state = crate::shell_state::ShellState::new();
        let now = chrono::Utc::now();
        let make = |fp: &str, path: &str, h: u32, size: u64| MediaItem {
            peer_metadata: None,
            id: fp.into(),
            fingerprint: fp.into(),
            file_path: path.into(),
            title: "Our Sticky Love".into(),
            duration: 3600.0,
            size_bytes: size,
            width: Some(if h >= 2000 { 3840 } else { 1920 }),
            height: Some(h),
            is_hdr: h >= 2000,
            video_codec: Some("hevc".into()),
            audio_codec: None,
            series_id: Some("Our Sticky Love".into()),
            season_number: Some(1),
            episode_number: Some(2),
            is_missing: false,
            created_at: now,
            updated_at: now,
        };
        let items = vec![
            make("fp_1080", "https://fast.example.com/Our.Sticky.Love.S01E02.1080p.mkv", 1080, 2_000_000_000),
            make("fp_2160", "https://cdn.example.com/Our.Sticky.Love.S01E02.2160p.mkv", 2160, 8_000_000_000),
        ];
        state.ensure_library_models(&items, &Default::default());
        assert_eq!(state.library_cache.active_items.len(), 1);
        assert_eq!(state.library_cache.series.len(), 1);
        assert_eq!(state.library_cache.series[0].episodes.len(), 1);
        let sources = state.sources_for_fingerprint("fp_2160");
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].quality, "2160p");
        assert_eq!(sources[1].quality, "1080p");
    }
}

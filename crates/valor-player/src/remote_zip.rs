mod prefetch;
mod scheduler;
mod origin;
use valor_core::path_utils::extract_episode_code as episode;
use scheduler::{Request, CANCELLED};
mod opening;
pub use opening::Opening;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
type Result<T> = std::result::Result<T, &'static str>;
pub const ACCESS_DENIED: &str = "This link requires permission. Sign in to the provider or use a fresh link.";
pub const LINK_GONE: &str = "The provider could not find this archive. Try a new link.";
const BAD: &str = "Invalid or incomplete ZIP directory.";
const RANGE: &str = "The server must support byte ranges and return a consistent archive.";
const LAYOUT: &str = "This episode uses variable compression. Direct seeking is unavailable.";
const BLOCK: u64 = 32768;
fn take<'a>(s: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, b) = s.split_at_checked(n).ok_or(BAD)?;
    *s = b;
    Ok(a)
}
fn word(s: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(s[i..i + 2].try_into().unwrap())
}
fn long(s: &[u8], i: usize) -> u64 {
    u32::from_le_bytes(s[i..i + 4].try_into().unwrap()) as u64
}
fn wide(s: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(s[i..i + 8].try_into().unwrap())
}
pub struct Archive {
    agent: reqwest::Client,
    url: String,
    len: u64,
    tag: Option<String>,
    pub entries: Vec<Entry>,
    starts: parking_lot::Mutex<std::collections::HashMap<u64, u64>>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub part: usize,
    pub name: String,
    pub size: u64,
    offset: u64,
    packed: u64,
    method: u16,
    pub supported: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct CachedArchive {
    pub url: String,
    pub len: u64,
    pub tag: Option<String>,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub starts: std::collections::HashMap<u64, u64>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct CachedCollection {
    pub archives: Vec<CachedArchive>,
    pub entries: Vec<Entry>,
    pub saved_at_epoch_secs: i64,
}

pub fn is_cached_fresh(cached: &CachedCollection, retention_minutes: i32, now_epoch_secs: i64) -> bool {
    retention_minutes > 0
        && now_epoch_secs >= cached.saved_at_epoch_secs
        && (now_epoch_secs - cached.saved_at_epoch_secs) < i64::from(retention_minutes) * 60
}
// Some ZIP writers align the end of the file with zero padding. Only allow
// a short zero suffix after the complete comment, never arbitrary trailing data.
const MAX_PADDING: usize = 4096;

fn directory_footer(tail: &[u8]) -> Result<usize> {
    tail.windows(22)
        .enumerate()
        .rev()
        .find_map(|(i, w)| {
            if long(w, 0) != 0x06054b50 {
                return None;
            }
            let padding = tail.get(i + 22 + word(w, 20) as usize..)?;
            (padding.len() <= MAX_PADDING && padding.iter().all(|&b| b == 0)).then_some(i)
        })
        .ok_or(BAD)
}

impl Archive {
    fn fetch(&self, start: u64, n: u64) -> Result<Vec<u8>> {
        self.fetch_metered(start, n, None, &Request::new(0, true))
    }
    fn list(&mut self, suffix: Option<Vec<u8>>) -> Result<()> {
        let n = self.len.min(65633 + MAX_PADDING as u64);
        let tail = match suffix { Some(bytes) => bytes, None => self.fetch(self.len - n, n)? };
        // Small directories and the ZIP64 record often fit in the suffix
        // already fetched. Avoid another round trip for each of those ranges.
        let read_directory = |offset: u64, len: u64| -> Result<std::borrow::Cow<'_, [u8]>> {
            if let Some(start) = offset.checked_sub(self.len - n) {
                let end = start.checked_add(len).filter(|&end| end <= n).ok_or(BAD)?;
                return Ok(std::borrow::Cow::Borrowed(&tail[start as usize..end as usize]));
            }
            self.fetch(offset, len).map(std::borrow::Cow::Owned)
        };
        let i = directory_footer(&tail)?;
        let e = &tail[i..];
        if long(e, 4) != 0 {
            return Err("Multi-disk archives are unsupported.");
        }
        let (mut count, mut bytes, mut pos) = (word(e, 10) as u64, long(e, 12), long(e, 16));
        if i >= 20 && long(&tail, i - 20) == 0x07064b50 {
            let z = read_directory(wide(&tail, i - 12), 56)?;
            if long(&z, 0) != 0x06064b50 || wide(&z, 16) != 0 || long(&tail, i - 4) != 1 {
                return Err(BAD);
            }
            (count, bytes, pos) = (wide(&z, 32), wide(&z, 40), wide(&z, 48));
        }
        if count > 20000 {
            return Err(BAD);
        }
        let cd = read_directory(pos, bytes)?;
        let mut s = cd.as_ref();
        for _ in 0..count {
            let h = take(&mut s, 46)?;
            if long(h, 0) != 0x02014b50 || word(h, 34) != 0 {
                return Err(BAD);
            }
            let name = String::from_utf8_lossy(take(&mut s, word(h, 28) as usize)?).into_owned();
            let mut extra = take(&mut s, word(h, 30) as usize)?;
            take(&mut s, word(h, 32) as usize)?;
            let (mut size, mut packed, mut offset) = (long(h, 24), long(h, 20), long(h, 42));
            while !extra.is_empty() {
                let field = take(&mut extra, 4)?;
                let mut raw = take(&mut extra, word(field, 2) as usize)?;
                if word(field, 0) == 1 {
                    for v in [&mut size, &mut packed, &mut offset] {
                        if *v == 0xffffffff {
                            *v = wide(take(&mut raw, 8)?, 0)
                        }
                    }
                    break;
                }
            }
            if offset.checked_add(packed).is_none_or(|end| end > pos) {
                return Err(BAD);
            }
            if !video(&name) {
                continue;
            }
            let method = word(h, 10);
            let supported = size > 0
                && word(h, 8) & 1 == 0
                && match method {
                    0 => size == packed,
                    8 => size.checked_add(size.div_ceil(BLOCK) * 5) == Some(packed),
                    _ => false,
                };
            self.entries.push(Entry {
                part: 0,
                name,
                size,
                packed,
                offset,
                method,
                supported,
            });
        }
        self.entries
            .sort_by(|a, b| valor_core::path_utils::natural_cmp(&a.name, &b.name));
        if self.entries.is_empty() {
            return Err("No video files found in this ZIP.");
        }
        Ok(())
    }
}
fn video(name: &str) -> bool {
    matches!(
        name.rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mkv"
            | "mp4"
            | "mov"
            | "avi"
            | "webm"
            | "m4v"
            | "ts"
            | "m2ts"
            | "wmv"
            | "flv"
            | "mpg"
            | "mpeg"
    )
}
pub enum Source {
    Direct(String),
    List(Collection),
    Play(Stream),
}
#[derive(Clone)]
pub struct Collection {
    archives: Vec<Arc<Archive>>,
    pub entries: Vec<Entry>,
}
pub fn probe_speed(url: &str) -> Result<(u32, u32)> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    let direct = pixeldrain_file(url);
    let url = direct.as_deref().unwrap_or(url);
    let started = std::time::Instant::now();
    let mut resp = agent
        .get(url)
        .header("Range", "bytes=0-131071")
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403) => "Expired / denied",
            ureq::Error::StatusCode(404) => "Not found",
            _ => "Unreachable",
        })?;
    let latency_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let dl_start = std::time::Instant::now();
    let mut buf = [0u8; 16384];
    let mut total: u64 = 0;
    let mut reader = resp.body_mut().as_reader();
    while total < 131072 {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => total += n as u64,
            Err(_) => break,
        }
    }
    let elapsed_s = dl_start.elapsed().as_secs_f64().max(0.005);
    let kbps = ((total as f64 * 8.0) / 1000.0 / elapsed_s) as u32;
    Ok((kbps.max(1), latency_ms))
}

/// Only single-file share pages have a corresponding direct file endpoint.
pub fn pixeldrain_file(input: &str) -> Option<String> {
    let url = url::Url::parse(input.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let is_primary = matches!(host.as_str(), "pixeldrain.com" | "www.pixeldrain.com");
    let is_mirror = matches!(
        host.as_str(),
        "pixeldrain.dev" | "www.pixeldrain.dev" | "pixeldrain.eu.cc" | "cdn.pixeldrain.eu.cc"
    );
    if !is_primary && !is_mirror {
        return None;
    }
    let path = url.path().trim_matches('/');
    let id = if let Some(rest) = path.strip_prefix("u/") {
        rest
    } else if let Some(rest) = path.strip_prefix("api/file/").filter(|_| is_mirror) {
        rest
    } else if is_mirror && !path.contains('/') {
        path
    } else {
        return None;
    };
    if id.is_empty()
        || id.len() > 32
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    if is_mirror {
        Some(format!("https://pixeldrain.dev/api/file/{id}?download"))
    } else {
        Some(format!("https://pixeldrain.com/api/file/{id}"))
    }
}

pub fn detect(input: String) -> Result<Source> {
    let normalized = pixeldrain_file(&input).unwrap_or_else(|| input.clone());
    match detect_once(&normalized) {
        Err(RANGE) => {
            if let Some(alt) = normalized
                .strip_prefix("https://pixeldrain.com/api/file/")
                .map(|id| format!("https://pixeldrain.dev/api/file/{id}?download"))
            {
                return detect_once(&alt);
            }
            thread::sleep(Duration::from_millis(250));
            detect_once(&normalized)
        }
        other => other,
    }
}

/// Check whether a URL points to a ZIP archive by path, wrapper host, or query filename hints
/// (such as S3/R2 `response-content-disposition=attachment; filename="...zip"`).
pub fn url_hints_zip(input: &str) -> bool {
    let trimmed = input.trim();
    // Parse with the `url` crate so percent-encoded query strings are decoded cleanly.
    let Ok(u) = url::Url::parse(trimmed) else {
        return false;
    };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    // Treat known online ZIP viewer wrappers as archive links.
    if matches!(
        u.host_str(),
        Some("onlinezipviewer.com" | "www.onlinezipviewer.com")
    ) {
        return true;
    }
    // Check the URL path extension first (fast path for standard `.zip` URLs).
    if u.path().to_ascii_lowercase().ends_with(".zip") {
        return true;
    }
    // Inspect query parameters for signed storage filenames (e.g. R2/S3 content-disposition).
    u.query_pairs().any(|(key, value)| {
        let k = key.to_ascii_lowercase();
        let v = value.to_ascii_lowercase();
        if k == "response-content-disposition" || k == "content-disposition" || k == "filename" {
            // Strip quotes/whitespace around filenames inside header-like values.
            return v
                .split([';', '='])
                .map(|part| part.trim().trim_matches('"').trim_matches('\''))
                .any(|part| part.ends_with(".zip"));
        }
        false
    })
}

/// Check whether a raw HTTP Content-Disposition header advertises a `.zip` filename.
fn header_hints_zip(value: &str) -> bool {
    value
        .to_ascii_lowercase()
        .split([';', '='])
        .map(|part| part.trim().trim_matches('"').trim_matches('\''))
        .any(|part| part.ends_with(".zip"))
}

/// Split pasted input into individual links without breaking a single signed URL
/// that contains literal spaces inside its query string (for example,
/// `response-content-disposition=attachment%3B filename%3D%22...zip%22`).
pub fn split_links(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Only split a single line on whitespace when multiple tokens look like URLs
        // (contain `://`) or when spaces appear before the query string.
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        let has_extra_scheme = parts.iter().skip(1).any(|p| p.contains("://"));
        let space_in_query = parts.len() > 1 && parts[0].contains('?');
        if space_in_query && !has_extra_scheme {
            out.push(trimmed.replace(' ', "%20"));
        } else {
            out.extend(parts.into_iter().map(str::to_owned));
        }
    }
    out
}

fn detect_once(input: &str) -> Result<Source> {
    // Use query-aware splitting so single signed URLs with spaces stay intact.
    let links = split_links(input);
    if links.len() <= 1 {
        let single_input = links.into_iter().next().unwrap_or_else(|| input.to_owned());
        return single(single_input);
    }
    if links.len() > 16 {
        return Err("Open up to 16 archives at a time.");
    }
    let mut combined = Collection {
        archives: vec![],
        entries: vec![],
    };
    // Bound independent probes and merge in input order, even on a slow first host.
    let mut seen = std::collections::HashSet::new();
    let links: Vec<_> = links.into_iter().filter(|url| seen.insert(url.clone())).collect();
    let results = {
        let queue = parking_lot::Mutex::new(links.into_iter().enumerate());
        let mut results = Vec::new();
        // The queue must outlive every scoped worker.
        std::thread::scope(|workers| {
            let handles: Vec<_> = (0..4.min(seen.len())).map(|_| workers.spawn(|| {
                let mut done = Vec::new();
                loop {
                    let Some((index, link)) = queue.lock().next() else { break };
                    done.push((index, single(link)));
                }
                done
            })).collect();
            for handle in handles {
                results.extend(handle.join().map_err(|_| RANGE)?);
            }
            Ok::<_, &'static str>(())
        })?;
        results.sort_by_key(|(i, _)| *i);
        results
    };
    for (_, result) in results {
        let Source::List(list) = result? else {
            return Err("All links must point to ZIP archives.");
        };
        for archive in list.archives {
            if combined.archives.iter().any(|a| a.url == archive.url) {
                continue;
            }
            let part = combined.archives.len();
            combined
                .entries
                .extend(archive.entries.iter().cloned().map(|mut e| {
                    e.part = part;
                    e
                }));
            combined.archives.push(archive);
        }
    }
    combined.entries.sort_by_cached_key(|e| {
        episode(e.name.rsplit(['/', '\\']).next().unwrap()).unwrap_or((u32::MAX, u32::MAX))
    });
    Ok(Source::List(combined))
}
fn single(input: String) -> Result<Source> {
    let input = pixeldrain_file(&input).unwrap_or(input);
    let Ok(mut u) = url::Url::parse(&input) else {
        return Ok(Source::Direct(input));
    };
    let wrapper = matches!(
        u.host_str(),
        Some("onlinezipviewer.com" | "www.onlinezipviewer.com")
    );
    if wrapper {
        let target = u
            .query_pairs()
            .find(|(k, _)| k == "url")
            .ok_or(BAD)?
            .1
            .into_owned();
        u = url::Url::parse(&target).map_err(|_| BAD)?;
        if !matches!(u.scheme(), "http" | "https")
            || !u.username().is_empty()
            || u.password().is_some()
        {
            return Err(BAD);
        }
    }
    let path = u.path().to_ascii_lowercase();
    // Detect ZIP archives from wrapper host, path suffix, or query filename hints
    // (such as S3/R2 signed URLs with response-content-disposition).
    let known = wrapper || path.ends_with(".zip") || url_hints_zip(u.as_str());
    if !known
        && (!matches!(u.scheme(), "http" | "https")
            || video(&path)
            || path.ends_with(".m3u8")
            || path.ends_with(".mpd")
            || u.domain().is_some_and(|s| s.ends_with("gofile.io")))
    {
        return Ok(Source::Direct(input));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_recv_response(Some(Duration::from_secs(8)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .build()
        .into();
    let suffix = if known {
        let limit = 65633 + MAX_PADDING as u64;
        match agent.get(u.as_str())
            .header("Range", format!("bytes=-{limit}"))
            .header("Accept-Encoding", "identity").call() {
            Err(ureq::Error::StatusCode(401 | 403)) => return Err(ACCESS_DENIED),
            Err(ureq::Error::StatusCode(404 | 410)) => return Err(LINK_GONE),
            Err(ureq::Error::StatusCode(429 | 503)) => return Err(RANGE),
            Ok(mut response) if response.status() == 206 => (|| {
                let headers = response.headers();
                let range = headers.get("content-range")?.to_str().ok()?;
                let len = range.split_once('/')?.1.parse::<u64>().ok()?;
                let n = len.min(limit);
                if len == 0 || range != format!("bytes {}-{}/{len}", len - n, len - 1)
                    || headers.get("content-encoding").is_some_and(|v| v != "identity")
                {
                    return None;
                }
                let tag = headers.get("etag").and_then(|v| v.to_str().ok())
                    .filter(|s| s.starts_with('"')).map(String::from);
                let mut bytes = Vec::with_capacity(n as usize);
                response.body_mut().as_reader().take(n + 1).read_to_end(&mut bytes).ok()?;
                (bytes.len() == n as usize).then_some((len, tag, Some(bytes)))
            })(),
            _ => None,
        }
    } else { None };
    let (len, tag, tail) = if let Some(info) = suffix {
        info
    } else {
        let mut r = match agent
            .get(u.as_str())
            .header("Range", "bytes=0-3")
            .header("Accept-Encoding", "identity")
            .call()
        {
            Ok(r) => r,
            Err(_) if !known => return Ok(Source::Direct(input)),
            Err(ureq::Error::StatusCode(401 | 403)) => return Err(ACCESS_DENIED),
            Err(ureq::Error::StatusCode(404 | 410)) => return Err(LINK_GONE),
            Err(_) => return Err(RANGE),
        };
        if !known {
            // Also recognize extensionless archive URLs via the server's Content-Disposition header.
            let header_is_zip = r
                .headers()
                .get("content-disposition")
                .and_then(|v| v.to_str().ok())
                .is_some_and(header_hints_zip);
            let mut magic = [0; 4];
            if !header_is_zip
                && (r.body_mut().as_reader().read_exact(&mut magic).is_err() || &magic != b"PK\x03\x04")
            {
                return Ok(Source::Direct(input));
            }
        }
        if r.status() != 206 {
            return Err(RANGE);
        }
        let len = r
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok()?.strip_prefix("bytes 0-3/")?.parse().ok())
            .ok_or(RANGE)?;
        let tag = r
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .filter(|s| s.starts_with('"'))
            .map(String::from);
        (len, tag, None)
    };
    let mut archive = Archive {
        agent: origin::client()?,
        url: u.into(),
        len,
        tag,
        entries: vec![],
        starts: Default::default(),
    };
    archive.list(tail)?;
    Ok(Source::List(Collection {
        entries: archive.entries.clone(),
        archives: vec![Arc::new(archive)],
    }))
}
const PAGE: u64 = 512 * 1024;
// Reserve a quarter of the RAM budget for compressed-container pages.
// Leave at least 1 MiB per direction for mpv's packet queues.
pub(crate) fn ram_budget(config: NetworkCache) -> (usize, i32, i32) {
    let (ahead, back) = config.ram_split();
    let pages = ((ahead + back) / 8).max(2);
    let forward = ((pages * config.normalized().ram_forward_pct + 50) / 100)
        .clamp((pages - (back - 1) / 2).max(0), pages.min((ahead - 1) / 2));
    ((pages as u64 * (2 << 20) / PAGE) as usize, ahead - forward * 2, back - (pages - forward) * 2)
}

type Page = Arc<std::sync::OnceLock<Result<Vec<u8>>>>;
use valor_core::settings::NetworkCache;

struct Media {
    prefetch: prefetch::Prefetch,
    config: parking_lot::Mutex<NetworkCache>,
    near_skip: AtomicBool,
    meter: Arc<crate::transfer::Meter>,
    cache: parking_lot::Mutex<std::collections::VecDeque<(u64, Page)>>,
    disk: parking_lot::Mutex<Option<crate::disk_cache::PageCache>>,
    active_pos: std::sync::atomic::AtomicU64,
    archive: Arc<Archive>,
    start: u64,
    e: Entry,
}
impl Media {
    fn disk_identity(archive: &Archive, e: &Entry) -> String {
        format!(
            "zip\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            archive.url,
            archive.len,
            archive.tag.as_deref().unwrap_or(""),
            e.offset,
            e.packed,
            e.size,
            e.method,
        )
    }

    fn update_cache(&self, config: NetworkCache) {
        let mut current = self.config.lock();
        if *current == config { return; }
        let enable = !current.disk_enabled && config.disk_enabled;
        *current = config;
        drop(current);
        let focus = self.active_pos.load(Ordering::Relaxed);
        prefetch::Next::cancel(&mut self.prefetch.next.lock());
        self.trim_ram(&mut self.cache.lock(), config, focus, 0);
        let mut disk = self.disk.lock();
        if !config.disk_enabled {
            self.prefetch.offsets.lock().clear();
            disk.take();
        } else if let Some(cache) = disk.as_mut() {
            cache.set_config(config, self.disk_focus());
        } else if enable {
            *disk = crate::disk_cache::PageCache::open(
                &Self::disk_identity(&self.archive, &self.e), self.e.size,
                self.archive.tag.as_deref().unwrap_or(""), PAGE, config,
            );
        }
    }

    fn trim_ram(&self, cache: &mut std::collections::VecDeque<(u64, Page)>,
                config: NetworkCache, focus: u64, incoming: usize) {
        let limit = ram_budget(config).0;
        let focus = focus / PAGE * PAGE;
        let pct = config.normalized().ram_forward_pct as u64;
        while cache.len() + incoming > limit {
            let victim = cache.iter().enumerate().max_by_key(|(_, (pos, _))| {
                pos.abs_diff(focus).saturating_mul(if *pos >= focus { 100 - pct } else { pct })
            }).unwrap().0;
            cache.remove(victim);
        }
    }

    // Share in-flight reads across demuxer probes, seeks and playback.
    // Evict the page farthest from the active playhead instead of FIFO so
    // distant probes/prefetches never punch holes near the current position.
    fn page(&self, base: u64) -> Result<Page> {
        if let Some((_, page)) = self.cache.lock().iter().find(|(b, _)| *b == base) {
            return Ok(page.clone());
        }
        self.fetch_page(base, None)
    }

    fn remember(&self, base: u64, focus: u64, page: Page) {
        if self.disk.try_lock().is_some_and(|g| g.is_some()) {
            const HOT_DISK_PAGES: usize = 32;
            let mut cache = self.cache.lock();
            if let Some(pos) = cache.iter().position(|(b, _)| *b == base) {
                cache.remove(pos);
            } else {
                while cache.len() >= HOT_DISK_PAGES {
                    let victim = cache
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, (p, _))| p.abs_diff(focus))
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    cache.remove(victim);
                }
            }
            cache.push_back((base, page));
            return;
        }
        let config = *self.config.lock();
        let next = self.prefetch.next.lock();
        let reserved = next.as_ref().map_or(0, |n| {
            let first = usize::from(n.reservation.as_ref().is_some_and(|s| s.load(Ordering::Relaxed)));
            let warm = n.media.as_ref().map_or(0, |m| m.cache.lock().len());
            let pending = if n.disk_jobs { 0 } else { n.running.len() };
            (warm.max(first) + pending).min(ram_budget(config).0 - 1)
        });
        let mut cache = self.cache.lock();
        if !cache.iter().any(|(b, _)| *b == base) {
            self.trim_ram(&mut cache, config, focus, 1 + reserved);
            cache.push_back((base, page));
        }
    }

    // Distant disk writes must not displace the active RAM window. A decoder
    // arriving mid-fetch joins the same page and can retry a failed prefetch.
    fn fetch_page(&self, base: u64, epoch: Option<u64>) -> Result<Page> {
        let speculative = epoch.is_some();
        let demand = !speculative
            && (self.prefetch.owner.get().is_none()
                || self.prefetch.promoted.load(Ordering::Acquire));
        for delay in [0, 250, 750, 1500, 2500] {
            if delay > 0 {
                thread::sleep(Duration::from_millis(delay));
            }
            if self.prefetch.retired.load(Ordering::Acquire) {
                return Err(BAD);
            }
            if epoch.is_some_and(|e| e != self.epoch()) {
                return Err(CANCELLED);
            }
            let (page, request) = {
                let mut pending = self.prefetch.pending.lock();
                if let Some((_, page)) = self.cache.lock().iter().find(|(p, _)| *p == base) {
                    return Ok(page.clone());
                }
                pending
                    .entry(base)
                    .or_insert_with(|| {
                        (
                            Page::default(),
                            Arc::new(Request::new(epoch.unwrap_or_else(|| self.epoch()), demand)),
                        )
                    })
                    .clone()
            };
            if demand {
                request.promote();
            }
            let result = page.get_or_init(|| {
                if let Some(data) = self.staged_read(base)? {
                    return Ok(data);
                }
                if let Some(cached) = self.disk.lock().as_mut().and_then(|d| d.read(base)) {
                    return Ok(cached);
                }
                let data = self.read(base, PAGE.min(self.e.size - base), &request)?;
                if request.cancelled(Some(self)) {
                    return Err(CANCELLED);
                }
                if !self.store_staged(base, &data)? {
                    let focus = self.disk_focus();
                    if let Some(disk) = self.disk.lock().as_mut() {
                        if request.cancelled(Some(self)) {
                            return Err(CANCELLED);
                        }
                        disk.write(base, &data, focus);
                    }
                }
                Ok(data)
            });
            if result.is_ok() && !self.reserve_staged(base, &page) {
                let focus = self.disk_focus();
                if !speculative || (base >= focus && base <= focus.saturating_add(8 * PAGE)) {
                    self.remember(base, focus, page.clone());
                }
            }
            let mut pending = self.prefetch.pending.lock();
            if pending
                .get(&base)
                .is_some_and(|(p, _)| Arc::ptr_eq(p, &page))
            {
                pending.remove(&base);
            }
            match result {
                Ok(_) => return Ok(page),
                Err(RANGE | CANCELLED) if !speculative => continue,
                Err(e) => return Err(*e),
            }
        }
        Err(RANGE)
    }
    fn obsolete(&self) -> bool {
        if self.prefetch.retired.load(Ordering::Acquire) {
            return true;
        }
        let Some(owner) = self.prefetch.owner.get() else {
            return false;
        };
        if self.prefetch.promoted.load(Ordering::Acquire) {
            return false;
        }
        let Some(owner) = owner.upgrade() else {
            return !self.prefetch.promoted.load(Ordering::Acquire);
        };
        let slot = owner.prefetch.next.lock();
        !self.prefetch.promoted.load(Ordering::Acquire)
            && !slot.as_ref().is_some_and(|n| n.matches(self))
    }

    // The owner slot serializes staged reads/writes with lease transfer.
    // Never wait for a page or an origin connection while holding it.
    fn staged_read(&self, base: u64) -> Result<Option<Vec<u8>>> {
        let Some(owner) = self.prefetch.owner.get() else {
            return Ok(None);
        };
        if self.prefetch.promoted.load(Ordering::Acquire) {
            return Ok(None);
        }
        let Some(owner) = owner.upgrade() else {
            return if self.prefetch.promoted.load(Ordering::Acquire) {
                Ok(None)
            } else {
                Err(BAD)
            };
        };
        let slot = owner.prefetch.next.lock();
        if self.prefetch.promoted.load(Ordering::Acquire) {
            return Ok(None);
        }
        if !slot.as_ref().is_some_and(|n| n.matches(self)) {
            return Err(BAD);
        }
        let mut disk = owner.disk.lock();
        let Some(d) = disk.as_mut() else {
            return Ok(None);
        };
        let id = Self::disk_identity(&self.archive, &self.e);
        if !d.stage(&id, self.e.size, self.archive.tag.as_deref().unwrap_or("")) {
            return Ok(None);
        }
        Ok(d.read_staged(base))
    }

    fn store_staged(&self, base: u64, data: &[u8]) -> Result<bool> {
        let Some(owner) = self.prefetch.owner.get() else {
            return Ok(false);
        };
        if self.prefetch.promoted.load(Ordering::Acquire) {
            return Ok(false);
        }
        let Some(owner) = owner.upgrade() else {
            return Ok(false);
        };
        let slot = owner.prefetch.next.lock();
        if self.prefetch.promoted.load(Ordering::Acquire) {
            return Ok(false);
        }
        if !slot.as_ref().is_some_and(|n| n.matches(self)) {
            return Err(BAD);
        }
        let focus = owner.disk_focus();
        if let Some(d) = owner.disk.lock().as_mut() {
            d.write_staged(base, data, focus);
        }
        Ok(true)
    }

    fn reserve_staged(&self, base: u64, page: &Page) -> bool {
        if self.prefetch.promoted.load(Ordering::Acquire) {
            return false;
        }
        let Some(owner) = self.prefetch.owner.get().and_then(|w| w.upgrade()) else {
            return false;
        };
        let slot = owner.prefetch.next.lock();
        let Some(next) = slot.as_ref().filter(|n| n.matches(self)) else {
            return false;
        };
        if base != 0 && next.disk_jobs && !next.prepare {
            return true;
        }
        let config = *owner.config.lock();
        let limit = ram_budget(config).0;
        let forward =
            (limit * config.normalized().ram_forward_pct as usize / 100).clamp(1, limit - 1);
        let focus = owner.disk_focus();
        let mut active = owner.cache.lock();
        let mut warm = self.cache.lock();
        if warm.len() >= forward || warm.iter().any(|(p, _)| *p == base) {
            return true;
        }
        while active.len() + warm.len() >= limit {
            let Some(i) = active.iter().position(|(p, _)| *p < focus) else {
                return true;
            };
            active.remove(i);
        }
        warm.push_back((base, page.clone()));
        true
    }

    fn read(&self, pos: u64, n: u64, request: &Request) -> Result<Vec<u8>> {
        if self.e.method == 0 {
            return self.archive.fetch_metered(self.start + pos, n, Some(self), request);
        }
        // Only accept a regular sequence of byte-aligned stored DEFLATE blocks.
        let first = pos / BLOCK;
        let last = (pos + n - 1) / BLOCK;
        let from = first * (BLOCK + 5);
        let to = ((last + 1) * (BLOCK + 5)).min(self.e.packed);
        let buf = self.archive.fetch_metered(self.start + from, to - from, Some(self), request)?;
        let mut raw = buf.as_slice();
        let mut data = Vec::with_capacity(n as usize);
        for j in first..=last {
            let base = j * BLOCK;
            let len = (self.e.size - base).min(BLOCK);
            let header = take(&mut raw, 5)?;
            if header[0] != u8::from(base + len == self.e.size)
                || word(header, 1) != len as u16
                || word(header, 3) != !(len as u16)
            {
                return Err(LAYOUT);
            }
            let bytes = take(&mut raw, len as usize)?;
            data.extend_from_slice(
                &bytes[pos.saturating_sub(base) as usize..(pos + n - base).min(len) as usize],
            );
        }
        Ok(data)
    }
}
pub struct Stream {
    pub url: String,
    pub urls: Vec<String>,
    pub index: usize,
    stop: Arc<AtomicBool>,
    playlist: Arc<Playlist>,
}
fn merge_byte_pages(offsets: &[u64], page_size: u64, total_size: u64) -> Vec<(u64, u64)> {
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for &b in offsets {
        if b >= total_size {
            continue;
        }
        let end = b.saturating_add(page_size).min(total_size);
        if let Some(last) = ranges.last_mut().filter(|last| last.1 >= b) {
            last.1 = last.1.max(end);
        } else {
            ranges.push((b, end));
        }
    }
    ranges
}

impl Stream {
    pub fn connections(&self, url: &str) -> Option<(usize, usize)> {
        let current = self.playlist.current.try_lock()?;
        url.ends_with(&current.0).then(|| {
            let extra = current.1.prefetch.next.try_lock()
                .and_then(|s| s.as_ref()?.media.as_ref().map(|m| m.meter.active())).unwrap_or(0);
            (current.1.meter.active() + extra, scheduler::CONNECTIONS)
        })
    }

    pub fn transfer(&self, url: &str) -> Option<crate::TransferStats> {
        let current = self.playlist.current.try_lock()?;
        url.ends_with(&current.0).then(|| {
            let mut stats = current.1.meter.stats();
            // Keep cumulative bytes attributed to their own episode.
            if let Some(speed) = current.1.prefetch.next.try_lock()
                .and_then(|s| s.as_ref()?.media.as_ref().map(|m| m.meter.stats().bytes_per_second)) {
                stats.bytes_per_second += speed;
            }
            stats
        })
    }

    // Approximate byte-offset time spans for verified ZIP pages. Linear byte->time
    // scaling drifts from real PTS on VBR media, so do not mix these into mpv's
    // PTS-aligned seekbar ram_ranges. Merge contiguous byte ranges in integer math
    // first so IEEE 754 rounding cannot introduce phantom gaps.
    pub fn buffered(&self, url: &str, duration: f64) -> Vec<(f64, f64)> {
        let Some(current) = self.playlist.current.try_lock() else {
            return vec![];
        };
        if duration <= 0. || !url.ends_with(&current.0) {
            return vec![];
        }
        let media = &current.1;
        let size = media.e.size;
        if size == 0 {
            return vec![];
        }
        let offsets = media.prefetch.offsets.lock();
        let anchor = *media.prefetch.anchor.lock();
        let to_time = |byte: u64| -> f64 {
            if let Some((at_t, at_b)) = anchor.filter(|&(t, b)| t > 0. && t < duration && b > 0 && b < size) {
                if byte <= at_b {
                    at_t * (byte as f64 / at_b as f64)
                } else {
                    at_t + (duration - at_t) * ((byte - at_b) as f64 / (size - at_b) as f64)
                }
            } else {
                byte as f64 * (duration / size as f64)
            }
        };
        merge_byte_pages(&offsets, PAGE, size)
            .into_iter()
            .map(|(a, b)| (to_time(a), to_time(b)))
            .collect()
    }

    pub fn set_network_cache(&self, config: NetworkCache) {
        let mut settings = self.playlist.cache.lock();
        if *settings == config { return; }
        *settings = config;
        self.playlist.cache_changed.store(true, Ordering::Release);
    }

    // Fetch around the estimated landing point, including keyframe preroll.
    // Only the demuxer decides the actual seek offset. Use the same bounded
    // cache and pending reads as the decoder, including in RAM-only mode.
    pub fn warm_skip(&self, url: &str, end: f64, duration: f64) {
        let Some(current) = self.playlist.current.try_lock() else { return };
        if !url.ends_with(&current.0) || !(0. < end && end < duration) { return; }
        let media = current.1.clone();
        let base = ((end / duration * media.e.size as f64) as u64 / PAGE) * PAGE;
        if media.prefetch.landing.lock().replace(base) == Some(base) { return; }
        let count = (ram_budget(*media.config.lock()).0 / 2).clamp(1, 6);
        for lane in 0..count.min(2) {
            let media = media.clone();
            let epoch = media.epoch();
            scheduler::submit(move || {
                for i in (lane..count).step_by(2) {
                    if *media.prefetch.landing.lock() != Some(base) { break; }
                    let Some(pos) = base.checked_add_signed([0,-1,1,-2,2,3][i] * PAGE as i64) else { continue };
                    if pos >= media.e.size || media.cache.lock().iter().any(|(p, _)| *p == pos) { continue; }
                    if let Ok(page) = media.fetch_page(pos, Some(epoch)) {
                        media.remember(pos, media.disk_focus(), page);
                    }
                }
            });
        }
    }

    pub fn update_playback(&self, url: &str, snapshot: &crate::PlayerSnapshot, until_skip: Option<f64>, auto_next: bool, terminal: bool, opening: &Opening) {
        use crate::PlaybackState;
        let Some(current) = self.playlist.current.try_lock() else { return };
        if !url.ends_with(&current.0) { return; }
        let media = &current.1;
        let duration = snapshot.duration_secs;
        let ready = matches!(snapshot.state, PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Paused)
            && !snapshot.seek_in_progress && duration.is_finite() && duration > 1.
            && snapshot.position_secs.is_finite();
        let seeking = snapshot.seek_in_progress && media.prefetch.window.lock().take().is_some();
        if seeking {
            media.cancel_reads();
            *media.prefetch.landing.lock() = None;
        }
        let buffered = snapshot.ram_ranges.iter()
            .filter(|(a, b)| *a <= snapshot.position_secs && *b > snapshot.position_secs)
            .map(|(_, b)| *b - snapshot.position_secs)
            .fold(0.0, f64::max);
        // Only a terminal skip shortens the episode. Never warm a queue
        // neighbor in place of a recap, intro or post-credits scene.
        let remaining = if terminal { until_skip.unwrap_or(duration - snapshot.position_secs) }
            else { duration - snapshot.position_secs };
        let candidate = (auto_next && !snapshot.shuffle
            && snapshot.repeat != crate::queue::RepeatMode::One
            && snapshot.position_secs > 0. && (0. ..=120.).contains(&remaining)
            && (until_skip.is_none() || terminal))
            .then(|| snapshot.queue.get(snapshot.queue_index + 1))
            .flatten().and_then(|q| q.path.to_str())
            .and_then(|path| path.strip_prefix(url.strip_suffix(&current.0)?))
            .filter(|route| *route != current.0 && self.playlist.routes.contains_key(*route));
        let Some(mut next) = media.prefetch.next.try_lock() else { return };
        // Once Next has been sent the UI consumes the credits marker. A
        // final frame of the old episode must not discard the warmed entry
        // while mpv is opening the new URL, even for unusually long credits.
        if candidate.is_none() && auto_next && !snapshot.shuffle
            && snapshot.repeat != crate::queue::RepeatMode::One
            && next.as_ref().is_some_and(|n| n.handoff.is_some_and(|t| t.elapsed() < Duration::from_secs(3)))
        {
            return;
        }
        // mpv can drop the reported packet window at EOF. Fully resident
        // entries no longer compete with the next episode for bandwidth.
        let can_start = ready && snapshot.state == PlaybackState::Playing
            && (remaining <= 0.1
                || (!snapshot.remote_starving && buffered >= remaining.min(8.))
                || media.cache.try_lock().is_some_and(|pages| {
                    pages.len() as u64 == media.e.size.div_ceil(PAGE)
                }));
        if next.as_ref().map(|n| n.route.as_str()) != candidate
            || (!can_start && next.as_ref().is_some_and(|n| n.reservation.is_none()))
        {
            prefetch::Next::cancel(&mut next);
        }
        if next.is_none() && can_start {
            *next = candidate.map(|route| prefetch::Next {
                route: route.into(), ..Default::default()
            });
        }
        if let Some(next) = next.as_mut() {
            if terminal && remaining <= 0.1 && can_start {
                next.handoff.get_or_insert_with(std::time::Instant::now);
            }
            next.enabled = can_start;
            next.prepare = remaining <= 30.;
            next.opening.clone_from(opening);
        }
        drop(next);
        media.near_skip.store(!ready || until_skip.is_some_and(|s| s <= buffered + 20.), Ordering::Relaxed);
        *media.prefetch.window.lock() = ready.then(|| {
            let rate = media.e.size as f64 / duration;
            let streaming = media.prefetch.streaming.load(Ordering::Relaxed);
            let active = media.active_pos.load(Ordering::Relaxed);
            let pos = snapshot
                .zip_byte_position
                .filter(|&p| p < media.e.size)
                .map(|p| if streaming { p.min(active.saturating_add(PAGE)) } else { p })
                .unwrap_or_else(|| {
                    let linear = (snapshot.position_secs * rate) as u64;
                    if streaming { linear.min(active.saturating_add(PAGE)) } else { linear }
                });
            if snapshot.position_secs > 0.5 && snapshot.position_secs < duration - 0.5 && pos > 0 && pos < media.e.size {
                *media.prefetch.anchor.lock() = Some((snapshot.position_secs, pos));
            }
            prefetch::Window {
                focus: pos / PAGE * PAGE,
                rate,
                until_skip,
                updated: std::time::Instant::now(),
            }
        });
    }

    /// Pause speculative prefetching while keeping in-flight reads and warm
    /// RAM/disk pages intact across short visits to the Library.
    pub fn pause_prefetch(&self) {
        if let Some(current) = self.playlist.current.try_lock() {
            *current.1.prefetch.window.lock() = None;
            prefetch::Next::cancel(&mut current.1.prefetch.next.lock());
        }
    }

    pub fn stop_prefetch(&self) {
        if let Some(current) = self.playlist.current.try_lock() {
            *current.1.prefetch.window.lock() = None;
            current.1.cancel_reads();
            current.1.near_skip.store(true, Ordering::Relaxed);
            prefetch::Next::cancel(&mut current.1.prefetch.next.lock());
        }
    }

    pub fn cached_start(&self) -> Option<(String, u64, u64)> {
        let cur = self.playlist.current.try_lock()?;
        Some((cur.1.archive.url.clone(), cur.1.e.offset, cur.1.start))
    }

    pub fn discard_disk_cache(&self) {
        if let Some(current) = self.playlist.current.try_lock() {
            if let Some(disk) = current.1.disk.lock().as_mut() {
                disk.discard_on_drop();
            }
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop_prefetch();
    }
}
impl Archive {
    fn open_with_cache(self: Arc<Self>, e: Entry, config: NetworkCache) -> Result<Arc<Media>> {
        self.open_requested(e, config, &Request::new(0, true))
    }
    fn open_requested(self: Arc<Self>, e: Entry, config: NetworkCache, request: &Request) -> Result<Arc<Media>> {
        let cached_start = self.starts.lock().get(&e.offset).copied();
        let start = if let Some(s) = cached_start {
            s
        } else {
            let h = self.fetch_metered(e.offset, 30, None, request)?;
            if long(&h, 0) != 0x04034b50 || word(&h, 8) != e.method || word(&h, 6) & 1 != 0 {
                return Err(BAD);
            }
            let s = e.offset + 30 + word(&h, 26) as u64 + word(&h, 28) as u64;
            self.starts.lock().insert(e.offset, s);
            s
        };
        if start.checked_add(e.packed).is_none_or(|end| {
            end > self.len
                || self
                    .entries
                    .iter()
                    .any(|other| other.offset > e.offset && other.offset < end)
        }) {
            self.starts.lock().remove(&e.offset);
            return Err(BAD);
        }
        let id = Media::disk_identity(&self, &e);
        let disk = crate::disk_cache::PageCache::open(
            &id,
            e.size,
            self.tag.as_deref().unwrap_or(""),
            PAGE,
            config,
        );
        let warm = disk.as_ref().is_some_and(|d| !d.offsets().is_empty());
        let media = Arc::new(Media {
            prefetch: Default::default(),
            config: parking_lot::Mutex::new(config),
            near_skip: AtomicBool::new(!warm),
            archive: self,
            cache: Default::default(),
            disk: parking_lot::Mutex::new(disk),
            meter: Default::default(),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            start,
            e,
        });
        if media.e.method == 8 {
            // Validate independent stored-DEFLATE blocks under the same
            // origin permit limit and cancellation token.
            let mut blocks = [0, media.e.size / 2 / BLOCK, (media.e.size - 1) / BLOCK].to_vec();
            blocks.dedup();
            std::thread::scope(|scope| {
                let media = &media;
                let probes: Vec<_> = blocks.into_iter().map(|block| {
                    scope.spawn(move || media.read(block * BLOCK, 1, request))
                }).collect();
                for probe in probes {
                    probe.join().map_err(|_| RANGE)??;
                }
                Ok::<_, &'static str>(())
            })?;
        }
        Ok(media)
    }
}
struct Playlist {
    cache_changed: AtomicBool,
    routes: std::collections::HashMap<String, (Arc<Archive>, Entry)>,
    current: parking_lot::Mutex<(String, Arc<Media>)>,
    cache: parking_lot::Mutex<NetworkCache>,
}
impl Playlist {
    fn warm_next(&self, current: &Arc<Media>) {
        let mut slot = current.prefetch.next.lock();
        let Some(next) = slot.as_mut() else { return };
        if !next.enabled || current.meter.active() >= 3
            || current.meter.cooldown(std::time::Instant::now()).is_some() {
            return;
        }
        if next.reservation.is_some() {
            next.advance(current);
            return;
        }
        let Some((archive, entry)) = self.routes.get(&next.route).cloned() else {
            return;
        };
        // Reserve the header first. It provides the next entry's own time scale.
        let config = *current.config.lock();
        let mut cache = current.cache.lock();
        if cache.len() >= ram_budget(config).0 {
            let focus = current.disk_focus();
            let Some(index) = cache
                .iter()
                .enumerate()
                .filter(|(_, (p, _))| *p < focus)
                .min_by_key(|(_, (p, _))| *p)
                .map(|(i, _)| i)
            else {
                return;
            };
            cache.remove(index);
        }
        let reservation = Arc::new(AtomicBool::new(true));
        next.reservation = Some(reservation.clone());
        let opening_media = next.opening_media.clone();
        let probe = next.probe.clone();
        let owner = Arc::downgrade(current);
        if !scheduler::submit(move || {
            let ram_only = NetworkCache {
                disk_enabled: false,
                ..config
            };
            let Ok(media) = opening_media
                .get_or_init(|| archive.open_requested(entry, ram_only, &probe))
                .clone()
            else {
                reservation.store(false, Ordering::Relaxed);
                return;
            };
            {
                let Some(owner) = owner.upgrade() else { return };
                let mut slot = owner.prefetch.next.lock();
                let Some(n) = slot.as_mut() else { return };
                if !n
                    .reservation
                    .as_ref()
                    .is_some_and(|r| Arc::ptr_eq(r, &reservation))
                {
                    return;
                }
                static GENERATION: std::sync::atomic::AtomicU64 =
                    std::sync::atomic::AtomicU64::new(1);
                media.prefetch.generation.store(
                    GENERATION.fetch_add(1, Ordering::Relaxed),
                    Ordering::Relaxed,
                );
                let _ = media.prefetch.owner.set(Arc::downgrade(&owner));
                n.media = Some(media.clone());
            }
            // Publish before reading so an immediate switch joins this page.
            // Speculation gets one attempt, leaving retries to the decoder.
            if let Ok(page) = media.fetch_page(0, Some(media.epoch())) {
                let duration = opening::duration(page.get().unwrap().as_ref().unwrap());
                if let Some(owner) = owner.upgrade() {
                    if let Some(n) = owner
                        .prefetch
                        .next
                        .lock()
                        .as_mut()
                        .filter(|n| n.media.as_ref().is_some_and(|m| Arc::ptr_eq(m, &media)))
                    {
                        n.header = Some(duration);
                    }
                }
            } else {
                reservation.store(false, Ordering::Relaxed);
            }
        }) {
            next.reservation = None;
        }
    }

}

impl Collection {
    pub fn to_cached(&self, saved_at_epoch_secs: i64) -> CachedCollection {
        CachedCollection {
            archives: self
                .archives
                .iter()
                .map(|a| CachedArchive {
                    url: a.url.clone(),
                    len: a.len,
                    tag: a.tag.clone(),
                    entries: a.entries.clone(),
                    starts: a.starts.lock().clone(),
                })
                .collect(),
            entries: self.entries.clone(),
            saved_at_epoch_secs,
        }
    }

    pub fn from_cached(cached: CachedCollection) -> Result<Self> {
        let agent = origin::client()?;
        let archives = cached
            .archives
            .into_iter()
            .map(|a| {
                Arc::new(Archive {
                    agent: agent.clone(),
                    url: a.url,
                    len: a.len,
                    tag: a.tag,
                    entries: a.entries,
                    starts: parking_lot::Mutex::new(a.starts),
                })
            })
            .collect();
        Ok(Self {
            archives,
            entries: cached.entries,
        })
    }

    pub fn select(self, index: usize) -> Result<Source> {
        self.select_with_cache(index, NetworkCache::default())
    }

    pub fn select_with_cache(self, index: usize, config: NetworkCache) -> Result<Source> {
        if !self.entries.get(index).is_some_and(|e| e.supported) {
            return Err(LAYOUT);
        }
        let index = self.entries[..index].iter().filter(|e| e.supported).count();
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| RANGE)?;
        listener.set_nonblocking(true).map_err(|_| RANGE)?;
        let mut key = [0; 24];
        getrandom::fill(&mut key).map_err(|_| RANGE)?;
        let mut routes = std::collections::HashMap::new();
        let mut urls = vec![];
        let addr = listener.local_addr().map_err(|_| RANGE)?;
        let mut selected = None;
        for e in self.entries.into_iter().filter(|e| e.supported) {
            let name = e
                .name
                .rsplit(['/', '\\'])
                .next()
                .unwrap()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._-".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>();
            let route = format!(
                "/valor-zip/{}/{}/{name}",
                blake3::hash(&key).to_hex(),
                urls.len()
            );
            let archive = self.archives[e.part].clone();
            if urls.len() == index {
                selected = Some((route.clone(), archive.clone().open_with_cache(e.clone(), config)?));
            }
            urls.push(format!("http://{addr}{route}"));
            routes.insert(route, (archive, e));
        }
        let media = Arc::new(Playlist {
            cache_changed: AtomicBool::new(false),
            routes,
            current: parking_lot::Mutex::new(selected.ok_or(BAD)?),
            cache: parking_lot::Mutex::new(config),
        });
        let url = urls[index].clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stream = Stream {
            playlist: media.clone(),
            urls,
            index,
            url,
            stop: stop.clone(),
        };
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                // Coalesce slider edits off the UI thread. Serialize disk
                // lease changes with episode switches.
                if media.cache_changed.swap(false, Ordering::Acquire) {
                    let current = media.current.lock();
                    let config = *media.cache.lock();
                    current.1.update_cache(config);
                }
                if let Some(current) = media.current.try_lock() {
                    let full = current.1.fill();
                    if full || current.1.prefetch.next.lock().is_some() {
                        media.warm_next(&current.1);
                    }
                }
                if Arc::strong_count(&media) < 18 {
                    if let Ok((socket, _)) = listener.accept() {
                        let (m, s) = (media.clone(), stop.clone());
                        thread::spawn(move || {
                            if let Err(_err) = serve(socket, &m, &s) {
                                #[cfg(test)]
                                eprintln!("serve {_err}");
                            }
                        });
                        continue;
                    }
                }
                thread::sleep(Duration::from_millis(15));
            }
        });
        Ok(Source::Play(stream))
    }
}
fn bounds(value: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    let start = if a.is_empty() {
        size.saturating_sub(b.parse().ok()?)
    } else {
        a.parse().ok()?
    };
    let end = if a.is_empty() || b.is_empty() {
        size - 1
    } else {
        b.parse::<u64>().ok()?.min(size - 1)
    };
    (start <= end).then_some((start, end))
}
pub(crate) struct Preparation {
    playlist: Arc<Playlist>,
    route: String,
    pub generation: u64,
    pub path: std::path::PathBuf,
    pub start: f64,
}

impl Preparation {
    pub fn promote(&self) -> bool {
        self.playlist
            .resolve(&self.route, Some(self.generation), true)
            .is_ok()
    }
}

impl Stream {
    pub(crate) fn preparation(&self, url: &str) -> std::result::Result<Option<Preparation>, ()> {
        let current = self.playlist.current.try_lock().ok_or(())?;
        let Some(prefix) = url.strip_suffix(&current.0) else {
            return Ok(None);
        };
        let slot = current.1.prefetch.next.try_lock().ok_or(())?;
        let Some(next) = slot.as_ref() else {
            return Ok(None);
        };
        if !next.prepare || next.opening.pending || next.header.is_none() {
            return Ok(None);
        }
        let Some(media) = next.media.as_ref() else {
            return Ok(None);
        };
        Ok(Some(Preparation {
            playlist: self.playlist.clone(),
            route: next.route.clone(),
            generation: media.prefetch.generation.load(Ordering::Relaxed),
            path: format!("{prefix}{}", next.route).into(),
            start: next.opening.start(next.header.flatten()),
        }))
    }
}

impl Playlist {
    fn resolve(
        &self,
        route: &str,
        generation: Option<u64>,
        commit: bool,
    ) -> std::io::Result<Arc<Media>> {
        let (archive, entry) = self
            .routes
            .get(route)
            .ok_or_else(|| std::io::Error::other(BAD))?;
        let mut current = self.current.lock();
        if let Some(id) = generation {
            let media = if current.0 == route {
                current.1.clone()
            } else {
                let slot = current.1.prefetch.next.lock();
                slot.as_ref()
                    .filter(|n| n.route == route)
                    .and_then(|n| n.media.clone())
                    .ok_or_else(|| std::io::Error::other(BAD))?
            };
            if id == 0 || media.prefetch.generation.load(Ordering::Relaxed) != id {
                return Err(std::io::Error::other(BAD));
            }
            if !commit {
                return Ok(media);
            }
        }
        if current.0 != route {
            let cache_cfg = *self.cache.lock();
            // Release the previous episode's disk cache lease before opening the next one.
            *current.1.prefetch.window.lock() = None;
            current.1.retire();
            *current.1.prefetch.landing.lock() = None;
            let old = current.1.clone();
            // Keep the same order as staged_read, store_staged and Next::advance:
            // playlist current -> owner next -> owner disk. Never invert it.
            let mut slot = old.prefetch.next.lock();
            if slot.as_ref().is_some_and(|n| n.route != route) {
                prefetch::Next::cancel(&mut slot);
            }
            let candidate = slot.take();
            // Only an already published Media needs serialization across
            // lease transfer. Never hold this guard across an origin open.
            let transfer = candidate
                .as_ref()
                .is_some_and(|n| n.media.is_some())
                .then_some(slot);
            // If an early Next races the local ZIP header probe, join that
            // same open. Its initializer never acquires the owner slot.
            let warm = candidate.and_then(|n| {
                if n.media.is_some() {
                    return n.media;
                }
                n.reservation?;
                n.probe.promote();
                let ram_only = NetworkCache {
                    disk_enabled: false,
                    ..cache_cfg
                };
                n.opening_media
                    .get_or_init(|| archive.clone().open_with_cache(entry.clone(), ram_only))
                    .clone()
                    .ok()
            });
            let disk = current.1.disk.lock().take();
            let next = if let Some(media) = warm {
                let identity = Media::disk_identity(&media.archive, &media.e);
                if let Some(staged) = disk.and_then(|d| d.promote(&identity)) {
                    *media.disk.lock() = Some(staged);
                }
                media.update_cache(cache_cfg);
                media.prefetch.promoted.store(true, Ordering::Release);
                media
            } else {
                drop(disk);
                archive
                    .clone()
                    .open_with_cache(entry.clone(), cache_cfg)
                    .map_err(std::io::Error::other)?
            };
            drop(transfer);
            *current = (route.to_owned(), next);
        }
        Ok(current.1.clone())
    }
}

fn serve(mut socket: TcpStream, playlist: &Playlist, stop: &AtomicBool) -> std::io::Result<()> {
    // Bound loopback buffering so a paused demuxer also slows the origin.
    let _ = socket2::SockRef::from(&socket).set_send_buffer_size(128 * 1024);
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(4)))?;
    socket.set_write_timeout(Some(Duration::from_secs(300)))?;
    let mut lines = BufReader::new((&socket).take(16384)).lines();
    let Some(Ok(line)) = lines.next() else {
        return Ok(());
    };
    let mut fields = line.split_whitespace();
    let verb = fields.next().unwrap_or("");
    if !matches!(verb, "HEAD" | "GET") {
        return Ok(());
    }
    let route = fields.next().unwrap_or_default();
    let (route, generation) = match route.split_once("?prepare=") {
        Some((route, id)) => (route, Some(id.parse::<u64>().map_err(std::io::Error::other)?)),
        None => (route, None),
    };
    let media = playlist.resolve(route, generation, false)?;
    let m = &media;
    let size = m.e.size;
    let mut range = None;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("range") {
                range = Some(v.trim().to_owned())
            }
        }
    }
    let (mut pos, end, status) = if let Some(r) = range {
        let Some((a, b)) = bounds(&r, size) else {
            return write!(socket,"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n");
        };
        (
            a,
            b,
            format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{size}"),
        )
    } else {
        (0, size - 1, "200 OK".into())
    };
    write!(socket,"HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",end-pos+1)?;
    if verb == "HEAD" {
        return Ok(());
    }
    let streaming_read = end + 1 == size || end.saturating_sub(pos) >= PAGE;
    let mut ahead = pos / PAGE * PAGE;
    while pos <= end && !stop.load(Ordering::Relaxed) && !m.prefetch.retired.load(Ordering::Acquire) {
        let base = pos / PAGE * PAGE;
        if streaming_read {
            m.active_pos.store(base, Ordering::Relaxed);
            m.prefetch.streaming.store(true, Ordering::Relaxed);
        }
        let page = {
            let mut dropout_retries = 0u32;
            loop {
                match m.page(base) {
                    Ok(p) => break p,
                    Err(RANGE | CANCELLED)
                        if !stop.load(Ordering::Relaxed)
                            && !m.prefetch.retired.load(Ordering::Acquire)
                            && dropout_retries < 8 =>
                    {
                        dropout_retries += 1;
                        let delay = Duration::from_millis((250 * u64::from(dropout_retries)).min(2000));
                        thread::sleep(delay);
                    }
                    Err(e) => return Err(std::io::Error::other(e)),
                }
            }
        };
        let data = page.get().unwrap().as_ref().unwrap();
        let a = (pos - base) as usize;
        let b = ((end - base + 1) as usize).min(data.len());
        socket.write_all(&data[a..b])?;
        pos = base + b as u64;
        if pos > end || stop.load(Ordering::Relaxed) {
            break;
        }
        // The disk scheduler owns read-ahead when a lease is available.
        if generation.is_some() && !m.prefetch.promoted.load(Ordering::Acquire) { continue; }
        if m.disk.try_lock().is_some_and(|g| g.is_some()) {
            continue;
        }
        ahead = ahead.max(base + PAGE);
        let config = *m.config.lock();
        let pages = ram_budget(config).0 as u64;
        let depth = (pages * config.normalized().ram_forward_pct as u64 / 100)
            .clamp(1, if base == 0 { 1 } else { 3 });
        while ahead <= end
            && !m.near_skip.load(Ordering::Relaxed)
            && ahead <= base.saturating_add(depth * PAGE)
            && Arc::strong_count(m) < 8
        {
            let at = ahead;
            ahead += PAGE;
            if m.cache.lock().iter().any(|(b, _)| *b == at) {
                continue;
            }
            let media = m.clone();
            let epoch = media.epoch();
            scheduler::submit(move || {
                if !media.near_skip.load(Ordering::Relaxed) {
                    if let Ok(page) = media.fetch_page(at, Some(epoch)) {
                        media.remember(at, media.disk_focus(), page);
                    }
                }
            });
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip64_footer_accepts_only_bounded_zero_padding_after_comment() {
        let mut tail = vec![0; 20 + 22];
        tail[..4].copy_from_slice(b"PK\x06\x07");
        tail[20..24].copy_from_slice(b"PK\x05\x06");
        assert_eq!(directory_footer(&tail), Ok(20));
        tail.extend_from_slice(&[0; 15]);
        assert_eq!(directory_footer(&tail), Ok(20));
        tail[42] = 1;
        assert_eq!(directory_footer(&tail), Err(BAD));
        tail[40] = 16;
        assert_eq!(directory_footer(&tail), Err(BAD));
        tail[40] = 1;
        assert_eq!(directory_footer(&tail), Ok(20));
        tail.resize(43 + MAX_PADDING + 1, 0);
        assert_eq!(directory_footer(&tail), Err(BAD));
    }

    #[test]
    #[ignore = "requires a remote ZIP_TEST URL"]
    fn live_directory_and_local_headers() {
        let Source::List(list) = detect(std::env::var("ZIP_TEST").unwrap()).unwrap() else {
            panic!("expected a ZIP directory");
        };
        for entry in &list.entries {
            let archive = &list.archives[entry.part];
            let header = archive.fetch(entry.offset, 30).unwrap();
            assert_eq!(long(&header, 0), 0x04034b50);
            assert_eq!(word(&header, 8), entry.method);
        }
        println!("{} videos, {} seekable", list.entries.len(),
            list.entries.iter().filter(|e| e.supported).count());
    }

    #[test]
    fn pixeldrain_resolves_only_file_shares() {
        let direct = "https://pixeldrain.com/api/file/6EEZetek";
        for link in ["https://pixeldrain.com/u/6EEZetek",
                     "https://www.pixeldrain.com/u/6EEZetek/?download#file"] {
            assert_eq!(pixeldrain_file(link).as_deref(), Some(direct));
        }
        assert_eq!(pixeldrain_file("https://pixeldrain.dev/u/6EEZetek").as_deref(),
            Some("https://pixeldrain.dev/api/file/6EEZetek?download"));
        for link in [direct, "https://pixeldrain.com/l/abc", "https://pixeldrain.com/u/",
                     "https://pixeldrain.com/u/a/b", "https://pixeldrain.com.example/u/abc",
                     "https://user@pixeldrain.com/u/abc", "https://pixeldrain.com/u/a%2Fb"] {
            assert_eq!(pixeldrain_file(link), None);
        }
    }

    #[test]
    fn byte_page_merging_leaves_no_phantom_gaps() {
        let merged = merge_byte_pages(&[0, PAGE, 2 * PAGE, 5 * PAGE], PAGE, 10 * PAGE);
        assert_eq!(merged, vec![(0, 3 * PAGE), (5 * PAGE, 6 * PAGE)]);
    }

    #[test]
    fn remote_zip_reopen_serves_cached_page_from_disk_without_refetch() {
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = upstream.local_addr().unwrap();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits_srv = hits.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_srv = stop.clone();
        upstream.set_nonblocking(true).unwrap();
        let srv = thread::spawn(move || {
            while !stop_srv.load(Ordering::Relaxed) {
                let Ok((mut s, _)) = upstream.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                hits_srv.fetch_add(1, Ordering::Relaxed);
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                while r.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                    line.clear();
                }
                let body = vec![0x42u8; PAGE as usize];
                let _ = write!(
                    s,
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    PAGE - 1,
                    PAGE,
                    PAGE
                );
                let _ = s.write_all(&body);
            }
        });
        let archive = Arc::new(Archive {
            agent: origin::client().unwrap(),
            url: format!("http://{addr}/show.zip"),
            len: PAGE,
            tag: Some("\"zip-v1\"".into()),
            entries: vec![],
            starts: Default::default(),
        });
        let entry = Entry {
            part: 0,
            name: "ep1.mkv".into(),
            size: PAGE,
            offset: 0,
            packed: PAGE,
            method: 0,
            supported: true,
        };
        let cfg = NetworkCache {
            disk_enabled: true,
            retention_minutes: 5,
            ..Default::default()
        };
        let id = Media::disk_identity(&archive, &entry);
        let first_disk = crate::disk_cache::PageCache::open(&id, entry.size, "\"zip-v1\"", PAGE, cfg).unwrap();
        let first = Media {
            prefetch: Default::default(),
            config: Default::default(),
            near_skip: AtomicBool::new(false),
            cache: Default::default(),
            disk: parking_lot::Mutex::new(Some(first_disk)),
            meter: Default::default(),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive: archive.clone(),
            start: 0,
            e: entry.clone(),
        };
        let page = first.page(0).unwrap();
        assert_eq!(page.get().unwrap().as_ref().unwrap().len(), PAGE as usize);
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        assert_eq!(first.meter.stats().bytes, PAGE);
        drop(first);

        let second_disk = crate::disk_cache::PageCache::open(&id, entry.size, "\"zip-v1\"", PAGE, cfg).unwrap();
        let second = Media {
            prefetch: Default::default(),
            config: Default::default(),
            near_skip: AtomicBool::new(false),
            cache: Default::default(),
            disk: parking_lot::Mutex::new(Some(second_disk)),
            meter: Default::default(),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive,
            start: 0,
            e: entry,
        };
        let page2 = second.page(0).unwrap();
        assert_eq!(page2.get().unwrap().as_ref().unwrap()[0], 0x42);
        assert_eq!(hits.load(Ordering::Relaxed), 1, "reopened ZIP page should come from disk");
        assert_eq!(second.meter.stats().bytes, 0);
        second.update_cache(NetworkCache { disk_enabled: false, ..cfg });
        assert!(second.disk.lock().is_none());
        second.update_cache(cfg);
        second.cache.lock().clear();
        second.page(0).unwrap();
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        second.disk.lock().as_mut().unwrap().discard_on_drop();
        drop(second);
        stop.store(true, Ordering::Relaxed);
        let _ = srv.join();
    }

    #[test]
    fn prepared_zip_outro_reuses_decoder_without_origin() {
        prepared_zip_transition(true, false);
    }

    #[test]
    fn prepared_zip_eof_reuses_decoder_without_origin() {
        prepared_zip_transition(false, false);
    }

    #[test]
    fn cancelled_zip_preparation_falls_back_to_normal_open() {
        prepared_zip_transition(true, true);
    }

    fn prepared_zip_transition(outro: bool, cancel: bool) {
        use crate::{PlaybackState, PlayerCommand, PlayerService};
        // Four seconds at 20 fps with two-second GOPs. 1.25s needs preroll.
        let fixture = include_bytes!("remote_zip/opening.mkv");
        let size = fixture.len() as u64;
        let (media, seen, stop, server) =
            fixture_media(2 * (size + 30), Duration::ZERO, fixture.to_vec(), false);
        let entries = [0, size + 30].map(|offset| Entry {
            offset,
            size,
            packed: size,
            ..media.e.clone()
        });
        let collection = Collection {
            archives: vec![media.archive.clone()],
            entries: entries.into(),
        };
        let config = NetworkCache {
            disk_enabled: true,
            disk_mb: 64,
            retention_minutes: 0,
            ..Default::default()
        };
        let Source::Play(stream) = collection.select_with_cache(0, config).unwrap() else {
            panic!()
        };
        let player = PlayerService::spawn(None);
        player.set_network_cache(config);
        player
            .send(PlayerCommand::Open {
                paths: stream.urls.iter().map(Into::into).collect(),
                start_index: 0,
                start_position_secs: 0.,
                origin: crate::OpenOrigin {
                    collection_id: None,
                },
                server_started: false,
            })
            .unwrap();
        let plan = Opening {
            duration: 4.,
            skips: vec![(0., 1.25)],
            pending: false,
        };
        let start = std::time::Instant::now();
        let (decoder, token) = loop {
            player.pump();
            let snapshot = player.snapshot().read().clone();
            assert!(
                start.elapsed() < Duration::from_secs(6) && snapshot.queue_index == 0,
                "preparation missed transition {:?} {} {} {:?}",
                snapshot.state,
                snapshot.position_secs,
                snapshot.duration_secs,
                seen.lock()
            );
            stream.update_playback(
                &stream.url,
                &snapshot,
                outro.then_some(1.),
                true,
                outro,
                &plan,
            );
            player.prepare_zip_next(&stream, &stream.url, snapshot.token);
            if let Some(id) = player.prepared_decoder() {
                assert_eq!(snapshot.state, PlaybackState::Playing);
                assert_ne!(player.active_decoder(), id);
                assert!(stream.url.ends_with(&stream.playlist.current.lock().0));
                break (id, snapshot.token);
            }
            thread::sleep(Duration::from_millis(10));
        };
        let before = seen.lock().len();
        assert_eq!(before, 4, "one ZIP header and one page per episode");
        let original = player.active_decoder();
        if cancel {
            stream.stop_prefetch();
        }
        if outro {
            player.send(PlayerCommand::Next { token }).unwrap();
        }
        loop {
            player.pump();
            let snapshot = player.snapshot().read().clone();
            assert!(start.elapsed() < Duration::from_secs(8));
            if snapshot.queue_index == 1 {
                if cancel {
                    assert_eq!(player.active_decoder(), original);
                    if snapshot.state == PlaybackState::Playing && snapshot.position_secs > 0.1 {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }
                assert_eq!(player.active_decoder(), decoder);
                assert_eq!(snapshot.state, PlaybackState::Playing);
                assert!(snapshot.position_secs >= 1.2);
                if snapshot.position_secs > 1.45 {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        if !cancel {
            assert_eq!(seen.lock().len(), before);
        }
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    type TestMedia = (
        Arc<Media>, Arc<parking_lot::Mutex<Vec<u64>>>, Arc<AtomicBool>, thread::JoinHandle<()>,
    );

    fn test_media(total: u64, delay: Duration) -> TestMedia {
        fixture_media(total, delay, vec![], false)
    }

    fn fixture_media(total: u64, delay: Duration, fixture: Vec<u8>, fail_first: bool) -> TestMedia {
        let fixture = Arc::new(fixture);
        let seen = Arc::new(parking_lot::Mutex::new(Vec::<u64>::new()));
        let seen_srv = seen.clone();
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = upstream.local_addr().unwrap();
        let srv_stop = Arc::new(AtomicBool::new(false));
        let stop_flag = srv_stop.clone();
        upstream.set_nonblocking(true).unwrap();
        let srv = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                let Ok((mut s, _)) = upstream.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                let seen_conn = seen_srv.clone();
                let fixture = fixture.clone();
                thread::spawn(move || {
                    let mut req = String::new();
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        req.push_str(&line);
                    }
                    let range = req
                        .lines()
                        .find_map(|l| l.strip_prefix("Range: bytes=").or_else(|| l.strip_prefix("range: bytes=")))
                        .unwrap();
                    let (a, b) = range.trim().split_once('-').unwrap();
                    let (a, b): (u64, u64) = (a.parse().unwrap(), b.parse().unwrap());
                    seen_conn.lock().push(a);
                    if fail_first && a == 0 {
                        let _ = write!(s, "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n");
                        return;
                    }
                    if a == 0 || delay < Duration::from_secs(1) {
                        thread::sleep(delay);
                    }
                    let len = b - a + 1;
                    let mut body = vec![0u8; len as usize];
                    if !fixture.is_empty() && len != 30 {
                        let pos = a as usize % (fixture.len()+30) - 30;
                        body.copy_from_slice(&fixture[pos..pos+len as usize]);
                    }
                    if len == 30 {
                        body[..4].copy_from_slice(&0x04034b50u32.to_le_bytes());
                    }
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = s.write_all(&body);
                });
            }
        });

        let archive = Arc::new(Archive {
            agent: origin::client().unwrap(),
            url: format!("http://{addr}/test.zip"),
            len: total,
            tag: None,
            entries: vec![],
            starts: Default::default(),
        });
        let entry = Entry {
            part: 0,
            name: "test.mkv".into(),
            size: total,
            offset: 0,
            packed: total,
            method: 0,
            supported: true,
        };
        let media = Arc::new(Media {
            prefetch: Default::default(),
            config: Default::default(),
            near_skip: AtomicBool::new(false),
            cache: Default::default(),
            disk: Default::default(),
            meter: Default::default(),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive,
            start: 0,
            e: entry,
        });
        (media, seen, srv_stop, srv)
    }

    fn enable_test_disk(media: &Media) {
        let config = NetworkCache {
            disk_enabled: true,
            disk_mb: 64,
            retention_minutes: 0,
            ..Default::default()
        };
        let id = Media::disk_identity(&media.archive, &media.e);
        *media.disk.lock() =
            crate::disk_cache::PageCache::open(&id, media.e.size, "test", PAGE, config);
    }

    #[test]
    fn seek_replaces_slow_work_and_aligns_new_window() {
        let (media, seen, stop, server) = test_media(32 * PAGE, Duration::from_millis(1500));
        enable_test_disk(&media);
        let tick = |focus| {
            *media.prefetch.window.lock() = Some(prefetch::Window {
                focus,
                rate: PAGE as f64,
                until_skip: None,
                updated: std::time::Instant::now(),
            });
            media.fill();
        };
        let started = std::time::Instant::now();
        tick(0);
        while seen.lock().is_empty() {
            assert!(started.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        let old = media.epoch();
        tick(12 * PAGE + 137);
        assert_ne!(media.epoch(), old);
        while !media.disk.lock().as_ref().unwrap().contains(12 * PAGE) {
            assert!(started.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(5));
        }
        let cancelled = std::time::Instant::now();
        while !media.prefetch.pending.lock().is_empty() || media.meter.active() > 0 {
            assert!(
                cancelled.elapsed() < Duration::from_secs(1),
                "old request should cancel immediately and release its permit"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(seen.lock().contains(&0));
        assert!(seen.lock().contains(&(12 * PAGE)));
        assert!(!media.disk.lock().as_ref().unwrap().contains(0));
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn seek_cancels_stalled_origin_and_releases_permits() {
        let total = 32 * PAGE;
        let seen = Arc::new(parking_lot::Mutex::new(Vec::<u64>::new()));
        let seen_srv = seen.clone();
        let stalled_closed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let closed_srv = stalled_closed.clone();
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = upstream.local_addr().unwrap();
        let srv_stop = Arc::new(AtomicBool::new(false));
        let stop_flag = srv_stop.clone();
        upstream.set_nonblocking(true).unwrap();
        let srv = thread::spawn(move || {
            let mut handlers = vec![];
            while !stop_flag.load(Ordering::Relaxed) {
                let Ok((mut s, _)) = upstream.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
                let seen_conn = seen_srv.clone();
                let closed_conn = closed_srv.clone();
                let stop_conn = stop_flag.clone();
                handlers.push(thread::spawn(move || {
                    let mut req = String::new();
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        req.push_str(&line);
                    }
                    let range = req
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("Range: bytes=")
                                .or_else(|| l.strip_prefix("range: bytes="))
                        })
                        .unwrap();
                    let (a, b) = range.trim().split_once('-').unwrap();
                    let (a, b): (u64, u64) = (a.parse().unwrap(), b.parse().unwrap());
                    seen_conn.lock().push(a);
                    if a == 0 {
                        // Never send headers: simulate a stalled origin until the client closes.
                        let mut buf = [0u8; 1];
                        while !stop_conn.load(Ordering::Relaxed) {
                            match s.read(&mut buf) {
                                Ok(0) => {
                                    closed_conn.fetch_add(1, Ordering::Relaxed);
                                    break;
                                }
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) =>
                                {
                                    continue;
                                }
                                _ => {
                                    closed_conn.fetch_add(1, Ordering::Relaxed);
                                    break;
                                }
                            }
                        }
                        return;
                    }
                    let len = b - a + 1;
                    let body = vec![0u8; len as usize];
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = s.write_all(&body);
                }));
            }
            for h in handlers {
                let _ = h.join();
            }
        });

        let archive = Arc::new(Archive {
            agent: origin::client().unwrap(),
            url: format!("http://{addr}/test.zip"),
            len: total,
            tag: None,
            entries: vec![],
            starts: Default::default(),
        });
        let entry = Entry {
            part: 0,
            name: "test.mkv".into(),
            size: total,
            offset: 0,
            packed: total,
            method: 0,
            supported: true,
        };
        let media = Arc::new(Media {
            prefetch: Default::default(),
            config: Default::default(),
            near_skip: AtomicBool::new(false),
            cache: Default::default(),
            disk: Default::default(),
            meter: Default::default(),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive,
            start: 0,
            e: entry,
        });
        enable_test_disk(&media);
        let tick = |focus| {
            *media.prefetch.window.lock() = Some(prefetch::Window {
                focus,
                rate: PAGE as f64,
                until_skip: None,
                updated: std::time::Instant::now(),
            });
            media.fill();
        };

        let started = std::time::Instant::now();
        tick(0);
        while seen.lock().is_empty() || media.meter.active() == 0 {
            assert!(started.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        let seek_at = std::time::Instant::now();
        tick(12 * PAGE + 137);
        while !media.disk.lock().as_ref().unwrap().contains(12 * PAGE)
            || !media.prefetch.pending.lock().is_empty()
            || media.meter.active() > 0
            || stalled_closed.load(Ordering::Relaxed) == 0
        {
            assert!(
                seek_at.elapsed() < Duration::from_secs(2),
                "stalled origin request must be cancelled immediately on seek without waiting for socket timeout"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!media.disk.lock().as_ref().unwrap().contains(0));
        srv_stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }

    #[test]
    fn promotion_cancels_stalled_old_and_obsolete_next_requests() {
        let total = 8 * PAGE;
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = upstream.local_addr().unwrap();
        let srv_stop = Arc::new(AtomicBool::new(false));
        let stop_flag = srv_stop.clone();
        upstream.set_nonblocking(true).unwrap();
        let srv = thread::spawn(move || {
            let mut handlers = vec![];
            while !stop_flag.load(Ordering::Relaxed) {
                let Ok((mut s, _)) = upstream.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
                let stop_conn = stop_flag.clone();
                handlers.push(thread::spawn(move || {
                    let mut req = String::new();
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    loop {
                        let mut line = String::new();
                        if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        req.push_str(&line);
                    }
                    let range = req
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("Range: bytes=")
                                .or_else(|| l.strip_prefix("range: bytes="))
                        })
                        .unwrap();
                    let (a, b) = range.trim().split_once('-').unwrap();
                    let (a, b): (u64, u64) = (a.parse().unwrap(), b.parse().unwrap());
                    let len = b - a + 1;
                    // Local ZIP header for ep3 responds immediately; page reads stall forever.
                    if len == 30 {
                        let mut body = vec![0u8; 30];
                        body[..4].copy_from_slice(&0x04034b50u32.to_le_bytes());
                        let _ = write!(
                            s,
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nContent-Length: 30\r\nConnection: close\r\n\r\n"
                        );
                        let _ = s.write_all(&body);
                        return;
                    }
                    let mut buf = [0u8; 1];
                    while !stop_conn.load(Ordering::Relaxed) {
                        match s.read(&mut buf) {
                            Ok(0) => break,
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                                ) =>
                            {
                                continue;
                            }
                            _ => break,
                        }
                    }
                }));
            }
            for h in handlers {
                let _ = h.join();
            }
        });

        let archive = Arc::new(Archive {
            agent: origin::client().unwrap(),
            url: format!("http://{addr}/test.zip"),
            len: total,
            tag: None,
            entries: vec![],
            starts: Default::default(),
        });
        let make_entry = |name: &str, offset: u64| Entry {
            part: 0,
            name: name.into(),
            size: total - offset - 30,
            offset,
            packed: total - offset - 30,
            method: 0,
            supported: true,
        };
        let make_media = |e: Entry| {
            Arc::new(Media {
                prefetch: Default::default(),
                config: Default::default(),
                near_skip: AtomicBool::new(false),
                cache: Default::default(),
                disk: Default::default(),
                meter: Default::default(),
                active_pos: std::sync::atomic::AtomicU64::new(0),
                archive: archive.clone(),
                start: 0,
                e,
            })
        };
        let ep1 = make_media(make_entry("ep1.mkv", 0));
        let ep2 = make_media(make_entry("ep2.mkv", 0));
        let ep3_entry = make_entry("ep3.mkv", 0);
        *ep1.prefetch.next.lock() = Some(prefetch::Next {
            route: "/ep2".into(),
            media: Some(ep2.clone()),
            ..Default::default()
        });
        let mut routes = std::collections::HashMap::new();
        routes.insert("/ep1".into(), (archive.clone(), ep1.e.clone()));
        routes.insert("/ep2".into(), (archive.clone(), ep2.e.clone()));
        routes.insert("/ep3".into(), (archive.clone(), ep3_entry));
        let playlist = Playlist {
            cache_changed: AtomicBool::new(false),
            routes,
            current: parking_lot::Mutex::new(("/ep1".into(), ep1.clone())),
            cache: parking_lot::Mutex::new(NetworkCache::default()),
        };

        let ep1_demand = ep1.clone();
        let t_demand = thread::spawn(move || ep1_demand.fetch_page(0, None));
        let ep1_spec = ep1.clone();
        let ep1_epoch = ep1.epoch();
        let t_spec = thread::spawn(move || ep1_spec.fetch_page(PAGE, Some(ep1_epoch)));
        let ep2_spec = ep2.clone();
        let ep2_epoch = ep2.epoch();
        let t_next = thread::spawn(move || ep2_spec.fetch_page(0, Some(ep2_epoch)));

        let started = std::time::Instant::now();
        while ep1.meter.active() < 2 || ep2.meter.active() < 1 {
            assert!(started.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }

        let promote_at = std::time::Instant::now();
        playlist.resolve("/ep3", None, true).unwrap();
        assert!(t_demand.join().unwrap().is_err());
        assert!(t_spec.join().unwrap().is_err());
        assert!(t_next.join().unwrap().is_err());
        assert!(
            promote_at.elapsed() < Duration::from_secs(2),
            "episode promotion must cancel stalled old and next requests immediately"
        );
        assert_eq!(ep1.meter.active(), 0);
        assert_eq!(ep2.meter.active(), 0);
        assert!(ep1.prefetch.pending.lock().is_empty());
        assert!(ep2.prefetch.pending.lock().is_empty());
        srv_stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }

    #[test]
    fn failed_page_does_not_pause_other_downloads() {
        let (media, seen, stop, server) = fixture_media(8 * PAGE, Duration::ZERO, vec![], true);
        enable_test_disk(&media);
        let started = std::time::Instant::now();
        loop {
            *media.prefetch.window.lock() = Some(prefetch::Window {
                focus: 0,
                rate: PAGE as f64,
                until_skip: None,
                updated: std::time::Instant::now(),
            });
            media.fill();
            if media.disk.lock().as_ref().unwrap().contains(2 * PAGE) {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(seen.lock().iter().filter(|&&p| p == 0).count(), 1);
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }
    #[test]
    fn low_bitrate_zip_scales_past_one_connection_in_a_short_window() {
        let (media, seen, stop, srv) = test_media(80 * PAGE, Duration::from_millis(120));
        let config = NetworkCache { disk_mb: 64, disk_forward_pct: 50, ..Default::default() };
        let id = Media::disk_identity(&media.archive, &media.e);
        *media.disk.lock() = crate::disk_cache::PageCache::open(&id, media.e.size, "test", PAGE, config);
        let start = std::time::Instant::now();
        let mut peak = 0;
        loop {
            *media.prefetch.window.lock() = Some(prefetch::Window {
                focus: 0, rate: 250_000., until_skip: None, updated: std::time::Instant::now(),
            });
            media.fill();
            peak = peak.max(media.meter.active());
            if media.disk.lock().as_ref().unwrap().offsets().len() == 60 { break; }
            assert!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(10));
        }
        eprintln!("30 MiB filled in {:?}, peak {peak} requests", start.elapsed());
        assert!((2..=16).contains(&peak));
        assert_eq!(seen.lock().len(), 60);
        media.disk.lock().as_mut().unwrap().discard_on_drop();
        stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }

    #[test]
    fn slow_zip_fills_two_minutes_ahead_without_decoder_reads_and_rolls_forward() {
        let (media, seen, stop, srv) = test_media(40 * PAGE, Duration::from_millis(600));
        let config = NetworkCache { disk_mb: 64, disk_forward_pct: 10, ..Default::default() };
        *media.config.lock() = config;
        let id = Media::disk_identity(&media.archive, &media.e);
        *media.disk.lock() = crate::disk_cache::PageCache::open(&id, media.e.size, "test", PAGE, config);
        let bytes = media.disk.lock().as_ref().unwrap().forward_bytes();
        assert_eq!(bytes, 12 * PAGE);
        let fill = |focus: u64, until_skip, expected: usize| {
            let start = std::time::Instant::now();
            loop {
                *media.prefetch.window.lock() = Some(prefetch::Window {
                    focus, rate: PAGE as f64 / 30., until_skip, updated: std::time::Instant::now(),
                });
                media.fill();
                let offsets = media.disk.lock().as_ref().unwrap().offsets();
                // Increasing the forward budget evicts pages behind the playhead.
                // Check the requested window independently of retained history.
                if (focus / PAGE..expected as u64).all(|i| offsets.contains(&(i * PAGE))) { break; }
                assert!(start.elapsed() < Duration::from_secs(6), "{offsets:?}");
                thread::sleep(Duration::from_millis(10));
            }
        };
        fill(0, None, 12);
        // The first two connections prioritize the earliest missing pages.
        assert_eq!(&seen.lock()[..2], &[0, PAGE]);
        // Prefetch can retain hot pages in RAM. Drop those to exercise disk reuse.
        {
            let mut hot = media.cache.lock();
            assert!(hot.iter().all(|(offset, _)| *offset < 12 * PAGE));
            hot.clear();
        }
        assert_eq!(seen.lock().len(), 12);
        media.page(4 * PAGE).unwrap();
        assert_eq!(seen.lock().len(), 12, "prefetch must satisfy playback");
        fill(2 * PAGE, None, 14);
        fill(14 * PAGE, Some(80.), 16);
        assert!(seen.lock().iter().all(|&p| p < 16 * PAGE));
        assert_eq!(seen.lock().len(), 16);
        media.update_cache(NetworkCache { disk_forward_pct: 80, ..config });
        assert_eq!(media.disk.lock().as_ref().unwrap().forward_bytes(), 96 * PAGE);
        fill(14 * PAGE, Some(140.), 18);
        assert_eq!(seen.lock().len(), 18, "only read up to the skip margin");
        media.disk.lock().as_mut().unwrap().discard_on_drop();
        stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }

    #[test]
    fn serve_fetches_active_page_before_prefetch_and_skips_ahead_for_short_range() {
        let (media, seen, srv_stop, srv) = test_media(3 * PAGE, Duration::ZERO);
        let (archive, entry) = (media.archive.clone(), media.e.clone());
        let mut routes = std::collections::HashMap::new();
        routes.insert("/ep".to_owned(), (archive, entry));
        let playlist = Playlist {
            cache_changed: AtomicBool::new(false),
            routes,
            current: parking_lot::Mutex::new(("/ep".to_owned(), media)),
            cache: parking_lot::Mutex::new(NetworkCache::default()),
        };
        let stop = AtomicBool::new(false);

        // 1) Short single-page range must NOT spawn any ahead prefetch.
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        let paddr = proxy.local_addr().unwrap();
        let client = TcpStream::connect(paddr).unwrap();
        let (server_sock, _) = proxy.accept().unwrap();
        let mut c = client;
        write!(c, "GET /ep HTTP/1.1\r\nRange: bytes=0-63\r\n\r\n").unwrap();
        serve(server_sock, &playlist, &stop).unwrap();
        let mut sink = Vec::new();
        c.read_to_end(&mut sink).unwrap();
        thread::sleep(Duration::from_millis(50));
        assert_eq!(*seen.lock(), vec![0]);

        // 2) Full multi-page range starting at PAGE must fetch PAGE before 2*PAGE.
        seen.lock().clear();
        let client = TcpStream::connect(paddr).unwrap();
        let (server_sock, _) = proxy.accept().unwrap();
        let mut c = client;
        write!(c, "GET /ep HTTP/1.1\r\nRange: bytes={PAGE}-\r\n\r\n").unwrap();
        let handle = thread::spawn(move || serve(server_sock, &playlist, &stop));
        let mut sink = Vec::new();
        c.read_to_end(&mut sink).unwrap();
        handle.join().unwrap().unwrap();
        let order = seen.lock().clone();
        assert_eq!(order.first().copied(), Some(PAGE));
        assert!(order.contains(&(2 * PAGE)));

        srv_stop.store(true, Ordering::Relaxed);
        let _ = srv.join();
    }

    #[test]
    fn zip_skip_landing_is_cached_before_decoder_seek() {
        let (media, seen, stop, server) = test_media(8 * PAGE, Duration::ZERO);
        let config = NetworkCache { disk_enabled: false, ram_mib: 16, ..Default::default() };
        media.update_cache(config);
        let url = "http://127.0.0.1:1234/now";
        let stream = Stream {
            playlist: Arc::new(Playlist {
                cache_changed: AtomicBool::new(false),
                routes: Default::default(),
                current: parking_lot::Mutex::new(("/now".into(), media.clone())),
                cache: parking_lot::Mutex::new(config),
            }),
            urls: vec![], index: 0, url: url.into(), stop: stop.clone(),
        };
        let start = std::time::Instant::now();
        while !media.cache.lock().iter().any(|(p, _)| *p == 4 * PAGE) {
            stream.warm_skip(url, 90., 180.);
            assert!(start.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(10));
        }
        media.page(4 * PAGE).unwrap();
        assert_eq!(seen.lock().iter().filter(|&&p| p == 4 * PAGE).count(), 1);
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn zip_warms_only_terminal_neighbor_and_reuses_page_on_switch() {
        let (media, seen, stop, server) = test_media(4 * PAGE, Duration::ZERO);
        let config = NetworkCache { disk_enabled: false, ram_mib: 16, ..Default::default() };
        media.update_cache(config);
        let mut entry = media.e.clone();
        entry.size = PAGE;
        entry.packed = PAGE;
        entry.offset = 2 * PAGE;
        let playlist = Arc::new(Playlist {
            cache_changed: AtomicBool::new(false),
            routes: [("/next".into(), (media.archive.clone(), entry))].into(),
            current: parking_lot::Mutex::new(("/now".into(), media.clone())),
            cache: parking_lot::Mutex::new(config),
        });
        let url = "http://127.0.0.1:1234/now";
        let stream = Stream {
            playlist: playlist.clone(), urls: vec![], index: 0, url: url.into(), stop: stop.clone(),
        };
        let mut snap = crate::PlayerSnapshot {
            state: crate::PlaybackState::Playing, duration_secs: 1000., position_secs: 800.,
            ram_ranges: vec![(790., 820.)],
            queue: [url, "http://127.0.0.1:1234/next"].map(|path| crate::PlayerQueueEntry {
                path: path.into(), title: String::new(), duration_secs: None,
            }).into(),
            ..Default::default()
        };
        for (skip, auto, terminal) in [(None, true, false), (Some(18.), true, false), (Some(18.), false, true)] {
            stream.update_playback(url, &snap, skip, auto, terminal, &Opening::default());
            assert!(media.prefetch.next.lock().is_none());
        }
        snap.shuffle = true;
        stream.update_playback(url, &snap, Some(18.), true, true, &Opening::default());
        assert!(media.prefetch.next.lock().is_none());
        snap.shuffle = false;
        media.page(0).unwrap();
        media.page(PAGE).unwrap();
        seen.lock().clear();
        stream.update_playback(url, &snap, Some(18.), true, true, &Opening::default());
        assert!(media.fill());
        playlist.warm_next(&media);
        let start = std::time::Instant::now();
        loop {
            if media.prefetch.next.lock().as_ref().and_then(|n| n.media.as_ref())
                .is_some_and(|m| !m.cache.lock().is_empty()) { break; }
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(media.cache.lock().len(), 2);
        stream.update_playback(url, &snap, Some(0.), true, true, &Opening::default());
        stream.update_playback(url, &snap, None, true, false, &Opening::default());
        assert!(media.prefetch.next.lock().as_ref().unwrap().media.is_some());
        assert_eq!(playlist.current.lock().0, "/now");
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(proxy.local_addr().unwrap()).unwrap();
        write!(client, "GET /next HTTP/1.1\r\nRange: bytes=0-63\r\n\r\n").unwrap();
        serve(proxy.accept().unwrap().0, &playlist, &stop).unwrap();
        assert_eq!(playlist.current.lock().0, "/next");
        assert_eq!(*seen.lock(), vec![2 * PAGE, 2 * PAGE + 30]);
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn zip_minute_omits_intro_and_promotes_disk_pages_even_without_retention() {
        check_warmed_minute(true);
    }

    #[test]
    fn zip_minute_stops_at_ram_forward_budget_without_disk() {
        check_warmed_minute(false);
    }

    fn check_warmed_minute(disk_enabled: bool) {
        let (media, seen, stop, server) = test_media(64 * PAGE, Duration::ZERO);
        let config = NetworkCache {
            disk_enabled,
            disk_mb: 64,
            retention_minutes: 0,
            ram_mib: if disk_enabled { 40 } else { 16 },
            ram_forward_pct: if disk_enabled { 80 } else { 50 },
            ..Default::default()
        };
        media.update_cache(NetworkCache {
            disk_enabled: false,
            ..config
        });
        media.update_cache(config);
        let mut entry = media.e.clone();
        entry.size = 60 * PAGE;
        entry.packed = entry.size;
        entry.offset = 2 * PAGE;
        let playlist = Arc::new(Playlist {
            cache_changed: AtomicBool::new(false),
            routes: [("/next".into(), (media.archive.clone(), entry))].into(),
            current: parking_lot::Mutex::new(("/now".into(), media.clone())),
            cache: parking_lot::Mutex::new(config),
        });
        let url = "http://127.0.0.1:1234/now";
        let stream = Stream {
            playlist: playlist.clone(),
            urls: vec![],
            index: 0,
            url: url.into(),
            stop: stop.clone(),
        };
        let snap = crate::PlayerSnapshot {
            state: crate::PlaybackState::Playing,
            duration_secs: 4000.,
            position_secs: 3800.,
            ram_ranges: vec![(3790., 3820.)],
            queue: [url, "http://127.0.0.1:1234/next"]
                .map(|path| crate::PlayerQueueEntry {
                    path: path.into(),
                    title: String::new(),
                    duration_secs: None,
                })
                .into(),
            ..Default::default()
        };
        let mut opening = Opening {
            duration: 600.,
            skips: vec![(20., 80.)],
            pending: true,
        };
        let tick = |plan: &Opening| {
            stream.update_playback(
                url,
                &snap,
                Some(if disk_enabled { 45. } else { 1. }),
                true,
                true,
                plan,
            );
            if media.fill() {
                playlist.warm_next(&media);
            }
            thread::sleep(Duration::from_millis(5));
        };
        let start = std::time::Instant::now();
        while media
            .prefetch
            .next
            .lock()
            .as_ref()
            .is_none_or(|n| n.header.is_none())
        {
            tick(&opening);
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        tick(&opening);
        assert_eq!(seen.lock().len(), 2, "header only until markers arrive");
        opening.pending = false;
        let expected = if disk_enabled {
            vec![0, 1, 8, 9, 10, 11]
        } else {
            vec![0, 1, 8, 9]
        };
        while seen.lock().len() < expected.len() + 1
            || !media
                .prefetch
                .next
                .lock()
                .as_ref()
                .unwrap()
                .running
                .is_empty()
        {
            tick(&opening);
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                seen.lock()
            );
        }
        for _ in 0..5 {
            tick(&opening);
        }
        let mut offsets: Vec<_> = seen
            .lock()
            .iter()
            .skip(1)
            .map(|a| (a - 2 * PAGE - 30) / PAGE)
            .collect();
        offsets.sort_unstable();
        assert_eq!(offsets, expected);
        if disk_enabled {
            let next = media
                .prefetch
                .next
                .lock()
                .as_ref()
                .unwrap()
                .media
                .clone()
                .unwrap();
            assert_eq!(next.cache.lock().len(), 1);
            assert!(media
                .disk
                .lock()
                .as_ref()
                .unwrap()
                .staged()
                .unwrap()
                .contains(8 * PAGE));
            stream.update_playback(url, &snap, Some(5.), true, true, &opening);
            while !next.cache.lock().iter().any(|(base, _)| *base == 8 * PAGE) {
                playlist.warm_next(&media);
                thread::sleep(Duration::from_millis(5));
                assert!(start.elapsed() < Duration::from_secs(5));
            }
            assert!(media.cache.lock().len() + next.cache.lock().len() <= ram_budget(config).0);
            let id = next.prefetch.generation.load(Ordering::Relaxed);
            assert!(playlist.resolve("/next", Some(id + 1), true).is_err());
            assert_eq!(playlist.current.lock().0, "/now");
        }
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(proxy.local_addr().unwrap()).unwrap();
        let pos = 8 * PAGE;
        write!(
            client,
            "GET /next HTTP/1.1\r\nRange: bytes={pos}-{}\r\n\r\n",
            pos + 31
        )
        .unwrap();
        serve(proxy.accept().unwrap().0, &playlist, &stop).unwrap();
        assert_eq!(
            seen.lock().len(),
            expected.len() + 1,
            "reuse warm landing page"
        );
        assert_eq!(
            playlist.current.lock().1.disk.lock().is_some(),
            disk_enabled
        );
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[test]
    fn zip_pages_and_packets_share_the_configured_ram() {
        for ram_mib in 16..=1024 {
            for ram_forward_pct in [10, 25, 50, 80, 90] {
                let cfg = NetworkCache { ram_mib, ram_forward_pct, ..Default::default() };
                let (pages, forward, back) = ram_budget(cfg);
                assert!(pages >= 2 && forward > 0 && back > 0);
                assert_eq!(pages as u64 * PAGE + (((forward + back) as u64) << 20), (ram_mib as u64) << 20);
            }
        }
    }

    #[test]
    fn episode_numbers() {
        assert_eq!(episode("Series.S01E11.2160p.mkv"), Some((1, 11)));
        assert_eq!(episode("Show.s2e3.mp4"), Some((2, 3)));
        assert_eq!(episode("Film.mkv"), None);
        assert_eq!(episode("S2E.mkv"), None);
        assert_eq!(episode("春.S2E.S12e137.mkv"), Some((12, 137)));
    }
    #[test]
    fn split_links_preserves_quotes_and_signed_queries() {
        assert!(split_links("  \r\n\t\n").is_empty());
        let signed = "https://a/part.zip?name=two words&signature=A%2BB";
        let quoted = r#""https://b/two.zip""#;
        assert_eq!(
            split_links(&format!(" {signed}\r\n\r\n {quoted} ")),
            ["https://a/part.zip?name=two%20words&signature=A%2BB", quoted]
        );
        assert_eq!(
            split_links("http://a/1.zip?a=b https://b/2.zip"),
            ["http://a/1.zip?a=b", "https://b/2.zip"]
        );
    }

    #[test]
    fn ranges() {
        assert_eq!(bounds("bytes=-3", 10), Some((7, 9)));
        assert_eq!(bounds("bytes=4-", 10), Some((4, 9)));
        assert_eq!(bounds("bytes=10-", 10), None);
    }
    #[test]
    #[ignore = "requires ZIP_TEST and ffmpeg"]
    fn live_pair() {
        let input = format!(
            "{}\n{}",
            std::env::var("ZIP_TEST").unwrap(),
            std::env::var("SECOND").unwrap()
        );
        let Source::List(a) = detect(input).unwrap() else {
            panic!()
        };
        assert_eq!(a.entries.len(), 12);
        for (i, e) in a.entries.iter().enumerate() {
            assert_eq!(episode(&e.name), Some((1, i as u32 + 1)));
            assert!(e.supported);
            println!("episode {} archive {}", i + 1, e.part + 1);
        }
        let Source::Play(s) = a.select(4).unwrap() else {
            panic!()
        };
        assert_eq!(s.index, 4);
        assert_eq!(s.urls.len(), 12);
        for i in [4, 5, 10] {
            let output = std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-ss",
                    "15",
                    "-i",
                    &s.urls[i],
                    "-map",
                    "0:v:0",
                    "-frames:v",
                    "1",
                    "-f",
                    "framehash",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .any(|l| l.starts_with("0,")),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            println!("decoded episode {}", i + 1);
        }
    }
    #[test]
    #[ignore = "requires ZIP_TEST and ffmpeg"]
    fn live_seek() {
        let mut wrapper =
            url::Url::parse("https://onlinezipviewer.com/?utm_source=chatgpt.com").unwrap();
        wrapper
            .query_pairs_mut()
            .append_pair("url", &std::env::var("ZIP_TEST").unwrap());
        let Source::List(a) = detect(wrapper.into()).unwrap() else {
            panic!()
        };
        assert_eq!(a.entries.len(), 6);
        let index = a
            .entries
            .iter()
            .position(|e| e.name.contains("S01E09"))
            .unwrap();
        let Source::Play(s) = a.select(index).unwrap() else {
            panic!()
        };
        for time in ["0", "1200", "120"] {
            let out = std::process::Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-ss",
                    time,
                    "-i",
                    &s.url,
                    "-map",
                    "0:v:0",
                    "-frames:v",
                    "1",
                    "-f",
                    "framehash",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(
                out.status.success()
                    && String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .any(|l| l.starts_with("0,")),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            println!("decoded at {time}");
        }
    }

    #[test]
    fn disk_focus_and_fill_stay_anchored_to_active_pos_when_focus_drifts_ahead() {
        let (media, _seen, stop, srv) = test_media(20 * PAGE, Duration::ZERO);
        let config = NetworkCache {
            disk_enabled: true,
            disk_mb: 64,
            disk_forward_pct: 80,
            retention_minutes: 0,
            ..Default::default()
        };
        *media.config.lock() = config;
        let id = Media::disk_identity(&media.archive, &media.e);
        *media.disk.lock() = crate::disk_cache::PageCache::open(&id, media.e.size, "test", PAGE, config);
        // Simulate active playback at 2 * PAGE while linear/drifted window.focus jumps ahead to 6 * PAGE.
        media.active_pos.store(2 * PAGE, Ordering::Relaxed);
        media.prefetch.streaming.store(true, Ordering::Relaxed);
        *media.prefetch.window.lock() = Some(prefetch::Window {
            focus: 6 * PAGE,
            rate: PAGE as f64 / 30.,
            until_skip: None,
            updated: std::time::Instant::now(),
        });
        assert_eq!(media.disk_focus(), 2 * PAGE);
        let started = std::time::Instant::now();
        loop {
            *media.prefetch.window.lock() = Some(prefetch::Window {
                focus: 6 * PAGE,
                rate: PAGE as f64 / 30.,
                until_skip: None,
                updated: std::time::Instant::now(),
            });
            media.fill();
            let disk = media.disk.lock();
            let offsets = disk.as_ref().unwrap().offsets();
            if (2..=6).all(|i| offsets.contains(&(i * PAGE))) {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(4), "missing pages near active_pos: {offsets:?}");
            drop(disk);
            thread::sleep(Duration::from_millis(10));
        }
        media.disk.lock().as_mut().unwrap().discard_on_drop();
        stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }

    #[test]
    fn fill_fetches_contiguously_without_60s_stripes() {
        let (media, seen, stop, srv) = test_media(32 * PAGE, Duration::from_millis(50));
        let config = NetworkCache {
            disk_enabled: true,
            disk_mb: 64,
            disk_forward_pct: 50,
            retention_minutes: 0,
            ..Default::default()
        };
        *media.config.lock() = config;
        let id = Media::disk_identity(&media.archive, &media.e);
        *media.disk.lock() = crate::disk_cache::PageCache::open(&id, media.e.size, "test", PAGE, config);
        let started = std::time::Instant::now();
        loop {
            *media.prefetch.window.lock() = Some(prefetch::Window {
                focus: 0,
                rate: PAGE as f64 / 15.,
                until_skip: None,
                updated: std::time::Instant::now(),
            });
            media.fill();
            if media.disk.lock().as_ref().unwrap().offsets().len() >= 12 {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        // Every requested offset must stay contiguous within the leading window, never scattered 60s ahead.
        let max_seen = seen.lock().iter().copied().max().unwrap_or(0);
        assert!(max_seen <= 15 * PAGE, "prefetch jumped ahead instead of filling contiguously: {:?}", seen.lock());
        media.disk.lock().as_mut().unwrap().discard_on_drop();
        stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }

    #[test]
    fn buffered_aligns_vbr_bytes_to_playhead_anchor() {
        let (media, _seen, stop, srv) = test_media(10 * PAGE, Duration::ZERO);
        let config = NetworkCache { disk_enabled: false, ..Default::default() };
        let url = "http://127.0.0.1:1234/now";
        let stream = Stream {
            playlist: Arc::new(Playlist {
                cache_changed: AtomicBool::new(false),
                routes: Default::default(),
                current: parking_lot::Mutex::new(("/now".into(), media.clone())),
                cache: parking_lot::Mutex::new(config),
            }),
            urls: vec![],
            index: 0,
            url: url.into(),
            stop: stop.clone(),
        };
        // Playhead is at 300s (30% of 1000s) while VBR byte position is at 5 * PAGE (50% of 10 * PAGE).
        let snap = crate::PlayerSnapshot {
            state: crate::PlaybackState::Playing,
            duration_secs: 1000.,
            position_secs: 300.,
            zip_byte_position: Some(5 * PAGE),
            ..Default::default()
        };
        stream.update_playback(url, &snap, None, false, false, &Opening::default());
        *media.prefetch.offsets.lock() = vec![5 * PAGE, 6 * PAGE];
        let ranges = stream.buffered(url, 1000.);
        assert_eq!(ranges.len(), 1);
        assert!((ranges[0].0 - 300.).abs() < 0.01, "expected playhead-aligned start ~300s, got {:?}", ranges);
        assert!((ranges[0].1 - 580.).abs() < 0.01, "expected piecewise-linear end ~580s, got {:?}", ranges);
        stop.store(true, Ordering::Relaxed);
        srv.join().unwrap();
    }
}

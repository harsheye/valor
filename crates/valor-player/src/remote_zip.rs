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
    agent: ureq::Agent,
    url: String,
    len: u64,
    tag: Option<String>,
    pub entries: Vec<Entry>,
}
#[derive(Clone)]
pub struct Entry {
    pub part: usize,
    pub name: String,
    pub size: u64,
    offset: u64,
    packed: u64,
    method: u16,
    pub supported: bool,
}
impl Archive {
    fn fetch(&self, start: u64, n: u64) -> Result<Vec<u8>> {
        let end = start
            .checked_add(n)
            .filter(|&x| x <= self.len && n > 0 && n <= 8388608)
            .ok_or(BAD)?
            - 1;
        let mut req = self
            .agent
            .get(&self.url)
            .header("Accept-Encoding", "identity")
            .header("Range", format!("bytes={start}-{end}"));
        if let Some(tag) = &self.tag {
            req = req.header("If-Match", tag);
        }
        let mut r = req.call().map_err(|_| RANGE)?;
        if r.status() != 206
            || r.headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                != Some(format!("bytes {start}-{end}/{}", self.len).as_str())
        {
            return Err(RANGE);
        }
        let mut data = vec![0; n as usize];
        r.body_mut()
            .as_reader()
            .read_exact(&mut data)
            .map_err(|_| RANGE)?;
        #[cfg(test)]
        eprintln!("received {n}");
        Ok(data)
    }
    fn list(&mut self) -> Result<()> {
        let n = self.len.min(65633);
        let tail = self.fetch(self.len - n, n)?;
        let i = tail
            .windows(22)
            .enumerate()
            .rev()
            .find(|(i, w)| long(w, 0) == 0x06054b50 && i + 22 + word(w, 20) as usize == tail.len())
            .ok_or(BAD)?
            .0;
        let e = &tail[i..];
        if long(e, 4) != 0 {
            return Err("Multi-disk archives are unsupported.");
        }
        let (mut count, mut bytes, mut pos) = (word(e, 10) as u64, long(e, 12), long(e, 16));
        if i >= 20 && long(&tail, i - 20) == 0x07064b50 {
            let z = self.fetch(wide(&tail, i - 12), 56)?;
            if long(&z, 0) != 0x06064b50 || wide(&z, 16) != 0 || long(&tail, i - 4) != 1 {
                return Err(BAD);
            }
            (count, bytes, pos) = (wide(&z, 32), wide(&z, 40), wide(&z, 48));
        }
        if count > 20000 {
            return Err(BAD);
        }
        let cd = self.fetch(pos, bytes)?;
        let mut s = cd.as_slice();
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
fn episode(name: &str) -> Option<(u32, u32)> {
    let b = name.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if !matches!(c, b's' | b'S') {
            continue;
        }
        let tail = &name[i + 1..];
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !matches!(tail.as_bytes().get(digits), Some(b'e' | b'E')) {
            continue;
        }
        let rest = &tail[digits + 1..];
        let end = rest.bytes().take_while(u8::is_ascii_digit).count();
        if let (Ok(s), Ok(e)) = (tail[..digits].parse(), rest[..end].parse()) {
            return Some((s, e));
        }
    }
    None
}
pub fn probe_speed(url: &str) -> Result<(u32, u32)> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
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

pub fn detect(input: String) -> Result<Source> {
    let links: Vec<_> = input.split_whitespace().collect();
    if links.len() <= 1 {
        return single(input);
    }
    if links.len() > 16 {
        return Err("Open up to 16 archives at a time.");
    }
    let mut combined = Collection {
        archives: vec![],
        entries: vec![],
    };
    for link in links {
        let Source::List(list) = single(link.to_owned())? else {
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
    let known = wrapper || path.ends_with(".zip");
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
                    rustls::crypto::ring::default_provider(),
                ))
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(25)))
        .build()
        .into();
    let mut r = match agent
        .get(u.as_str())
        .header("Range", "bytes=0-3")
        .header("Accept-Encoding", "identity")
        .call()
    {
        Ok(r) => r,
        Err(_) if !known => return Ok(Source::Direct(input)),
        Err(ureq::Error::StatusCode(401 | 403)) => {
            return Err("Access denied. Sign in or obtain a fresh ZIP link.")
        }
        Err(_) => return Err(RANGE),
    };
    if !known {
        let mut magic = [0; 4];
        if r.body_mut().as_reader().read_exact(&mut magic).is_err() || &magic != b"PK\x03\x04" {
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
    let mut archive = Archive {
        agent,
        url: u.into(),
        len,
        tag,
        entries: vec![],
    };
    archive.list()?;
    Ok(Source::List(Collection {
        entries: archive.entries.clone(),
        archives: vec![Arc::new(archive)],
    }))
}
const PAGE: u64 = 2 * 1024 * 1024;
const MAX_PAGES: usize = 96;
type Page = Arc<std::sync::OnceLock<Result<Vec<u8>>>>;
use valor_core::settings::NetworkCache;

struct Media {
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

    // Share in-flight reads across demuxer probes, seeks and playback.
    // Evict the page farthest from the active playhead instead of FIFO so
    // distant probes/prefetches never punch holes near the current position.
    fn page(&self, base: u64) -> Result<Page> {
        let focus = self.active_pos.load(Ordering::Relaxed);
        let page = {
            let mut cache = self.cache.lock();
            if let Some((_, p)) = cache.iter().find(|(b, _)| *b == base) {
                p.clone()
            } else {
                let p = Page::default();
                if cache.len() >= MAX_PAGES {
                    if let Some((drop_idx, _)) = cache
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, (b, _))| b.abs_diff(focus))
                    {
                        cache.remove(drop_idx);
                    }
                }
                cache.push_back((base, p.clone()));
                p
            }
        };
        let result = page.get_or_init(|| {
            if let Some(cached) = self.disk.lock().as_mut().and_then(|d| d.read(base)) {
                return Ok(cached);
            }
            let n = PAGE.min(self.e.size - base);
            let mut fetched = None;
            for backoff_ms in [250u64, 750, 1500, 2500] {
                match self.read(base, n) {
                    Err(RANGE) => thread::sleep(Duration::from_millis(backoff_ms)),
                    r => {
                        fetched = Some(r);
                        break;
                    }
                }
            }
            let fetched = fetched.unwrap_or_else(|| self.read(base, n));
            if let Ok(ref data) = fetched {
                if let Some(disk) = self.disk.lock().as_mut() {
                    disk.write(base, data);
                }
            }
            fetched
        });
        if let Err(e) = result {
            self.cache.lock().retain(|(_, p)| !Arc::ptr_eq(p, &page));
            return Err(*e);
        }
        Ok(page)
    }

    fn read(&self, pos: u64, n: u64) -> Result<Vec<u8>> {
        if self.e.method == 0 {
            return self.archive.fetch(self.start + pos, n);
        }
        // Only accept a regular sequence of byte-aligned stored DEFLATE blocks.
        let first = pos / BLOCK;
        let last = (pos + n - 1) / BLOCK;
        let from = first * (BLOCK + 5);
        let to = ((last + 1) * (BLOCK + 5)).min(self.e.packed);
        let buf = self.archive.fetch(self.start + from, to - from)?;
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
        let mut offsets: Vec<_> = media
            .cache
            .lock()
            .iter()
            .filter_map(|(base, p)| matches!(p.get(), Some(Ok(_))).then_some(*base))
            .collect();
        if let Some(disk) = media.disk.lock().as_ref() {
            offsets.extend(disk.offsets());
        }
        offsets.sort_unstable();
        offsets.dedup();
        let scale = duration / size as f64;
        merge_byte_pages(&offsets, PAGE, size)
            .into_iter()
            .map(|(a, b)| (a as f64 * scale, b as f64 * scale))
            .collect()
    }

    pub fn set_network_cache(&self, config: NetworkCache) {
        *self.playlist.cache.lock() = config;
        if let Some(current) = self.playlist.current.try_lock() {
            if let Some(disk) = current.1.disk.lock().as_mut() {
                disk.set_config(config);
            }
        }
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
    }
}
impl Archive {
    fn open_with_cache(self: Arc<Self>, e: Entry, config: NetworkCache) -> Result<Arc<Media>> {
        let h = self.fetch(e.offset, 30)?;
        if long(&h, 0) != 0x04034b50 || word(&h, 8) != e.method || word(&h, 6) & 1 != 0 {
            return Err(BAD);
        }
        let start = e.offset + 30 + word(&h, 26) as u64 + word(&h, 28) as u64;
        if start.checked_add(e.packed).is_none_or(|end| {
            end > self.len
                || self
                    .entries
                    .iter()
                    .any(|other| other.offset > e.offset && other.offset < end)
        }) {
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
        let media = Arc::new(Media {
            archive: self,
            cache: Default::default(),
            disk: parking_lot::Mutex::new(disk),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            start,
            e,
        });
        if media.e.method == 8 {
            for pos in [0, media.e.size / 2, media.e.size - 1] {
                media.read(pos, 1)?;
            }
        }
        Ok(media)
    }
}
struct Playlist {
    routes: std::collections::HashMap<String, (Arc<Archive>, Entry)>,
    current: parking_lot::Mutex<(String, Arc<Media>)>,
    cache: parking_lot::Mutex<NetworkCache>,
}
impl Collection {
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
fn serve(mut socket: TcpStream, playlist: &Playlist, stop: &AtomicBool) -> std::io::Result<()> {
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(4)))?;
    socket.set_write_timeout(Some(Duration::from_secs(60)))?;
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
    let Some((archive, entry)) = playlist.routes.get(route) else {
        return Ok(());
    };
    // Keep only the active episode's cache. Other entries cost no media requests.
    let media = {
        let mut current = playlist.current.lock();
        if current.0 != route {
            let cache_cfg = *playlist.cache.lock();
            // Release the previous episode's disk cache lease before opening the next one.
            current.1.disk.lock().take();
            let next = archive
                .clone()
                .open_with_cache(entry.clone(), cache_cfg)
                .map_err(std::io::Error::other)?;
            *current = (route.to_owned(), next);
        }
        current.1.clone()
    };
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
    let mut ahead = pos / PAGE * PAGE;
    while pos <= end && !stop.load(Ordering::Relaxed) {
        let base = pos / PAGE * PAGE;
        m.active_pos.store(base, Ordering::Relaxed);
        let page = m.page(base).map_err(std::io::Error::other)?;
        let data = page.get().unwrap().as_ref().unwrap();
        let a = (pos - base) as usize;
        let b = ((end - base + 1) as usize).min(data.len());
        socket.write_all(&data[a..b])?;
        pos = base + b as u64;
        if pos > end || stop.load(Ordering::Relaxed) {
            break;
        }
        // Only start read-ahead after the active page is served so speculative
        // requests never race ahead of or starve the playhead page.
        ahead = ahead.max(base + PAGE);
        let depth = if base == 0 { 1 } else { 3 };
        while ahead <= end
            && ahead <= base.saturating_add(depth * PAGE)
            && Arc::strong_count(m) < 8
        {
            let at = ahead;
            ahead += PAGE;
            if m.cache.lock().iter().any(|(b, _)| *b == at) {
                continue;
            }
            let media = m.clone();
            thread::spawn(move || {
                let _ = media.page(at);
            });
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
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
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        let archive = Arc::new(Archive {
            agent,
            url: format!("http://{addr}/show.zip"),
            len: PAGE,
            tag: Some("\"zip-v1\"".into()),
            entries: vec![],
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
            cache: Default::default(),
            disk: parking_lot::Mutex::new(Some(first_disk)),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive: archive.clone(),
            start: 0,
            e: entry.clone(),
        };
        let page = first.page(0).unwrap();
        assert_eq!(page.get().unwrap().as_ref().unwrap().len(), PAGE as usize);
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        drop(first);

        let second_disk = crate::disk_cache::PageCache::open(&id, entry.size, "\"zip-v1\"", PAGE, cfg).unwrap();
        let second = Media {
            cache: Default::default(),
            disk: parking_lot::Mutex::new(Some(second_disk)),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive,
            start: 0,
            e: entry,
        };
        let page2 = second.page(0).unwrap();
        assert_eq!(page2.get().unwrap().as_ref().unwrap()[0], 0x42);
        assert_eq!(hits.load(Ordering::Relaxed), 1, "reopened ZIP page should come from disk");
        second.disk.lock().as_mut().unwrap().discard_on_drop();
        drop(second);
        stop.store(true, Ordering::Relaxed);
        let _ = srv.join();
    }

    #[test]
    fn serve_fetches_active_page_before_prefetch_and_skips_ahead_for_short_range() {
        let total = 3 * PAGE;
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
                    let len = b - a + 1;
                    let body = vec![0u8; len as usize];
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{total}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = s.write_all(&body);
                });
            }
        });

        let archive = Arc::new(Archive {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(5)))
                .build()
                .into(),
            url: format!("http://{addr}/test.zip"),
            len: total,
            tag: None,
            entries: vec![],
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
            cache: Default::default(),
            disk: Default::default(),
            active_pos: std::sync::atomic::AtomicU64::new(0),
            archive: archive.clone(),
            start: 0,
            e: entry.clone(),
        });
        let mut routes = std::collections::HashMap::new();
        routes.insert("/ep".to_owned(), (archive, entry));
        let playlist = Playlist {
            routes,
            current: parking_lot::Mutex::new(("/ep".to_owned(), media.clone())),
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
    fn episode_numbers() {
        assert_eq!(episode("Series.S01E11.2160p.mkv"), Some((1, 11)));
        assert_eq!(episode("Show.s2e3.mp4"), Some((2, 3)));
        assert_eq!(episode("Film.mkv"), None);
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
}

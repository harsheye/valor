mod sequential;

use parking_lot::{Condvar, Mutex};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use valor_core::settings::{NetworkCache, Settings};

const BLOCK: u64 = 512 * 1024;
pub(crate) const STARTUP_BYTES: usize = 32 * 1024;
const SEGMENT: u64 = 8 * 1024 * 1024;
const MAX_POOL_CONNS: usize = crate::range_plan::MAX_WORKERS;
const STALL_TIMEOUT: Duration = Duration::from_secs(4);
const THROTTLE_RECOVERY: Duration = Duration::from_secs(30);
const FALLBACK_BITRATE_BPS: f64 = 2.0 * 1024.0 * 1024.0;
const REQUEST_HEADER_TTL: Duration = Duration::from_secs(3600);
const MAX_REQUEST_HEADER_ENTRIES: usize = 32;
const MAX_COOKIE_LEN: usize = 8192;
const MAX_HEADER_VALUE_LEN: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestHeaders {
    pub cookie: Option<String>,
    pub referer: Option<String>,
    pub origin: Option<String>,
    pub user_agent: Option<String>,
}

impl RequestHeaders {
    pub fn is_empty(&self) -> bool {
        self.cookie.is_none()
            && self.referer.is_none()
            && self.origin.is_none()
            && self.user_agent.is_none()
    }

    pub fn sanitized(self) -> Result<Self, &'static str> {
        Ok(Self {
            cookie: clean_header_value(self.cookie, MAX_COOKIE_LEN)?,
            referer: clean_header_value(self.referer, MAX_HEADER_VALUE_LEN)?,
            origin: clean_header_value(self.origin, MAX_HEADER_VALUE_LEN)?,
            user_agent: clean_header_value(self.user_agent, MAX_HEADER_VALUE_LEN)?,
        })
    }

    pub fn header_names(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.cookie.is_some() { names.push("cookie"); }
        if self.referer.is_some() { names.push("referer"); }
        if self.origin.is_some() { names.push("origin"); }
        if self.user_agent.is_some() { names.push("user-agent"); }
        names
    }
}

fn clean_header_value(value: Option<String>, max_len: usize) -> Result<Option<String>, &'static str> {
    let Some(raw) = value else { return Ok(None); };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() > max_len {
        return Err("header_too_large");
    }
    if trimmed.bytes().any(|b| matches!(b, b'\r' | b'\n' | 0)) {
        return Err("invalid_header_value");
    }
    Ok(Some(trimmed.to_owned()))
}

pub fn validate_handoff_url(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 8192 {
        return Err("invalid_url");
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("invalid_url");
    }
    let uri = trimmed.parse::<ureq::http::Uri>().map_err(|_| "invalid_url")?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) {
        return Err("unsupported_scheme");
    }
    let authority = uri.authority().ok_or("invalid_url")?;
    if authority.as_str().contains('@') || authority.host().is_empty() {
        return Err("invalid_url");
    }
    Ok(trimmed.to_owned())
}

fn request_headers_store() -> &'static Mutex<std::collections::HashMap<String, (Instant, RequestHeaders)>> {
    static STORE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, (Instant, RequestHeaders)>>> =
        std::sync::OnceLock::new();
    STORE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn same_origin(left: &str, right: &str) -> bool {
    let (Ok(a), Ok(b)) = (left.parse::<ureq::http::Uri>(), right.parse::<ureq::http::Uri>()) else {
        return false;
    };
    a.scheme_str().zip(b.scheme_str()).is_some_and(|(sa, sb)| sa.eq_ignore_ascii_case(sb))
        && a.authority().zip(b.authority()).is_some_and(|(aa, ab)| {
            aa.host().eq_ignore_ascii_case(ab.host()) && aa.port_u16() == ab.port_u16()
        })
}

pub fn set_request_headers(url: &str, headers: RequestHeaders) -> Result<(), &'static str> {
    let valid_url = validate_handoff_url(url)?;
    let clean = headers.sanitized()?;
    let mut store = request_headers_store().lock();
    let now = Instant::now();
    store.retain(|_, (ts, _)| now.duration_since(*ts) < REQUEST_HEADER_TTL);
    if clean.is_empty() {
        store.remove(&valid_url);
        return Ok(());
    }
    if store.len() >= MAX_REQUEST_HEADER_ENTRIES && !store.contains_key(&valid_url) {
        if let Some(oldest) = store
            .iter()
            .min_by_key(|(_, (ts, _))| *ts)
            .map(|(k, _)| k.clone())
        {
            store.remove(&oldest);
        }
    }
    let names = clean.header_names();
    store.insert(valid_url, (now, clean));
    tracing::info!(headers = ?names, "Stored ephemeral browser handoff headers");
    Ok(())
}

pub fn clear_request_headers(url: &str) {
    request_headers_store().lock().remove(url.trim());
}

fn request_headers_for(origin_url: &str, target_url: &str) -> Option<RequestHeaders> {
    let mut store = request_headers_store().lock();
    let now = Instant::now();
    let (ts, mut headers) = store.get(origin_url)?.clone();
    if now.duration_since(ts) >= REQUEST_HEADER_TTL {
        store.remove(origin_url);
        return None;
    }
    if !same_origin(origin_url, target_url) {
        headers.cookie = None;
    }
    (!headers.is_empty()).then_some(headers)
}

fn apply_ureq_headers<B>(
    mut req: ureq::RequestBuilder<B>,
    origin_url: &str,
    target_url: &str,
) -> ureq::RequestBuilder<B> {
    if let Some(headers) = request_headers_for(origin_url, target_url) {
        if let Some(v) = headers.cookie { req = req.header("Cookie", v); }
        if let Some(v) = headers.referer { req = req.header("Referer", v); }
        if let Some(v) = headers.origin { req = req.header("Origin", v); }
        if let Some(v) = headers.user_agent { req = req.header("User-Agent", v); }
    }
    req
}

pub(crate) fn apply_reqwest_headers(
    mut req: reqwest::RequestBuilder,
    origin_url: &str,
    target_url: &str,
) -> reqwest::RequestBuilder {
    if let Some(headers) = request_headers_for(origin_url, target_url) {
        if let Some(v) = headers.cookie { req = req.header("Cookie", v); }
        if let Some(v) = headers.referer { req = req.header("Referer", v); }
        if let Some(v) = headers.origin { req = req.header("Origin", v); }
        if let Some(v) = headers.user_agent { req = req.header("User-Agent", v); }
    }
    req
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Limits {
    downloader: crate::range_plan::Policy,
    locked: bool,
    slots: usize,
    ahead: u64,
    ttl: Duration,
}

impl From<NetworkCache> for Limits {
    fn from(config: NetworkCache) -> Self {
        let c = config.normalized();
        let slots = c.disk_mb as u64 * 990_000 / BLOCK;
        let forward = ((slots * c.disk_forward_pct as u64 + 50) / 100).clamp(1, slots - 1);
        Self {
            downloader: c.downloader,
            locked: c.lock_downloader,
            slots: slots as usize,
            ahead: forward * BLOCK,
            ttl: Duration::from_secs(c.retention_minutes as u64 * 60),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SeekHold {
    active: bool,
    first: Option<f64>,
}

impl SeekHold {
    pub fn begin(&mut self) { self.active = true; self.first = None; }
    pub fn active(&self) -> bool { self.active }
    pub fn observe(&mut self, state: crate::PlaybackState, seeking: bool, pos: f64) {
        if !self.active { return; }
        if seeking || state != crate::PlaybackState::Playing || !pos.is_finite() {
            self.first = None;
        } else if pos > *self.first.get_or_insert(pos) {
            self.active = false;
        }
    }
}

const DISK_RESERVE: u64 = 512 << 20;
const RAM_SLOTS: usize = 64;

#[cfg(unix)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    unsafe {
        if libc::statvfs(name.as_ptr(), info.as_mut_ptr()) != 0 { return None; }
        let info = info.assume_init();
        Some((info.f_bavail as u64).saturating_mul(info.f_frsize as u64))
    }
}

#[cfg(windows)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(path: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let name: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    unsafe { (GetDiskFreeSpaceExW(name.as_ptr(), &mut available, std::ptr::null_mut(),
        std::ptr::null_mut()) != 0).then_some(available) }
}

#[cfg(not(any(unix, windows)))]
fn free_space(_: &Path) -> Option<u64> { None }

#[cfg(test)]
thread_local! { static FORCED_FREE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) }; }

fn can_store(dir: &Path, bytes: u64) -> bool {
    #[cfg(test)]
    if let Some(n) = FORCED_FREE.with(|v| v.get()) { return n >= DISK_RESERVE.saturating_add(bytes); }
    free_space(dir).is_some_and(|n| n >= DISK_RESERVE.saturating_add(bytes))
}

const TICK: Duration = Duration::from_secs(2);

#[cfg(not(test))]
fn root() -> PathBuf {
    crate::downloader_test::root().unwrap_or_else(|| crate::service::valor_cache_root().join("playback-v1"))
}
#[cfg(test)]
pub(crate) fn test_root_lock() -> parking_lot::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock()
}
#[cfg(test)]
fn root() -> PathBuf {
    std::env::temp_dir().join(format!("valor-cache-test-{}", std::process::id()))
}
fn lock(dir: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("lease"))?;
    file.try_lock()?;
    Ok(file)
}

fn lock_wait(dir: &Path, timeout: Duration) -> io::Result<File> {
    let deadline = Instant::now() + timeout;
    loop {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("lease"))?;
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

fn blocks(dir: &Path) -> io::Result<Vec<(SystemTime, PathBuf)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.path().extension().is_some_and(|e| e == "part") && entry.file_type()?.is_file() {
            files.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    files.sort_unstable();
    Ok(files)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Manifest {
    size: u64,
    ranges: bool,
    key: String,
    etag: String,
    last_modified: String,
}

fn meta_path(dir: &Path, url_hash: &str) -> PathBuf {
    dir.join(format!("{url_hash}.meta"))
}

fn valid_cache_key(key: &str) -> bool {
    key.len() > 1
        && key.ends_with('-')
        && key[..key.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
}

impl Manifest {
    fn load(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        if meta.len() > 4096 {
            return None;
        }
        let text = fs::read_to_string(path).ok()?;
        let mut lines = text.split('\n');
        if lines.next()? != "v1" {
            return None;
        }
        let size = lines.next()?.parse::<u64>().ok().filter(|&n| n > 0)?;
        let ranges = match lines.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let key = lines.next()?.to_owned();
        if !valid_cache_key(&key) {
            return None;
        }
        let etag = lines.next().unwrap_or_default().to_owned();
        let last_modified = lines.next().unwrap_or_default().to_owned();
        if etag.chars().any(char::is_control) || last_modified.chars().any(char::is_control) {
            return None;
        }
        Some(Self {
            size,
            ranges,
            key,
            etag,
            last_modified,
        })
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        self.save_inner(path, None).inspect_err(|e| cache_write_error("manifest", 0, e))
    }
    fn resume_start(path: &Path, seconds: f64, size: u64) -> Option<u64> {
        if !seconds.is_finite() || seconds <= 0.0 || fs::metadata(path).ok()?.len() > 4096 { return None; }
        let text = fs::read_to_string(path).ok()?;
        let (time, byte) = text.lines().nth(6)?.split_once(' ')?;
        let time = time.parse::<f64>().ok()?;
        let byte = byte.parse::<u64>().ok()?;
        ((time - seconds).abs() <= 10.0 && byte < size)
            .then(|| byte.saturating_sub(4 * 1024 * 1024) / BLOCK * BLOCK)
    }
    fn save_inner(&self, path: &Path, resume: Option<(f64, u64)>) -> io::Result<()> {
        if !valid_cache_key(&self.key)
            || self.size == 0
            || self.etag.chars().any(char::is_control)
            || self.last_modified.chars().any(char::is_control)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = format!(
            "v1\n{}\n{}\n{}\n{}\n{}",
            self.size,
            if self.ranges { "1" } else { "0" },
            self.key,
            self.etag,
            self.last_modified
        );
        if let Some((time, byte)) = resume {
            body.push_str(&format!("\n{time} {byte}"));
        }
        let tmp = path.with_extension("meta.tmp");
        fs::write(&tmp, body)?;
        fs::rename(tmp, path)
    }
}

fn expire(dir: &Path, limits: Limits) -> io::Result<bool> {
    let _guard = lock(dir)?;
    let mut empty = true;
    let mut live_keys = std::collections::HashSet::new();
    let mut remaining = limits.slots as u64 * BLOCK;
    for (modified, path) in blocks(dir)?.into_iter().rev() {
        let bytes = path.metadata()?.len();
        if bytes > remaining || modified.elapsed().unwrap_or_default() >= limits.ttl {
            fs::remove_file(path)?;
        } else {
            remaining -= bytes;
            empty = false;
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                if let Some((prefix, _)) = stem.rsplit_once('-') {
                    live_keys.insert(format!("{prefix}-"));
                }
            }
        }
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "meta") && entry.file_type()?.is_file() {
            let expired = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().unwrap_or_default() >= limits.ttl);
            let orphaned = Manifest::load(&path).is_none_or(|m| !live_keys.contains(&m.key));
            if expired || orphaned {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(empty)
}

pub fn cleanup_worker() {
    let dir = root();
    if !dir.is_dir() {
        return;
    }
    let Ok(single) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("worker"))
    else {
        return;
    };
    if single.try_lock().is_err() {
        return;
    }
    let mut limits = Limits::from(NetworkCache::default());
    let mut loaded = None;
    loop {
        if let Ok(path) = Settings::config_path() {
            let stamp = path.metadata().and_then(|m| m.modified()).ok();
            if stamp != loaded && stamp.is_some() {
                if let Ok(settings) = Settings::load_from_path(&path) {
                    limits = settings.network_cache.into();
                    loaded = stamp;
                }
            }
        }
        if !dir.exists() || matches!(expire(&dir, limits), Ok(true)) {
            drop(single);
            if dir.exists() && !matches!(expire(&dir, limits), Ok(true)) {
                start_cleanup();
            }
            return;
        }
        thread::sleep(TICK);
    }
}

pub fn recover_on_startup() {
    if root().is_dir() {
        start_cleanup();
    }
}

fn start_cleanup() {
    if crate::downloader_test::isolated() { return; }
    #[cfg(not(test))]
    if let Ok(exe) = std::env::current_exe() {
        use std::process::{Command, Stdio};
        let mut cmd = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        if let Ok(mut child) = cmd
            .arg("--valor-playback-cache-cleanup")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            thread::spawn(move || {
                let _ = child.wait();
            });
        } else {
            thread::spawn(cleanup_worker);
        }
    }
}

fn cache_write_error(kind: &str, offset: u64, err: &io::Error) {
    eprintln!("cache_write_error source={kind} offset={offset} kind={:?} errno={:?}",
        err.kind(), err.raw_os_error());
    #[cfg(test)]
    WRITE_ERRORS.with(|n| n.set(n.get()+1));
}

#[cfg(test)]
thread_local! {
    static WRITE_ERRORS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

struct Store {
    hold: SeekHold,
    ram: BTreeMap<u64, Vec<u8>>,
    memory_only: bool,
    _guard: File,
    dir: PathBuf,
    key: String,
    meta_path: Option<PathBuf>,
    sizes: BTreeMap<u64, u64>,
    playback_block: Option<u64>,
    resume_point: Option<(f64, u64)>,
    media_blocks: u64,
    sequential: bool,
    older: Vec<PathBuf>,
    limits: Limits,
    heartbeat: Instant,
}

impl Store {
    #[cfg(test)]
    fn open(dir: PathBuf, key: String, limits: Limits) -> io::Result<Self> {
        Self::open_media(dir, key, limits, 0)
    }

    fn open_media(dir: PathBuf, key: String, limits: Limits, size: u64) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let guard = lock_wait(&dir, Duration::from_secs(2))?;
        let mut store = Self {
            hold: SeekHold::default(),
            ram: BTreeMap::new(),
            memory_only: false,
            _guard: guard,
            dir,
            key,
            meta_path: None,
            sizes: BTreeMap::new(),
            playback_block: None,
            resume_point: None,
            media_blocks: size.div_ceil(BLOCK),
            sequential: false,
            older: vec![],
            limits,
            heartbeat: Instant::now(),
        };
        for (i, (modified, path)) in blocks(&store.dir)?.into_iter().rev().enumerate() {
            if i >= limits.slots || modified.elapsed().unwrap_or_default() >= limits.ttl {
                fs::remove_file(path)?;
                continue;
            }
            let index = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix(&store.key))
                .and_then(|s| s.parse::<u64>().ok());
            if let Some(index) = index {
                store.sizes.insert(index, path.metadata()?.len());
            } else {
                store.older.push(path);
            }
        }
        store.touch();
        Ok(store)
    }
    fn path(&self, index: u64) -> PathBuf {
        self.dir.join(format!("{}{index}.part", self.key))
    }
    fn touch(&mut self) {
        let now = SystemTime::now();
        for index in self.sizes.keys() {
            let _ = OpenOptions::new()
                .write(true)
                .open(self.path(*index))
                .and_then(|f| f.set_modified(now));
        }
        if let Some(meta) = &self.meta_path {
            let _ = OpenOptions::new()
                .write(true)
                .open(meta)
                .and_then(|f| f.set_modified(now));
        }
        self.older.retain(|path| {
            if path
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().unwrap_or_default() >= self.limits.ttl)
            {
                return fs::remove_file(path).is_err();
            }
            path.exists()
        });
        self.heartbeat = Instant::now();
    }
    fn initial_request(&self, offset: u64, size: u64, ranges: bool) -> u64 {
        if !ranges || !self.sizes.contains_key(&0) {
            return 0;
        }
        let gap = self.next_gap(offset);
        if gap >= size { self.next_gap(0).min(size) } else { gap }
    }

    fn is_cached_byte(&self, pos: u64) -> bool {
        self.sizes
            .get(&(pos / BLOCK))
            .is_some_and(|&len| len > pos % BLOCK)
    }

    fn cached_from(&self, hint: u64) -> Option<u64> {
        let (&block, &len) = self.sizes.range(hint / BLOCK..).next()?;
        (len > 0).then(|| block * BLOCK)
    }

    fn discard_until(&self, at: u64, target: u64) -> Option<u64> {
        if target <= at {
            return None;
        }
        let mut block = target / BLOCK;
        if !self.sizes.contains_key(&block) {
            return None;
        }
        while block > 0 && self.sizes.get(&(block - 1)) == Some(&BLOCK) {
            block -= 1;
        }
        let span_start = block * BLOCK;
        (span_start > at).then_some(span_start)
    }

    fn next_gap(&self, mut at: u64) -> u64 {
        while let Some(&len) = self.sizes.get(&(at / BLOCK)) {
            if len <= at % BLOCK {
                break;
            }
            at = at / BLOCK * BLOCK + len;
            if len < BLOCK {
                break;
            }
        }
        at
    }
    fn startup_page(&self, index: u64) -> bool {
        if self.limits.slots < 64 || self.media_blocks == 0 {
            return index == 0;
        }
        index < 4 || index >= self.media_blocks.saturating_sub(4)
    }

    fn median_block(&self) -> Option<u64> {
        let count = self.sizes.len();
        (count > 0).then(|| *self.sizes.keys().nth(count / 2).unwrap())
    }
    fn resize(&mut self, limits: Limits, cursor: u64) -> io::Result<()> {
        self.limits = limits;
        let mut remove = (self.sizes.len() + self.older.len()).saturating_sub(limits.slots);
        while remove > 0 {
            let Some(path) = self.older.last() else { break };
            fs::remove_file(path)?;
            self.older.pop();
            remove -= 1;
        }
        if remove == 0 { return Ok(()); }
        let mut candidates: Vec<_> = self.sizes.keys().copied().collect();
        let ahead = (limits.ahead / BLOCK).max(1);
        let back = (limits.slots as u64).saturating_sub(ahead).max(1);
        candidates.sort_unstable_by_key(|&index| {
            let weight = if index >= cursor { back } else { ahead };
            (index == cursor, Some(index) == self.playback_block, self.startup_page(index),
                std::cmp::Reverse(index.abs_diff(cursor).saturating_mul(weight)))
        });
        for victim in candidates.into_iter().take(remove) {
            self.remove_block(victim)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn append(&mut self, pos: u64, bytes: &[u8]) -> io::Result<()> {
        self.append_near(pos, bytes, None, |_| false)
    }
    fn append_near(
        &mut self,
        pos: u64,
        bytes: &[u8],
        anchor: Option<u64>,
        is_owned: impl Fn(u64) -> bool,
    ) -> io::Result<()> {
        self.append_checked(pos, bytes, anchor, is_owned)
            .inspect_err(|e| cache_write_error("direct", pos, e))
    }
    fn remove_block(&mut self, index: u64) -> io::Result<()> {
        if self.ram.remove(&index).is_none() { fs::remove_file(self.path(index))?; }
        self.sizes.remove(&index);
        Ok(())
    }

    fn forward_limit(&self, requested: u64) -> u64 {
        if self.memory_only { requested.min((RAM_SLOTS as u64 / 2) * BLOCK) } else { requested }
    }

    fn back_budget(&self) -> usize {
        if self.limits.slots <= 1 {
            return 0;
        }
        let ahead = (self.limits.ahead / BLOCK).clamp(1, self.limits.slots as u64 - 1) as usize;
        self.limits.slots.saturating_sub(ahead)
    }

    fn trim_back(
        &mut self,
        target: u64,
        keep: u64,
        is_owned: &impl Fn(u64) -> bool,
    ) -> io::Result<()> {
        if self.hold.active() {
            return Ok(());
        }
        let reserve = usize::from(keep < target && !self.sizes.contains_key(&keep));
        let budget = self.back_budget().saturating_sub(reserve);
        let pin_startup = self.limits.slots >= 8;
        let mut back: Vec<u64> = self
            .sizes
            .keys()
            .copied()
            .filter(|&k| k < target && (!pin_startup || !self.startup_page(k)))
            .collect();
        if back.len() <= budget {
            return Ok(());
        }
        let mut excess = back.len() - budget;
        for victim in back.drain(..) {
            if excess == 0 {
                break;
            }
            if victim == keep || Some(victim) == self.playback_block || is_owned(victim) {
                continue;
            }
            self.remove_block(victim)?;
            excess -= 1;
        }
        Ok(())
    }

    fn append_checked(&mut self, pos: u64, bytes: &[u8], anchor: Option<u64>,
                      is_owned: impl Fn(u64) -> bool) -> io::Result<()> {
        let i = pos / BLOCK;
        if !self.sizes.contains_key(&i) {
            let target = anchor.unwrap_or(i);
            let _ = self.trim_back(target, i, &is_owned);
            let extra = if self.hold.active() { (64 << 20) / BLOCK as usize } else { 0 };
            while self.sizes.len() + self.older.len() >= self.limits.slots + extra {
                if let Some(path) = self.older.pop() {
                    fs::remove_file(path)?;
                } else {
                    let pin_startup = self.limits.slots >= 8 && self.sizes.len() > 2;
                    let victim = *self
                        .sizes
                        .keys()
                        .filter(|&&k| k != i && !is_owned(k) && (!pin_startup || !self.startup_page(k)))
                        .max_by_key(|&&k| (
                            k != target,
                            Some(k) != self.playback_block,
                            self.sequential && k < target,
                            k.abs_diff(target),
                        ))
                        .ok_or(io::ErrorKind::StorageFull)?;
                    self.remove_block(victim)?;
                }
            }
        }
        let offset = pos % BLOCK;
        if self.sizes.get(&i).copied().unwrap_or(0) != offset || bytes.len() as u64 > BLOCK - offset
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if offset == 0 && !self.memory_only && !can_store(&self.dir, BLOCK) {
            eprintln!("cache_fallback source=direct cause=low_disk");
            self.memory_only = true;
        }
        if !self.memory_only && !self.ram.contains_key(&i) {
            let write = OpenOptions::new().create(true).append(true).open(self.path(i))
                .and_then(|mut file| file.write_all(bytes));
            if let Err(e) = write {
                cache_write_error("direct", pos, &e);
                self.memory_only = true;
            }
        }
        if self.memory_only || self.ram.contains_key(&i) {
            if !self.ram.contains_key(&i) {
                if self.ram.len() >= RAM_SLOTS {
                    let cursor = anchor.unwrap_or(i);
                    let victim = self.ram.keys().copied()
                        .filter(|&k| k != cursor && !is_owned(k))
                        .max_by_key(|k| k.abs_diff(cursor)).ok_or(io::ErrorKind::StorageFull)?;
                    self.remove_block(victim)?;
                }
                let mut prefix = vec![0; offset as usize];
                if offset > 0 { File::open(self.path(i))?.read_exact(&mut prefix)?; }
                let _ = fs::remove_file(self.path(i));
                self.ram.insert(i, prefix);
            }
            self.ram.get_mut(&i).unwrap().extend_from_slice(bytes);
        }
        self.sizes.insert(i, offset + bytes.len() as u64);
        Ok(())
    }
    fn read(&self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
        if !self
            .sizes
            .get(&(pos / BLOCK))
            .is_some_and(|len| *len > pos % BLOCK)
        {
            return Ok(0);
        }
        if let Some(bytes) = self.ram.get(&(pos / BLOCK)) {
            return (&bytes[(pos % BLOCK) as usize..]).read(buf);
        }
        let mut file = File::open(self.path(pos / BLOCK))?;
        file.seek(SeekFrom::Start(pos % BLOCK))?;
        file.read(buf)
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        if self.limits.ttl.is_zero() {
            for index in self.sizes.keys() {
                let _ = fs::remove_file(self.path(*index));
            }
            if let Some(meta) = &self.meta_path {
                let _ = fs::remove_file(meta);
            }
        } else {
            if let (Some(path), Some(point)) = (&self.meta_path, self.resume_point) {
                if let Some(m) = Manifest::load(path).filter(|m| m.key == self.key) {
                    if let Err(error) = m.save_inner(path, Some(point)) {
                        tracing::warn!(%error, "could not checkpoint resume offset");
                    }
                }
            }
            if self.sizes.len() + self.older.len() > self.limits.slots {
                let cursor = self.playback_block.or_else(|| self.median_block()).unwrap_or(0);
                let _ = self.resize(self.limits, cursor);
            }
            self.touch();
        }
    }
}

pub(crate) struct PageCache {
    pub hold: SeekHold,
    _guard: File,
    staged: Option<Box<PageCache>>,
    dir: PathBuf,
    key: String,
    meta_path: PathBuf,
    page_size: u64,
    total_size: u64,
    pages: BTreeMap<u64, u64>,
    older: Vec<(PathBuf, u64)>,
    limits: Limits,
    heartbeat: Instant,
    discard_on_drop: bool,
}

impl PageCache {
    pub fn open(identity: &str, total_size: u64, etag: &str, page_size: u64, config: NetworkCache) -> Option<Self> {
        if !config.disk_enabled || total_size == 0 || page_size == 0 {
            return None;
        }
        let dir = root();
        let url_hash = blake3::hash(identity.as_bytes()).to_hex().to_string();
        let key = format!("{}-", blake3::hash(format!("{identity}\n{page_size}").as_bytes()).to_hex());
        #[cfg(test)]
        let dir = dir.with_extension(&url_hash);
        let meta = meta_path(&dir, &url_hash);
        let limits = Limits::from(config);
        let cache = Self::open_in(dir, meta, key, total_size, etag, page_size, limits)
            .inspect_err(|err| eprintln!("cache_fallback source=zip cause=open kind={:?}", err.kind()))
            .ok()?;
        start_cleanup();
        Some(cache)
    }

    fn open_in(
        dir: PathBuf,
        meta_path: PathBuf,
        key: String,
        total_size: u64,
        etag: &str,
        page_size: u64,
        limits: Limits,
    ) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let guard = lock_wait(&dir, Duration::from_secs(2))?;
        let manifest_matches = Manifest::load(&meta_path)
            .is_some_and(|m| m.key == key && m.size == total_size && m.ranges && m.etag == etag);
        let mut cache = Self {
            hold: SeekHold::default(),
            _guard: guard,
            staged: None,
            dir,
            key,
            meta_path,
            page_size,
            total_size,
            pages: BTreeMap::new(),
            older: Vec::new(),
            limits,
            heartbeat: Instant::now(),
            discard_on_drop: false,
        };
        let mut remaining = limits.slots as u64 * BLOCK;
        for (modified, path) in blocks(&cache.dir)?.into_iter().rev() {
            let bytes = path.metadata()?.len();
            if bytes > remaining || modified.elapsed().unwrap_or_default() >= limits.ttl {
                let _ = fs::remove_file(path);
                continue;
            }
            let index = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix(&cache.key))
                .and_then(|s| s.parse::<u64>().ok());
            if manifest_matches {
                if let Some(index) = index {
                    let base = index.saturating_mul(page_size);
                    let expected = if base < total_size {
                        Some(page_size.min(total_size - base))
                    } else {
                        None
                    };
                    if expected.is_some_and(|len| path.metadata().ok().is_some_and(|m| m.len() == len)) {
                        remaining -= bytes;
                        cache.pages.insert(index, bytes);
                        continue;
                    }
                    let _ = fs::remove_file(path);
                    continue;
                }
            } else if index.is_some() {
                let _ = fs::remove_file(path);
                continue;
            }
            remaining -= bytes;
            cache.older.push((path, bytes));
        }
        let manifest = Manifest {
            size: total_size,
            ranges: true,
            key: cache.key.clone(),
            etag: etag.chars().filter(|c| !c.is_control()).collect(),
            last_modified: String::new(),
        };
        manifest.save(&cache.meta_path)?;
        cache.touch();
        Ok(cache)
    }

    fn path(&self, index: u64) -> PathBuf {
        self.dir.join(format!("{}{index}.part", self.key))
    }

    fn touch(&mut self) {
        let now = SystemTime::now();
        for index in self.pages.keys() {
            let _ = OpenOptions::new()
                .write(true)
                .open(self.path(*index))
                .and_then(|f| f.set_modified(now));
        }
        let _ = OpenOptions::new()
            .write(true)
            .open(&self.meta_path)
            .and_then(|f| f.set_modified(now));
        self.older.retain(|(path, _)| {
            if path
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().unwrap_or_default() >= self.limits.ttl)
            {
                return fs::remove_file(path).is_err();
            }
            path.exists()
        });
        self.heartbeat = Instant::now();
    }

    pub fn read_staged(&mut self, base: u64) -> Option<Vec<u8>> {
        self.staged.as_mut()?.read(base)
    }

    pub fn staged(&self) -> Option<&PageCache> {
        self.staged.as_deref()
    }

    pub fn stage(&mut self, identity: &str, size: u64, etag: &str) -> bool {
        let key = format!("{}-", blake3::hash(format!("{identity}\n{}", self.page_size).as_bytes()).to_hex());
        if key == self.key { return false; }
        if self.staged.as_ref().is_none_or(|s| s.key != key) {
            self.cancel_stage();
            let meta = meta_path(&self.dir, blake3::hash(identity.as_bytes()).to_hex().as_ref());
            let manifest = Manifest {
                key: key.clone(), size, ranges: true,
                etag: etag.chars().filter(|c| !c.is_control()).collect(),
                last_modified: String::new(),
            };
            let valid = Manifest::load(&meta).as_ref() == Some(&manifest);
            let Ok(guard) = self._guard.try_clone() else { return false };
            let mut staged = Box::new(Self {
                hold: SeekHold::default(),
                _guard: guard, dir: self.dir.clone(),
                key, meta_path: meta, page_size: self.page_size, total_size: size,
                pages: BTreeMap::new(), older: Vec::new(), staged: None,
                limits: self.limits, heartbeat: Instant::now(), discard_on_drop: false,
            });
            self.older.retain(|(path, bytes)| {
                let Some(index) = path.file_stem().and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix(&staged.key))
                    .and_then(|s| s.parse::<u64>().ok()) else { return true };
                let base = index.saturating_mul(staged.page_size);
                if valid && base < size && *bytes == staged.page_size.min(size - base) {
                    staged.pages.insert(index, *bytes);
                } else {
                    let _ = fs::remove_file(path);
                }
                false
            });
            if let Err(error) = manifest.save(&staged.meta_path) {
                eprintln!("Could not save staged ZIP cache manifest: {error}");
                staged.release_pages(&mut self.older);
                return false;
            }
            self.staged = Some(staged);
        }
        true
    }

    fn release_pages(&mut self, dest: &mut Vec<(PathBuf, u64)>) {
        if !self.discard_on_drop && !self.limits.ttl.is_zero() {
            for (index, bytes) in std::mem::take(&mut self.pages) {
                dest.push((self.path(index), bytes));
            }
        }
    }

    pub fn cancel_stage(&mut self) {
        if let Some(mut staged) = self.staged.take() {
            staged.release_pages(&mut self.older);
        }
    }

    pub fn promote(mut self, identity: &str) -> Option<Self> {
        let mut staged = self.staged.take()?;
        if staged.meta_path != meta_path(&self.dir, blake3::hash(identity.as_bytes()).to_hex().as_ref()) {
            return None;
        }
        self.release_pages(&mut staged.older);
        staged.older.append(&mut self.older);
        Some(*staged)
    }

    pub fn spare_forward(&self, focus: u64) -> u64 {
        let ahead: u64 = self.pages.range(focus / self.page_size..).map(|(_, n)| *n).sum();
        let staged = self.staged.as_ref().map_or(0, |s| s.pages.values().sum::<u64>());
        self.limits.ahead.saturating_sub(ahead + staged)
    }

    pub fn write_staged(&mut self, base: u64, data: &[u8], focus: u64) -> bool {
        let bytes = data.len() as u64;
        if self.staged.is_none() || bytes > self.spare_forward(focus) { return false; }
        let budget = self.limits.slots as u64 * BLOCK;
        let mut used = self.pages.values().sum::<u64>() + self.older.iter().map(|(_, n)| n).sum::<u64>()
            + self.staged.as_ref().unwrap().pages.values().sum::<u64>() + bytes;
        while used > budget {
            if let Some((file, n)) = self.older.pop() {
                let _ = fs::remove_file(file);
                used -= n;
            } else if let Some((&index, _)) = self.pages.first_key_value().filter(|(i, _)| **i < focus / self.page_size) {
                let _ = fs::remove_file(self.path(index));
                used -= self.pages.remove(&index).unwrap();
            } else {
                return false;
            }
        }
        let staged = self.staged.as_mut().unwrap();
        staged.write(base, data, 0);
        staged.contains(base)
    }

    pub fn set_config(&mut self, config: NetworkCache, focus: u64) {
        self.cancel_stage();
        self.limits = Limits::from(config);
        self.trim(focus, 0);
    }

    fn resume_page(&self, index: u64) -> bool {
        let history = (self.limits.slots as u64 * BLOCK).saturating_sub(self.limits.ahead);
        history >= 8 * self.page_size && (index < 2 || index == (self.total_size - 1) / self.page_size)
    }

    fn trim(&mut self, focus: u64, incoming: u64) -> bool {
        let budget = self.limits.slots as u64 * BLOCK;
        if self.hold.active() && incoming > 0 {
            let used = self.pages.values().sum::<u64>()
                + self.older.iter().map(|(_, n)| n).sum::<u64>()
                + self.staged.as_ref().map_or(0, |s| s.pages.values().sum::<u64>());
            if used + incoming <= budget + (64 << 20) { return true; }
        }
        let back_budget = budget.saturating_sub(self.limits.ahead);
        let focus_index = focus / self.page_size;
        let mut back_used: u64 = self
            .pages
            .range(..focus_index)
            .map(|(_, &bytes)| bytes)
            .sum();
        while back_used > back_budget {
            let Some(&victim) = self.pages.range(..focus_index).find(|(i, _)| !self.resume_page(**i)).map(|(i, _)| i) else {
                break;
            };
            let _ = fs::remove_file(self.path(victim));
            back_used = back_used.saturating_sub(self.pages.remove(&victim).unwrap_or(0));
        }
        let mut used = incoming
            + self
                .staged
                .as_ref()
                .map_or(0, |s| s.pages.values().sum::<u64>())
            + self.pages.values().sum::<u64>()
            + self.older.iter().map(|(_, n)| n).sum::<u64>();
        while used > budget {
            if let Some((path, bytes)) = self.older.pop() {
                let _ = fs::remove_file(path);
                used -= bytes;
            } else if let Some(stage) = self.staged.as_mut().filter(|s| !s.pages.is_empty()) {
                let (index, bytes) = stage.pages.pop_last().unwrap();
                let _ = fs::remove_file(stage.path(index));
                used -= bytes;
            } else if let Some(&victim) = self.pages.keys().filter(|&&i| i != focus_index && !self.resume_page(i)).max_by_key(|&&index| {
                let pos = index * self.page_size;
                let focus = focus_index * self.page_size;
                let allowance = if pos >= focus {
                    self.limits.ahead
                } else {
                    back_budget
                };
                pos.abs_diff(focus) as u128 * budget as u128 / allowance.max(1) as u128
            }) {
                let _ = fs::remove_file(self.path(victim));
                used -= self.pages.remove(&victim).unwrap();
            } else {
                break;
            }
        }
        used <= budget
    }

    pub fn discard_on_drop(&mut self) {
        self.discard_on_drop = true;
        if let Some(stage) = self.staged.as_mut() { stage.discard_on_drop = true; }
    }

    pub fn read(&mut self, base: u64) -> Option<Vec<u8>> {
        if !base.is_multiple_of(self.page_size) || base >= self.total_size {
            return None;
        }
        let index = base / self.page_size;
        let expected = *self.pages.get(&index)?;
        let data = match fs::read(self.path(index)) {
            Ok(data) => data,
            Err(e) => {
                eprintln!("cache_miss source=zip offset={base} cause=read_error kind={:?}", e.kind());
                self.pages.remove(&index);
                return None;
            }
        };
        if data.len() as u64 != expected {
            eprintln!("cache_miss source=zip offset={base} cause=short_page");
            self.pages.remove(&index);
            return None;
        }
        if self.heartbeat.elapsed() > Duration::from_secs(10) {
            self.touch();
        }
        Some(data)
    }

    pub fn write(&mut self, base: u64, data: &[u8], focus: u64) -> bool {
        if !can_store(&self.dir, data.len() as u64) {
            eprintln!("cache_fallback source=zip offset={base} cause=low_disk");
            return false;
        }
        if let Err(e) = self.write_checked(base, data, focus) {
            cache_write_error("zip", base, &e);
            return false;
        }
        true
    }
    fn write_checked(&mut self, base: u64, data: &[u8], focus: u64) -> io::Result<()> {
        if !base.is_multiple_of(self.page_size) || base >= self.total_size {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let expected = self.page_size.min(self.total_size - base);
        if data.len() as u64 != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let index = base / self.page_size;
        if !self.pages.contains_key(&index) && !self.trim(focus, expected) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let dest = self.path(index);
        let tmp = self.dir.join(format!("{}{index}.part.tmp", self.key));
        if let Err(e) = fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, &dest)) {
            let _ = fs::remove_file(tmp);
            return Err(e);
        }
        self.pages.insert(index, expected);
        if self.heartbeat.elapsed() > Duration::from_secs(10) { self.touch(); }
        Ok(())
    }

    pub fn forward_bytes(&self) -> u64 {
        self.limits.ahead
    }

    pub fn contains(&self, base: u64) -> bool {
        self.pages.contains_key(&(base / self.page_size))
    }

    pub fn offsets(&self) -> Vec<u64> {
        self.pages.keys().map(|&i| i * self.page_size).collect()
    }
}

impl Drop for PageCache {
    fn drop(&mut self) {
        if self.discard_on_drop || self.limits.ttl.is_zero() {
            for index in self.pages.keys() {
                let _ = fs::remove_file(self.path(*index));
            }
            let _ = fs::remove_file(&self.meta_path);
        } else {
            self.touch();
        }
    }
}

#[derive(Default)]
struct State {
    store: Option<Store>,
    size: u64,
    offset: u64,
    seek_start: Option<u64>,
    duration_secs: f64,
    outro_secs: Option<f64>,
    ranges: bool,
    resuming: bool,
    resume_start: Option<u64>,
    paused: bool,
    resume_deadline: Option<Instant>,
    failed: bool,
    issue: Option<&'static str>,
    redirect: Option<String>,
    handshake_failed: bool,
    warm_manifest: Option<Manifest>,
    refresh_at: Option<u64>,
    frontier: u64,
    owners: BTreeMap<u64, u64>,
}
#[derive(Default)]
struct Shared {
    queued: AtomicBool,
    preview: Mutex<Option<ureq::http::Response<ureq::Body>>>,
    requested_limits: Mutex<Option<Limits>>,
    scrubbing: AtomicBool,
    meter: crate::transfer::Meter,
    stopped: AtomicBool,
    reader: AtomicU64,
    measure_pgs: AtomicBool,
    pgs_margin: AtomicU64,
    state: Mutex<State>,
    wake: Condvar,
}

pub(crate) struct Session {
    shared: Arc<Shared>,
    pub url: String,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        self.shared.wake.notify_all();
        let mut store = self.shared.state.lock().store.take();
        if let (Some(store), Some(limits)) = (&mut store, *self.shared.requested_limits.lock()) {
            store.limits.ttl = limits.ttl;
        }
        drop(store);
    }
}

impl Session {
    #[cfg(test)]
    pub fn start(url: &str, config: NetworkCache) -> Option<Self> {
        Self::start_with_resume(url, config, false)
    }

    pub fn start_with_resume(url: &str, config: NetworkCache, resuming: bool) -> Option<Self> {
        Self::start_at(url, config, if resuming { f64::INFINITY } else { 0.0 })
    }

    pub fn start_at(url: &str, config: NetworkCache, seconds: f64) -> Option<Self> {
        Self::start_session(url, config, seconds, false, None)
    }

    pub(crate) fn queue_sequential(url: &str, config: NetworkCache) -> Option<Self> {
        if !config.disk_enabled { return None; }
        Self::start_session(url, config, 0., true, None)
    }

    pub(crate) fn promote(&self, config: NetworkCache) {
        self.shared.queued.store(false, Ordering::Release);
        self.set_config(config);
    }

    pub(crate) fn refreshed(&self, url: &str, config: NetworkCache, seconds: f64) -> Option<Self> {
        Self::start_session(url, config, seconds, false, Some(self))
    }

    pub(crate) fn is_refreshed(&self) -> bool {
        self.shared.state.lock().refresh_at.is_some()
    }

    pub(crate) fn has_cache(&self) -> bool {
        self.shared.state.lock().store.as_ref().is_some_and(|store| !store.sizes.is_empty())
    }

    fn start_session(url: &str, config: NetworkCache, seconds: f64, queued: bool, previous: Option<&Self>) -> Option<Self> {
        let preview = if queued {
            let mut slot = PREVIEW.lock();
            if !slot.as_ref().is_some_and(|(key, time, response)| {
                key == url && time.elapsed() < Duration::from_secs(300) && response.status().as_u16() == 200
            }) { return None; }
            slot.take().map(|(_, _, response)| response)
        } else { None };
        let resuming = seconds > 0.0;
        if url.starts_with("http://127.0.0.1:")
            && (url.contains("/valor-zip/") || url.contains("/valor-torrent/"))
        {
            return None;
        }
        if !config.disk_enabled && !is_gofile(url) {
            return None;
        }
        let limits = Limits::from(config);
        let base = url.split('?').next()?.to_ascii_lowercase();
        if !(base.starts_with("http://") || base.starts_with("https://"))
            || base.ends_with(".m3u8")
            || base.ends_with(".mpd")
            || base.ends_with(".m3u")
            || url.contains(['\r', '\n'])
            || crate::service::valor_server_started(url)
        {
            return None;
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
        listener.set_nonblocking(true).ok()?;
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).ok()?;
        let route = format!("/{}", blake3::hash(&secret).to_hex());
        let local = format!("http://{}{route}", listener.local_addr().ok()?);
        let shared = Arc::new(Shared::default());
        shared.queued.store(queued, Ordering::Release);
        *shared.preview.lock() = preview;
        let url_hash = blake3::hash(url.as_bytes()).to_hex().to_string();
        let dir = root();
        let meta = meta_path(&dir, &url_hash);
        {
            let mut s = shared.state.lock();
            s.resuming = resuming;
            if resuming {
                s.resume_deadline = Some(Instant::now() + Duration::from_secs(70));
            }
            if let Some(old) = previous {
                // Move the live store (including RAM pages and the directory lock).
                // Dropping and reopening it would purge zero-retention sessions.
                let mut prior = old.shared.state.lock();
                let store = prior.store.as_ref()?;
                let manifest = Manifest::load(store.meta_path.as_ref()?)?;
                if manifest.key != store.key || manifest.size != prior.size { return None; }
                let offset = prior.offset.min(prior.size);
                let mut gap = store.next_gap(offset).min(prior.size);
                if gap == prior.size { gap = store.next_gap(0).min(prior.size); }
                s.size = prior.size;
                s.offset = offset;
                s.resume_start = Some(offset);
                s.refresh_at = Some(gap);
                s.frontier = store.next_gap(0);
                s.duration_secs = prior.duration_secs;
                s.outro_secs = prior.outro_secs;
                s.ranges = prior.ranges;
                s.warm_manifest = Some(manifest);
                old.shared.stopped.store(true, Ordering::Release);
                s.store = prior.store.take();
                old.shared.wake.notify_all();
            } else if let Some(manifest) = config.disk_enabled.then(|| Manifest::load(&meta)).flatten()
                .filter(|m| m.key == cache_key(url, m.size, &m.etag, &m.last_modified))
            {
                if let Ok(mut store) = Store::open_media(dir.clone(), manifest.key.clone(), limits, manifest.size) {
                    if !store.sizes.is_empty() {
                        store.meta_path = Some(meta.clone());
                        s.size = manifest.size;
                        s.ranges = manifest.ranges;
                        if manifest.ranges {
                            if store.next_gap(0) >= STARTUP_BYTES as u64 {
                                s.resume_start = Manifest::resume_start(&meta, seconds, manifest.size);
                            }
                        } else if let Some(hint) = Manifest::resume_start(&meta, seconds, manifest.size) {
                            s.resume_start = if store.is_cached_byte(hint) {
                                Some(hint)
                            } else {
                                store.cached_from(hint)
                            };
                        }
                        s.frontier = store.next_gap(0);
                        s.store = Some(store);
                        s.warm_manifest = Some(manifest);
                        start_cleanup();
                    }
                }
            }
        }
        let server = shared.clone();
        let original = Arc::new(url.to_owned());
        let fallback = original.clone();
        thread::Builder::new()
            .name("valor-cache-reader".into())
            .spawn(move || {
                while !server.stopped.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if Arc::strong_count(&server) > 12 {
                                continue;
                            }
                            let (s, route, url) = (server.clone(), route.clone(), fallback.clone());
                            let _ = thread::Builder::new()
                                .name("valor-cache-http".into())
                                .spawn(move || {
                                    let _ = serve(stream, &s, &route, &url);
                                });
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(15))
                        }
                        Err(_) => break,
                    }
                }
            })
            .ok()?;
        let session = Self {
            shared: shared.clone(),
            url: local,
        };
        thread::Builder::new()
            .name("valor-cache-download".into())
            .spawn(move || {
                while !shared.stopped.load(Ordering::Acquire) {
                    if download(&shared, &original, &dir, &meta, limits, config.disk_enabled).is_ok() {
                        break;
                    }
                    let mut s = shared.state.lock();
                    if s.refresh_at.is_some() {
                        s.issue.get_or_insert("VAL-121");
                        s.handshake_failed = true;
                        s.failed = true;
                        shared.wake.notify_all();
                        break;
                    }
                    let retry = s.warm_manifest.is_some() && s.store.is_some();
                    if retry || s.store.is_some() {
                        s.handshake_failed = true;
                        if !retry && !s.ranges {
                            s.issue.get_or_insert("VAL-121");
                        }
                    } else {
                        s.failed = true;
                    }
                    shared.wake.notify_all();
                    drop(s);
                    if !retry {
                        break;
                    }
                    thread::sleep(Duration::from_secs(3));
                }
            })
            .ok()?;
        Some(session)
    }

    pub fn set_scrubbing(&self, active: bool) {
        if self.shared.scrubbing.swap(active, Ordering::AcqRel) != active {
            self.shared.wake.notify_all();
        }
    }

    pub fn set_config(&self, config: NetworkCache) {
        *self.shared.requested_limits.lock() = Some(Limits::from(config));
        self.shared.wake.notify_all();
    }

    pub(crate) fn pgs_margin_percent(&self) -> f64 {
        self.shared.measure_pgs.store(true, Ordering::Relaxed);
        self.shared.pgs_margin.load(Ordering::Relaxed) as f64 / 100.
    }

    pub(crate) fn range_stats(&self) -> Option<(usize, usize, crate::RangeStats)> {
        let state = self.shared.state.try_lock()?;
        if state.failed || !state.ranges { return None; }
        let ready = state.store.as_ref()?.next_gap(state.offset).saturating_sub(state.offset);
        Some((self.shared.meter.active(), MAX_POOL_CONNS, self.shared.meter.ranges(ready)))
    }

    pub(crate) fn transfer(&self) -> Option<crate::TransferStats> {
        (!self.shared.state.lock().failed).then(|| self.shared.meter.stats())
    }

    pub fn issue(&self) -> Option<&'static str> {
        self.shared.state.lock().issue
    }

    pub fn observe_playback(&self, state: crate::PlaybackState, seeking: bool, pos: f64, byte: Option<u64>) {
        let Some(mut s) = self.shared.state.try_lock() else { return };
        s.paused = state == crate::PlaybackState::Paused;
        let byte = byte.filter(|b| *b < s.size && !seeking && pos.is_finite() && pos > 0.);
        if let Some(store) = &mut s.store {
            store.hold.observe(state, seeking, pos);
            if let Some(b) = byte { store.resume_point = Some((pos, b)); }
        }
    }

    pub fn reset_speed(&self) {
        self.shared.meter.seek();
        if let Some(store) = &mut self.shared.state.lock().store { store.hold.begin(); }
    }

    pub fn finish_resume(&self) {
        let mut s = self.shared.state.lock();
        if s.resuming {
            s.resume_deadline = Some(Instant::now() + Duration::from_secs(2));
        }
    }

    pub fn protect_playhead(&self, offset: Option<u64>) {
        let Some(mut state) = self.shared.state.try_lock() else { return };
        let block = offset.filter(|&byte| byte < state.size).map(|byte| byte / BLOCK);
        if let Some(store) = state.store.as_mut() {
            store.playback_block = block;
        }
    }

    pub fn set_duration(&self, duration_secs: f64) {
        if duration_secs.is_finite() && duration_secs > 0.0 {
            let mut s = self.shared.state.lock();
            if (s.duration_secs - duration_secs).abs() > 0.1 {
                s.duration_secs = duration_secs;
                self.shared.wake.notify_all();
            }
        }
    }

    pub fn set_outro_secs(&self, outro_secs: Option<f64>) {
        let mut s = self.shared.state.lock();
        let next = outro_secs.filter(|&v| v.is_finite() && v > 0.0);
        if s.outro_secs != next {
            s.outro_secs = next;
            self.shared.wake.notify_all();
        }
    }

    pub fn timeline(&self, duration: f64) -> Vec<(f64, f64)> {
        let s = self.shared.state.lock();
        if s.size == 0 || !duration.is_finite() || duration <= 0. { return Vec::new(); }
        let Some(store) = &s.store else { return Vec::new() };
        let mut spans: Vec<(u64, u64)> = Vec::new();
        for (&block, &len) in &store.sizes {
            let start = block * BLOCK;
            if len == 0 || start >= s.size { continue; }
            let end = (start + len).min(s.size);
            if let Some(last) = spans.last_mut().filter(|last| last.1 == start) {
                last.1 = end;
            } else {
                spans.push((start, end));
            }
        }
        let time = |byte| duration * byte as f64 / s.size as f64;
        spans.into_iter().map(|(a,b)| (time(a), time(b))).collect()
    }

    pub fn cached_span_at(&self, duration: f64, time_secs: f64) -> Option<(f64, f64)> {
        if duration <= 0.0 || !duration.is_finite() || time_secs < 0.0 {
            return None;
        }
        self.timeline(duration)
            .into_iter()
            .find(|&(start, end)| end > start && time_secs >= start - 1.0 && time_secs <= end)
    }

    pub fn is_sequential(&self) -> bool {
        let s = self.shared.state.lock();
        !s.ranges && s.size > 0 && !s.failed
    }

    pub fn supports_ranges(&self) -> bool {
        let s = self.shared.state.lock();
        s.ranges && s.size > 0 && !s.failed
    }

    pub fn sequential_window(&self, duration: f64) -> Option<(f64, f64)> {
        let s = self.shared.state.lock();
        if s.ranges || s.failed || s.size == 0 || duration <= 0. || !duration.is_finite() {
            return None;
        }
        let store = s.store.as_ref()?;
        let anchor = if store.next_gap(s.offset) > s.offset {
            s.offset
        } else if let Some(start) = s.resume_start.filter(|&r| store.next_gap(r) > r) {
            start
        } else if s.frontier > 0 {
            s.frontier.saturating_sub(1)
        } else {
            return Some((0., 0.));
        };
        let end = store.next_gap(anchor).min(s.size);
        let mut first = anchor / BLOCK;
        while first > 0 && store.sizes.get(&(first - 1)) == Some(&BLOCK) {
            first -= 1;
        }
        let time = |b: u64| duration * b as f64 / s.size as f64;
        Some((time(first * BLOCK), time(end)))
    }
}

fn serve(mut stream: TcpStream, shared: &Shared, route: &str, url: &str) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let mut request = Vec::new();
    let mut buf = [0; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf)?;
        if n == 0 || request.len() > 16384 {
            return Ok(());
        }
        request.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&request);
    let mut lines = text.lines();
    let mut fields = lines.next().unwrap_or_default().split_whitespace();
    let method = fields.next().unwrap_or_default();
    if !matches!(method, "GET" | "HEAD") || fields.next() != Some(route) {
        return Ok(());
    }
    let range = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("Range"))
        .and_then(|(_, v)| v.trim().strip_prefix("bytes=")?.split_once('-'));
    let mut pos = range.and_then(|(a, _)| a.parse().ok()).unwrap_or(0u64);
    let mut state = shared.state.lock();
    while state.size == 0 && !state.failed && !shared.stopped.load(Ordering::Acquire) {
        shared.wake.wait_for(&mut state, TICK);
    }
    if shared.stopped.load(Ordering::Acquire) {
        return Ok(());
    }
    if state.failed {
        let has_cached = state
            .store
            .as_ref()
            .is_some_and(|st| st.next_gap(pos) > pos);
        if state.issue.is_some() && !has_cached {
            drop(state);
            return stream.write_all(b"HTTP/1.1 422 Unprocessable Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        if !has_cached {
            let target = state.redirect.clone();
            let url = target.as_deref().unwrap_or(url);
            drop(state);
            return write!(stream,"HTTP/1.1 307 Temporary Redirect\r\nLocation: {url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    }
    let size = state.size;
    let end = range
        .and_then(|(_, b)| b.parse::<u64>().ok())
        .map_or(size, |n| n.saturating_add(1).min(size));
    if pos >= end
        || (!state.ranges
            && pos > state.frontier
            && state.store.as_ref().is_none_or(|s| s.next_gap(pos) == pos))
    {
        drop(state);
        return write!(stream,"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n");
    }
    drop(state);
    let status = if range.is_some() {
        format!(
            "206 Partial Content\r\nContent-Range: bytes {pos}-{}/{size}",
            end - 1
        )
    } else {
        "200 OK".into()
    };
    write!(stream,"HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",end-pos)?;
    if method == "HEAD" {
        return Ok(());
    }
    let generation = {
        let mut s = shared.state.lock();
        let generation = shared.reader.fetch_add(1, Ordering::AcqRel) + 1;
        s.seek_start = (pos.abs_diff(s.offset) >= BLOCK).then_some(pos);
        s.offset = pos;
        shared.wake.notify_all();
        generation
    };
    let mut block = vec![0; 128 * 1024];
    let mut waited = false;
    let mut last_miss = None;
    while pos < end
        && !shared.stopped.load(Ordering::Acquire)
        && shared.reader.load(Ordering::Acquire) == generation
    {
        let mut s = shared.state.lock();
        if shared.reader.load(Ordering::Acquire) != generation {
            break;
        }
        let prev_block = s.offset / BLOCK;
        s.offset = pos;
        if pos / BLOCK != prev_block {
            shared.wake.notify_all();
        }
        let Some(store) = &s.store else {
            if s.failed {
                break;
            }
            shared.wake.wait_for(&mut s, Duration::from_millis(50));
            continue;
        };
        let len = (end - pos).min(block.len() as u64) as usize;
        let n = store.read(pos, &mut block[..len]).inspect_err(|e| {
            eprintln!("cache_miss source=direct offset={pos} cause=read_error kind={:?}", e.kind());
        })?;
        if n == 0 && !waited {
            let cause = if shared.meter.cooldown(Instant::now()).is_some() { "throttled" }
                else if s.owners.contains_key(&(pos / BLOCK)) { "in_flight" }
                else if store.sizes.contains_key(&(pos / BLOCK)) { "partial" }
                else { "uncached" };
            let miss = (pos / BLOCK, cause);
            if last_miss != Some(miss) {
                eprintln!("cache_miss source=direct page={} offset={pos} cause={cause}", miss.0);
                last_miss = Some(miss);
            }
        }
        if n > 0 && pos % BLOCK == 0 && !waited { shared.meter.hit(); }
        waited = n == 0;
        if n == 0 {
            if s.failed || (!s.ranges && (s.handshake_failed || pos < s.frontier)) {
                break;
            }
            shared.wake.notify_all();
            shared.wake.wait_for(&mut s, Duration::from_millis(100));
            continue;
        }
        drop(s);
        if shared.measure_pgs.load(Ordering::Relaxed)
            && shared.pgs_margin.load(Ordering::Relaxed) == 0
        {
            if let Some(margin) = pgs_bottom_margin(&block[..n]) {
                shared.pgs_margin.store(margin, Ordering::Relaxed);
            }
        }
        stream.write_all(&block[..n])?;
        pos += n as u64;
    }
    Ok(())
}

fn pgs_bottom_margin(bytes: &[u8]) -> Option<u64> {
    for (i, _) in bytes.windows(3).enumerate().filter(|(_, b)| *b == [0x16, 0, 19]) {
        let p = bytes.get(i..i + 35)?;
        if p[13] != 1 || p[16] != p[26] || p[22..26] != [0x17, 0, 10, 1] {
            continue;
        }
        let word = |n: usize| u64::from(u16::from_be_bytes([p[n], p[n + 1]]));
        let (width, height) = (word(3), word(5));
        let (x, y, w, h) = (word(27), word(29), word(31), word(33));
        if height < 240 || w == 0 || h == 0 || x + w > width || y + h > height
            || y < height / 2 || (height - y - h) * 5 > height
            || !(x..x+w).contains(&word(18)) || !(y..y+h).contains(&word(20))
        {
            continue;
        }
        return Some(((height - y - h) * 10_000 / height).max(1));
    }
    None
}

fn parse_content_range_size(value: &str, expected_start: u64) -> Option<u64> {
    let prefix = format!("bytes {expected_start}-");
    value
        .strip_prefix(&prefix)
        .and_then(|s| s.split_once('/'))
        .and_then(|(end, total)| {
            let end = end.parse::<u64>().ok()?;
            let total = total.parse::<u64>().ok()?;
            (expected_start <= end && end < total).then_some(total)
        })
}

fn cache_key(url: &str, size: u64, etag: &str, last_modified: &str) -> String {
    format!(
        "{}-",
        blake3::hash(format!("{BLOCK}\n{url}\n{size}\n{etag}\n{last_modified}").as_bytes()).to_hex()
    )
}

fn heartbeat_until_stopped(shared: &Shared) {
    while !shared.stopped.load(Ordering::Acquire) {
        let mut s = shared.state.lock();
        if let Some(store) = s.store.as_mut() {
            if store.heartbeat.elapsed() > Duration::from_secs(10) {
                store.touch();
            }
        } else {
            break;
        }
        shared.wake.wait_for(&mut s, Duration::from_secs(2));
    }
}

fn is_gofile(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|a| {
            let host = a.as_str().to_ascii_lowercase();
            !host.contains('@') && (host == "gofile.io" || host.ends_with(".gofile.io"))
        })
}

pub(crate) fn direct_candidate(url: &str) -> Option<String> {
    if !is_gofile(url) || url.contains(['?', '#']) {
        return None;
    }
    let uri = url.parse::<ureq::http::Uri>().ok()?;
    let (id, file) = uri.path().strip_prefix("/download/web/")?.split_once('/')?;
    if id.is_empty()
        || file.is_empty()
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    Some(url.replacen("/download/web/", "/download/direct/", 1))
}

pub(crate) fn media_type(response: &ureq::http::Response<ureq::Body>) -> String {
    response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

pub(crate) fn is_rate_limited_body(content_type: &str, body: &str) -> bool {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("text/html") || ct.contains("application/xhtml+xml") {
        return body.to_ascii_lowercase().contains("<title>google drive - quota exceeded</title>");
    }
    if !(ct.contains("json") || ct.contains("text/plain") || ct.is_empty()) {
        return false;
    }
    let low = body.to_ascii_lowercase();
    [
        "rate_limit",
        "rate limit",
        "ratelimit",
        "bandwidth",
        "quota",
        "too_many",
        "too many",
        "limit_reached",
        "captcha",
    ]
    .iter()
    .any(|k| low.contains(k))
}

pub(crate) fn hotlink_denied(body: &str) -> bool {
    let text = body.to_ascii_lowercase();
    text.contains("hotlink") || text.contains("hot_link") || text.contains("hot-link")
}

fn forbidden_issue(
    content_type: &str,
    response: &mut ureq::http::Response<ureq::Body>,
) -> &'static str {
    if response.headers().contains_key("retry-after") {
        return "VAL-115";
    }
    let mut snippet = Vec::new();
    let _ = response
        .body_mut()
        .as_reader()
        .take(4096)
        .read_to_end(&mut snippet);
    let body = String::from_utf8_lossy(&snippet);
    if hotlink_denied(&body) {
        "VAL-116"
    } else if is_rate_limited_body(content_type, &body) {
        "VAL-115"
    } else {
        "VAL-102"
    }
}

fn resolve_page(
    history: &[ureq::http::Uri],
    request: impl FnOnce(&str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(String, ureq::http::Response<ureq::Body>), &'static str> {
    let candidate = history
        .iter()
        .rev()
        .find_map(|uri| direct_candidate(&uri.to_string()))
        .ok_or("VAL-114")?;
    let mut media = request(&candidate).map_err(|err| match err {
        ureq::Error::StatusCode(401 | 403) => "VAL-102",
        _ => "VAL-114",
    })?;
    let status = media.status().as_u16();
    if status == 401 {
        return Err("VAL-102");
    }
    if status == 403 {
        let ct = media_type(&media);
        return Err(forbidden_issue(&ct, &mut media));
    }
    let mime = media_type(&media);
    if matches!(status, 200 | 206)
        && (mime.starts_with("video/")
            || mime.starts_with("audio/")
            || matches!(
                mime.as_str(),
                "application/octet-stream" | "application/x-matroska"
            ))
    {
        Ok((candidate, media))
    } else {
        Err("VAL-114")
    }
}

pub(crate) const MEDIA_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

static STRICT_TLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn configure_media_tls(settings: &valor_core::settings::Settings) {
    let strict = settings.skin_id == "vlc" && settings.vlc_strict_tls;
    if STRICT_TLS.swap(strict, std::sync::atomic::Ordering::Relaxed) != strict {
        tracing::info!(strict, "Changed TLS policy for new media clients");
    }
}

fn media_provider(strict: bool) -> rustls::crypto::CryptoProvider {
    let mut provider = rustls::crypto::aws_lc_rs::default_provider();
    if strict {
        provider.cipher_suites.retain(|suite| suite.version() == &rustls::version::TLS13);
    }
    provider
}

pub(crate) fn current_media_provider() -> rustls::crypto::CryptoProvider {
    media_provider(STRICT_TLS.load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn media_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(MEDIA_USER_AGENT)
        .max_idle_age(Duration::from_secs(15))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    current_media_provider(),
                ))
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .build()
        .into()
}

pub(crate) fn direct_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RT: std::sync::OnceLock<Option<tokio::runtime::Runtime>> = std::sync::OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .thread_name("direct-http")
            .enable_all()
            .build()
            .ok()
    })
    .as_ref()
}

pub(crate) fn direct_http_client() -> Option<reqwest::Client> {
    static CLIENTS: [std::sync::OnceLock<Option<reqwest::Client>>; 2] =
        [const { std::sync::OnceLock::new() }; 2];
    let strict = STRICT_TLS.load(std::sync::atomic::Ordering::Relaxed);
    CLIENTS[usize::from(strict)]
        .get_or_init(|| {
            let roots =
                rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
                media_provider(strict),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|error| tracing::error!(strict, %error, "Media TLS configuration failed")).ok()?
            .with_root_certificates(roots)
            .with_no_client_auth();
            reqwest::Client::builder()
                .user_agent(MEDIA_USER_AGENT)
                .tls_backend_preconfigured(tls)
                .http1_only()
                .tcp_nodelay(true)
                .pool_max_idle_per_host(MAX_POOL_CONNS)
                .pool_idle_timeout(Duration::from_secs(15))
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(20))
                .build()
                .map_err(|error| tracing::error!(strict, builder = error.is_builder(), "Media HTTP client creation failed"))
                .ok()
        })
        .clone()
}

#[test]
fn vlc_media_tls_policy_switch() {
    let mut settings = valor_core::settings::Settings::default();
    settings.skin_id = "vlc".into();
    let defaults = rustls::crypto::aws_lc_rs::default_provider().cipher_suites;
    for strict in [false, true, false] {
        settings.vlc_strict_tls = strict;
        configure_media_tls(&settings);
        let suites = current_media_provider().cipher_suites;
        assert!(!suites.is_empty());
        if strict {
            assert!(suites.iter().all(|s| s.version() == &rustls::version::TLS13));
        } else {
            assert_eq!(suites, defaults);
        }
        assert!(direct_http_client().is_some());
        let _agent = media_agent();
    }
    settings.vlc_strict_tls = true;
    settings.skin_id = "netflix".into();
    configure_media_tls(&settings);
    assert_eq!(current_media_provider().cipher_suites, defaults);
}

pub(crate) struct DirectSeed {
    pub final_url: String,
    pub size: u64,
    pub etag: String,
    pub last_modified: String,
    pub prefix: Vec<u8>,
}

fn direct_seeds() -> &'static Mutex<std::collections::HashMap<String, (DirectSeed, Instant)>> {
    static SEEDS: std::sync::OnceLock<
        Mutex<std::collections::HashMap<String, (DirectSeed, Instant)>>,
    > = std::sync::OnceLock::new();
    SEEDS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn remote_filenames() -> &'static Mutex<std::collections::HashMap<String, (String, Instant)>> {
    static NAMES: std::sync::OnceLock<
        Mutex<std::collections::HashMap<String, (String, Instant)>>,
    > = std::sync::OnceLock::new();
    NAMES.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub(crate) fn register_direct_seed(url: &str, seed: DirectSeed) {
    if seed.size == 0 || seed.prefix.len() != seed.size.min(STARTUP_BYTES as u64) as usize {
        return;
    }
    let mut map = direct_seeds().lock();
    let now = Instant::now();
    map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(30));
    if map.len() >= 16 {
        map.clear();
    }
    map.insert(url.to_owned(), (seed, now));
}

fn take_direct_seed(url: &str) -> Option<DirectSeed> {
    let mut map = direct_seeds().lock();
    let now = Instant::now();
    map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(30));
    map.remove(url).map(|(seed, _)| seed)
}

pub(crate) fn peek_direct_seed_meta(url: &str) -> Option<(String, u64)> {
    let mut map = direct_seeds().lock();
    let now = Instant::now();
    map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(30));
    map.get(url).map(|(seed, _)| (seed.final_url.clone(), seed.size))
}

pub(crate) fn record_remote_filename(url: &str, final_url: &str, title: String) {
    if title.trim().is_empty() {
        return;
    }
    let mut map = remote_filenames().lock();
    let now = Instant::now();
    map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(600));
    if map.len() >= 64 {
        map.clear();
    }
    map.insert(url.to_owned(), (title.clone(), now));
    if final_url != url && !final_url.is_empty() {
        map.insert(final_url.to_owned(), (title, now));
    }
}

pub fn cached_remote_filename(url: &str) -> Option<String> {
    cached_raw_filename(url).map(|name| crate::service::clean_remote_media_title(&name))
}

pub(crate) fn cached_raw_filename(url: &str) -> Option<String> {
    let mut map = remote_filenames().lock();
    let now = Instant::now();
    map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(600));
    map.get(url.trim()).map(|(name, _)| name.clone())
}

fn write_span_to_store(
    store: &mut Store,
    mut pos: u64,
    mut data: &[u8],
    anchor: Option<u64>,
) -> io::Result<u64> {
    let mut written_total = 0u64;
    while !data.is_empty() {
        let block = pos / BLOCK;
        let in_block = pos % BLOCK;
        let room = (BLOCK - in_block) as usize;
        let take = data.len().min(room);
        let piece = &data[..take];
        let existing = store.sizes.get(&block).copied().unwrap_or(0);
        if in_block > existing {
            cache_write_error("direct_gap", pos, &io::ErrorKind::InvalidData.into());
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "write gap or evicted block",
            ));
        }
        let skip = (existing - in_block) as usize;
        if skip < take {
            store.append_near(block * BLOCK + existing, &piece[skip..], anchor, |_| false)?;
            written_total += (take - skip) as u64;
        }
        pos += take as u64;
        data = &data[take..];
    }
    Ok(written_total)
}

fn write_pool_span(
    store: &mut Store,
    mut pos: u64,
    mut data: &[u8],
    anchor: Option<u64>,
    owners: &BTreeMap<u64, u64>,
    req_id: u64,
) -> io::Result<u64> {
    let mut written_total = 0u64;
    while !data.is_empty() {
        let block = pos / BLOCK;
        if owners.get(&block) != Some(&req_id) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let in_block = pos % BLOCK;
        let room = (BLOCK - in_block) as usize;
        let take = data.len().min(room);
        let piece = &data[..take];
        let existing = store.sizes.get(&block).copied().unwrap_or(0);
        if in_block != existing {
            cache_write_error("direct_gap", pos, &io::ErrorKind::InvalidData.into());
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "write gap or evicted block",
            ));
        }
        store.append_near(block * BLOCK + existing, piece, anchor, |k| {
            owners.contains_key(&k)
        })?;
        written_total += take as u64;
        pos += take as u64;
        data = &data[take..];
    }
    Ok(written_total)
}

#[derive(Clone, Copy, Debug)]
struct WindowPlan {
    playhead: u64,
    end_limit: u64,
    window_end: u64,
    buffer_secs: f64,
    target_conns: usize,
}

struct BufferSample {
    contiguous_bytes: u64,
    speed_bps: f64,
    warmup_elapsed: bool,
}

fn prioritize_landing(seek_start: &mut Option<u64>, available_end: u64, size: u64,
                      duration: f64, speed: f64) -> bool {
    let Some(start) = *seek_start else { return false };
    if !duration.is_finite() || duration <= 0.0 { return false; }
    let rate = size as f64 / duration;
    let needed = ((2.0 * rate).ceil() as u64).min(SEGMENT);
    if available_end >= start.saturating_add(needed).min(size) {
        *seek_start = None;
        return false;
    }
    speed < 1.5 * rate
}

fn compute_window_plan(
    playhead: u64,
    size: u64,
    duration_secs: f64,
    outro_secs: Option<f64>,
    limits_ahead: u64,
    BufferSample { contiguous_bytes, speed_bps, warmup_elapsed }: BufferSample,
) -> WindowPlan {
    let playhead = playhead.min(size);
    let bitrate = if duration_secs > 0.0 && duration_secs.is_finite() {
        (size as f64 / duration_secs).max(1.0)
    } else {
        FALLBACK_BITRATE_BPS
    };
    let end_limit = outro_secs
        .filter(|&o| o.is_finite() && o > 0.0 && duration_secs > 0.0)
        .map(|o| ((o * bitrate).ceil() as u64).min(size))
        .filter(|&ob| playhead < ob)
        .unwrap_or(size);
    let buffer_secs = contiguous_bytes as f64 / bitrate;
    let max_window_end = playhead.saturating_add(limits_ahead).min(end_limit);
    let (window_end, target_conns) = if buffer_secs < 30.0 {
        let win = (30.0 * bitrate).ceil() as u64;
        let conns = if buffer_secs < 5. && (!warmup_elapsed || speed_bps > 0.) {
            MAX_POOL_CONNS
        } else if warmup_elapsed && speed_bps > 0.0 && speed_bps < 1.5 * bitrate {
            4
        } else {
            2
        };
        (playhead.saturating_add(win).min(max_window_end), conns)
    } else if buffer_secs < 60.0 {
        let win = (60.0 * bitrate).ceil() as u64;
        (playhead.saturating_add(win).min(max_window_end), 3)
    } else {
        let min_win = (90.0 * bitrate).ceil() as u64;
        let grow = contiguous_bytes
            .saturating_add(MAX_POOL_CONNS as u64 * SEGMENT)
            .max(min_win);
        (
            playhead.saturating_add(grow).min(max_window_end),
            MAX_POOL_CONNS,
        )
    };
    WindowPlan {
        playhead,
        end_limit,
        window_end,
        buffer_secs,
        target_conns,
    }
}

#[allow(clippy::too_many_arguments)]
fn find_nearest_segment(
    store: &Store,
    owners: &BTreeMap<u64, u64>,
    retry_after: &BTreeMap<u64, (Instant, u32)>,
    playhead: u64,
    window_end: u64,
    end_limit: u64,
    max_ahead_end: u64,
    segment: u64,
    now: Instant,
) -> Option<(u64, u64, Vec<u64>)> {
    let effective_end = end_limit.min(max_ahead_end);
    if playhead >= window_end || playhead >= effective_end {
        return None;
    }
    let start_block = playhead / BLOCK;
    let end_block = window_end.min(effective_end).div_ceil(BLOCK);
    let hard_end_block = effective_end.div_ceil(BLOCK);

    let mut chosen = None;
    for b in start_block..end_block {
        let block_limit = BLOCK.min(effective_end.saturating_sub(b * BLOCK));
        let existing = store.sizes.get(&b).copied().unwrap_or(0);
        if existing >= block_limit || owners.contains_key(&b) {
            continue;
        }
        if retry_after.get(&b).is_some_and(|(until, _)| *until > now) {
            continue;
        }
        if b * BLOCK + existing >= window_end {
            break;
        }
        chosen = Some((b, existing));
        break;
    }
    let (b, existing) = chosen?;
    let req_start = b * BLOCK + existing;
    let mut blocks = vec![b];
    for next in b + 1..hard_end_block.min(b + segment / BLOCK) {
        if store.sizes.get(&next).copied().unwrap_or(0) != 0
            || owners.contains_key(&next)
            || retry_after.get(&next).is_some_and(|(until, _)| *until > now)
        {
            break;
        }
        blocks.push(next);
    }
    let req_end = ((b + blocks.len() as u64) * BLOCK).min(effective_end);
    let req_len = req_end - req_start;
    Some((req_start, req_len, blocks))
}

struct ActiveRequest {
    id: u64,
    start: u64,
    len: u64,
    blocks: Vec<u64>,
    started_at: Instant,
    first_byte_ms: AtomicU64,
    last_byte_ms: AtomicU64,
    bytes: AtomicU64,
    status: std::sync::atomic::AtomicU16,
    token: tokio_util::sync::CancellationToken,
    cancel_reason: Mutex<Option<&'static str>>,
}

impl ActiveRequest {
    fn end_byte(&self) -> u64 {
        self.start.saturating_add(self.len)
    }

    fn last_activity(&self) -> Instant {
        let ms = self.last_byte_ms.load(Ordering::Acquire);
        if ms == u64::MAX {
            self.started_at
        } else {
            self.started_at + Duration::from_millis(ms)
        }
    }
}

enum OutcomeKind {
    Completed,
    Unavailable(&'static str),
    Forbidden {
        active_at_send: usize,
        retry_after: Option<Duration>,
        rate_limited: bool,
    },
    Throttled { active_at_send: usize, retry_after: Option<Duration> },
    Cancelled,
    Failed { requeue_immediate: bool },
}

struct RequestOutcome {
    id: u64,
    blocks: Vec<u64>,
    bytes: u64,
    kind: OutcomeKind,
}

pub(crate) fn drive_time_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis()
}

// Only emit fixed event names and numeric transfer data. No URL, headers or bodies.
pub fn drive_event(url: &str, event: &'static str) {
    if std::env::var_os("VALOR_DRIVE_TRACE").is_some() && crate::remote_zip::drive::file_id(url).is_some() {
        eprintln!("valor-drive {} {event}", crate::disk_cache::drive_time_ms());
    }
}

struct RequestLogGuard {
    drive: bool,
    req: Arc<ActiveRequest>,
    end_reason: &'static str,
}

impl Drop for RequestLogGuard {
    fn drop(&mut self) {
        if !self.drive && std::env::var_os("VALOR_REMOTE_TRACE").is_none() { return; }
        let status = self.req.status.load(Ordering::Acquire);
        let fb = self.req.first_byte_ms.load(Ordering::Acquire);
        let bytes = self.req.bytes.load(Ordering::Acquire);
        if self.drive {
            let elapsed = self.req.started_at.elapsed().as_millis().max(1);
            let bps = bytes as u128 * 1000 / elapsed;
            eprintln!("valor-drive {} range={}+{} status={status} first_ms={:?} bytes={bytes} elapsed_ms={elapsed} bytes_per_sec={bps} result={}",
                crate::disk_cache::drive_time_ms(), self.req.start, self.req.len, (fb != u64::MAX).then_some(fb), self.end_reason);
            return;
        }
        eprintln!(
            "disk_cache: req id={} start={} length={} status={} first_byte_ms={} bytes={} end_reason={}",
            self.req.id,
            self.req.start,
            self.req.len,
            if status == 0 {
                "-".to_owned()
            } else {
                status.to_string()
            },
            if fb == u64::MAX {
                "-".to_owned()
            } else {
                fb.to_string()
            },
            bytes,
            self.end_reason,
        );
    }
}

#[derive(Default)]
struct Parallelism {
    sample: Option<(Instant, u64)>,
    baseline: Option<(usize, u64)>,
    ceiling: usize,
    retry: Option<Instant>,
}

impl Parallelism {
    fn target(&mut self, now: Instant, bytes: u64, active: usize, allowed: usize, initial: usize) -> usize {
        if active == 0 || allowed == 1 {
            self.sample = None;
            self.baseline = None;
            return if self.ceiling == 0 { allowed.min(initial) } else { allowed.min(self.ceiling) };
        }
        let (at, previous) = *self.sample.get_or_insert((now, bytes));
        let elapsed = now.saturating_duration_since(at);
        if elapsed >= Duration::from_secs(2) {
            self.sample = Some((now, bytes));
            let rate = (bytes.saturating_sub(previous) as f64 / elapsed.as_secs_f64()) as u64;
            let before = self.baseline.replace((active, rate));
            let lost_speed = before.is_some_and(|(n, old)| {
                active >= n && rate < old.saturating_mul(70) / 100
            });
            let flat_probe = before.is_some_and(|(n, old)| {
                active > n && rate < old.saturating_mul(110) / 100
            });
            if rate == 0 || lost_speed || flat_probe {
                self.ceiling = active.saturating_sub(1).max(1);
                self.retry = Some(now + Duration::from_secs(6));
            } else if self.retry.is_none_or(|until| now >= until) {
                self.ceiling = (active + 1).min(MAX_POOL_CONNS);
                self.retry = None;
            }
        }
        if self.ceiling == 0 { allowed.min(initial) } else { allowed.min(self.ceiling) }
    }
}

struct RangePool {
    generation: u64,
    frontier: crate::range_plan::Frontier,
    selector: crate::range_plan::Selector,
    parallel: Parallelism,
    client: reqwest::Client,
    next_req_id: u64,
    started_at: Instant,
    active: BTreeMap<u64, Arc<ActiveRequest>>,
    retry_after: BTreeMap<u64, (Instant, u32)>,
    conn_limit: usize,
    conn_cap: usize,
    forbidden_streak: u32,
    saw_rate_limited_403: bool,
    throttle_backoff_level: u32,
    throttle_until: Option<Instant>,
    last_throttle_at: Option<Instant>,
    success_since_throttle: bool,
    done_tx: crossbeam_channel::Sender<RequestOutcome>,
    done_rx: crossbeam_channel::Receiver<RequestOutcome>,
}

impl RangePool {
    fn new() -> Option<Self> {
        let (done_tx, done_rx) = crossbeam_channel::unbounded();
        Some(Self {
            generation: 0,
            frontier: Default::default(),
            selector: Default::default(),
            parallel: Parallelism::default(),
            client: direct_http_client()?,
            next_req_id: 1,
            started_at: Instant::now(),
            active: BTreeMap::new(),
            retry_after: BTreeMap::new(),
            conn_limit: MAX_POOL_CONNS,
            conn_cap: MAX_POOL_CONNS,
            forbidden_streak: 0,
            saw_rate_limited_403: false,
            throttle_backoff_level: 0,
            throttle_until: None,
            last_throttle_at: None,
            success_since_throttle: false,
            done_tx,
            done_rx,
        })
    }

    fn cancel_request(
        &mut self,
        id: u64,
        reason: &'static str,
        owners: &mut BTreeMap<u64, u64>,
    ) {
        if let Some(req) = self.active.remove(&id) {
            for &b in &req.blocks {
                if owners.get(&b) == Some(&id) {
                    owners.remove(&b);
                }
            }
            *req.cancel_reason.lock() = Some(reason);
            req.token.cancel();
        }
    }

    fn cancel_all(&mut self, reason: &'static str, owners: &mut BTreeMap<u64, u64>) {
        let ids: Vec<u64> = self.active.keys().copied().collect();
        for id in ids {
            self.cancel_request(id, reason, owners);
        }
    }

    fn record_throttle(&mut self, active_at_send: usize, now: Instant) {
        self.selector.interrupt();
        let same_wave = self
            .last_throttle_at
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(250));
        if same_wave {
            self.conn_limit = self.conn_limit.min(active_at_send.saturating_sub(1).max(1));
        } else {
            let base = self.conn_limit.min(active_at_send.max(1));
            self.conn_limit = base.saturating_sub(1).max(1);
            self.throttle_backoff_level = (self.throttle_backoff_level + 1).min(5);
        }
        let delay_ms = (500u64 << (self.throttle_backoff_level.saturating_sub(1))).min(8000);
        self.throttle_until = self.throttle_until.max(Some(now + Duration::from_millis(delay_ms)));
        self.last_throttle_at = Some(now);
        self.success_since_throttle = false;
    }

    fn maybe_recover_limit(&mut self, now: Instant) {
        if self.conn_limit < self.conn_cap
            && self.success_since_throttle
            && self
                .last_throttle_at
                .is_some_and(|t| now.duration_since(t) >= THROTTLE_RECOVERY)
        {
            self.conn_limit = (self.conn_limit + 1).min(self.conn_cap);
            self.throttle_backoff_level = 0;
            self.success_since_throttle = false;
            self.last_throttle_at = (self.conn_limit < self.conn_cap).then_some(now);
        }
    }

    fn drain_outcomes(&mut self, shared: &Arc<Shared>, now: Instant) {
        while let Ok(outcome) = self.done_rx.try_recv() {
            let was_active = self.active.remove(&outcome.id).is_some();
            let mut cleared_issue = false;
            {
                let mut s = shared.state.lock();
                for &b in &outcome.blocks {
                    if s.owners.get(&b) == Some(&outcome.id) {
                        s.owners.remove(&b);
                    }
                }
                if outcome.bytes > 0 && s.issue == Some("VAL-107") {
                    s.issue = None;
                    cleared_issue = true;
                }
            }
            if cleared_issue {
                shared.wake.notify_all();
            }
            if outcome.bytes > 0 && self.throttle_until.is_none_or(|until| now >= until) {
                self.forbidden_streak = 0;
                self.saw_rate_limited_403 = false;
            }
            if !was_active {
                continue;
            }
            if matches!(&outcome.kind, OutcomeKind::Failed { .. } | OutcomeKind::Throttled { .. }
                | OutcomeKind::Forbidden { rate_limited: true, .. }) {
                shared.meter.retry();
            }
            match outcome.kind {
                OutcomeKind::Unavailable(issue) => {
                    let mut s = shared.state.lock();
                    s.issue = Some(issue);
                    s.failed = true;
                    self.cancel_all("unavailable", &mut s.owners);
                    shared.wake.notify_all();
                    return;
                }
                OutcomeKind::Forbidden {
                    active_at_send,
                    retry_after,
                    rate_limited,
                } => {
                    for b in &outcome.blocks {
                        self.retry_after.remove(b);
                    }
                    let same_wave = self
                        .last_throttle_at
                        .is_some_and(|t| now.duration_since(t) < Duration::from_millis(250));
                    if active_at_send > 1 {
                        self.conn_cap = self.conn_cap.min(active_at_send.saturating_sub(1).max(1));
                    }
                    self.record_throttle(active_at_send, now);
                    self.conn_limit = self.conn_limit.min(self.conn_cap);
                    if let Some(delay) = retry_after {
                        self.throttle_until = self.throttle_until.max(Some(now + delay));
                    }
                    self.saw_rate_limited_403 |= rate_limited;
                    if !same_wave {
                        self.forbidden_streak = self.forbidden_streak.saturating_add(1);
                    }
                    if self.conn_limit == 1 && self.forbidden_streak >= 4 {
                        let issue = if self.saw_rate_limited_403 {
                            "VAL-115"
                        } else {
                            "VAL-102"
                        };
                        let mut s = shared.state.lock();
                        s.issue = Some(issue);
                        s.failed = true;
                        self.cancel_all("unavailable", &mut s.owners);
                        shared.wake.notify_all();
                        return;
                    }
                }
                OutcomeKind::Completed => {
                    for b in &outcome.blocks {
                        self.retry_after.remove(b);
                    }
                    if outcome.bytes > 0 {
                        if self.throttle_until.is_none_or(|until| now >= until) {
                            self.success_since_throttle = true;
                            self.throttle_backoff_level = 0;
                        }
                    }
                }
                OutcomeKind::Throttled { active_at_send, retry_after } => {
                    for b in &outcome.blocks {
                        self.retry_after.remove(b);
                    }
                    self.record_throttle(active_at_send, now);
                    if let Some(delay) = retry_after {
                        self.throttle_until = self.throttle_until.max(Some(now + delay));
                    }
                }
                OutcomeKind::Cancelled => {
                    for b in &outcome.blocks {
                        self.retry_after.remove(b);
                    }
                }
                OutcomeKind::Failed { requeue_immediate } => {
                    if requeue_immediate {
                        for b in &outcome.blocks {
                            self.retry_after.remove(b);
                        }
                    } else {
                        for &b in &outcome.blocks {
                            let fails = self
                                .retry_after
                                .get(&b)
                                .map_or(0, |(_, c)| *c)
                                .saturating_add(1);
                            let delay_ms = (200u64 << fails.saturating_sub(1).min(3)).min(2000);
                            self.retry_after
                                .insert(b, (now + Duration::from_millis(delay_ms), fails));
                        }
                    }
                }
            }
        }
    }

    fn furthest_active(&self, playhead: u64, exclude: Option<u64>) -> Option<u64> {
        self.active
            .values()
            .filter(|r| Some(r.id) != exclude)
            .max_by_key(|r| (r.start.abs_diff(playhead), r.id))
            .map(|r| r.id)
    }

    #[allow(clippy::too_many_arguments)]
    fn tick(
        &mut self,
        shared: &Arc<Shared>,
        source: &str,
        validator: &str,
        size: u64,
        limits: Limits,
    ) -> Duration {
        let now = Instant::now();
        self.drain_outcomes(shared, now);
        self.maybe_recover_limit(now);
        self.retry_after.retain(|_, (until, _)| now.saturating_duration_since(*until) < THROTTLE_RECOVERY);

        let Some(rt) = direct_runtime() else {
            return Duration::from_millis(250);
        };

        let mut to_spawn = Vec::new();
        let mut stall_wait = None;
        let stats = shared.meter.stats();
        let speed_bps = stats.bytes_per_second as f64;
        let warmup_elapsed = self.started_at.elapsed() >= Duration::from_millis(250);

        {
            let mut s = shared.state.lock();
            if s.failed { return Duration::from_secs(1); }
            if s.resuming && s.resume_deadline.is_some_and(|t| now >= t) {
                s.resuming = false;
                s.resume_deadline = None;
            }
            let generation = shared.reader.load(Ordering::Acquire);
            if generation != self.generation {
                self.generation = generation;
                self.frontier = Default::default();
                self.selector.interrupt();
                self.parallel = Default::default();
                shared.meter.seek();
                if s.seek_start.is_some() {
                    self.cancel_all("seek", &mut s.owners);
                    self.retry_after.clear();
                }
            }
            let resuming = s.resuming;
            let playhead = if resuming && generation == 0 {
                s.resume_start.unwrap_or(s.offset)
            } else { s.offset }.min(size);
            let duration_secs = s.duration_secs;
            let outro_secs = s.outro_secs;
            let limits = shared.requested_limits.lock().unwrap_or(limits);
            if s.store.as_ref().is_some_and(|store| store.limits != limits) {
                if s.store.as_ref().is_some_and(|store| limits.slots < store.limits.slots) {
                    self.cancel_all("resize", &mut s.owners);
                }
                if let Some(store) = s.store.as_mut() {
                    if store.resize(limits, playhead / BLOCK).is_err() {
                        s.failed = true;
                        shared.wake.notify_all();
                        return Duration::ZERO;
                    }
                    s.frontier = store.next_gap(0);
                }
            }
            let State { store, owners, seek_start, .. } = &mut *s;
            let Some(store) = store.as_mut() else {
                return Duration::from_millis(100);
            };
            if store.heartbeat.elapsed() > Duration::from_secs(10) {
                store.touch();
            }
            if !resuming {
                let cursor_block = playhead / BLOCK;
                let _ = store.trim_back(cursor_block, cursor_block, &|k| owners.contains_key(&k));
            }
            let ahead = if resuming && !store.sizes.is_empty() {
                limits.ahead.min(SEGMENT)
            } else {
                limits.ahead
            };
            let ahead = store.forward_limit(ahead);
            let contiguous = store.next_gap(playhead).min(size).saturating_sub(playhead);
            let plan = compute_window_plan(
                playhead,
                size,
                duration_secs,
                outro_secs,
                ahead,
                BufferSample { contiguous_bytes: contiguous, speed_bps, warmup_elapsed },
            );

            self.retry_after.retain(|&block, _| {
                block >= playhead / BLOCK && block < plan.window_end.div_ceil(BLOCK)
            });
            let disk_end = (playhead / BLOCK * BLOCK).saturating_add(ahead);
            let outside_ids: Vec<u64> = self
                .active
                .values()
                .filter(|r| r.end_byte() <= plan.playhead || r.start >= plan.window_end || r.end_byte() > disk_end)
                .map(|r| r.id)
                .collect();
            for id in outside_ids {
                self.cancel_request(id, "seek", owners);
            }

            let first_missing = playhead.saturating_add(contiguous).min(plan.end_limit);
            if first_missing < plan.end_limit {
                if let Some(&stalled_id) = owners.get(&(first_missing / BLOCK)) {
                    if let Some(stalled_req) = self.active.get(&stalled_id).cloned() {
                        let elapsed = now.duration_since(stalled_req.last_activity());
                        let distant = first_missing == playhead
                            && (stalled_req.start + stalled_req.bytes.load(Ordering::Acquire)) / BLOCK < playhead / BLOCK;
                        if distant || elapsed >= STALL_TIMEOUT {
                            for &b in &stalled_req.blocks {
                                self.retry_after.remove(&b);
                            }
                            self.cancel_request(stalled_id, "stall", owners);
                            if !distant {
                                self.selector.interrupt();
                                self.parallel.ceiling = 2;
                                self.parallel.retry = Some(now + Duration::from_secs(6));
                            }
                        } else {
                            stall_wait = Some(STALL_TIMEOUT - elapsed);
                        }
                    }
                }
            }

            let first_block = first_missing / BLOCK;
            let pinned = owners.get(&first_block).copied();
            let landing = prioritize_landing(
                seek_start, playhead + contiguous, size, duration_secs, speed_bps,
            );
            let scrubbing = shared.scrubbing.load(Ordering::Acquire);
            let urgent_seconds = 10.;
            let urgent = plan.buffer_secs < urgent_seconds && first_missing < plan.window_end;
            let rate = if duration_secs > 0. { size as f64 / duration_secs } else { 0. };
            let front = self.frontier.plan(now, playhead, first_missing, rate);
            let large = size >= 8 * SEGMENT;
            let eligible = large && !scrubbing && !resuming && !landing
                && first_missing < plan.window_end && self.conn_limit > 1
                && self.throttle_until.is_none_or(|until| now >= until)
                && shared.meter.cooldown(now).is_none()
                && self.retry_after.get(&first_block).is_none_or(|(until, _)| now >= *until);
            let previous = self.selector.policy();
            self.selector.configure(limits.downloader, limits.locked);
            if shared.meter.3.load(Ordering::Acquire) { self.selector.transport_failed(); }
            let policy = self.selector.observe(now, stats.bytes, first_missing, rate, eligible);
            shared.meter.scheduling((large || policy == crate::range_plan::Policy::YtDlp).then_some(policy), rate);
            if previous != policy {
                self.parallel.sample = None;
                self.parallel.baseline = None;
            }
            let adaptive = large && policy == crate::range_plan::Policy::Adaptive;
            let desired = if scrubbing { 1 } else if adaptive {
                let cap = if self.parallel.retry.is_some_and(|t| now < t) {2} else {front.workers};
                front.workers.min(self.conn_limit).min(cap)
            } else {
                let allowed = if landing {3} else {plan.target_conns};
                self.parallel.target(now, stats.bytes, self.active.len(), allowed.min(self.conn_limit).min(5), 3)
            };
            let reserve = first_missing < plan.window_end && pinned.is_none();
            let cap = if urgent || reserve { desired } else { self.conn_limit };
            while self.active.len() + usize::from(reserve) > cap {
                let Some(furthest_id) = self.furthest_active(plan.playhead, pinned) else {
                    break;
                };
                self.cancel_request(furthest_id, "preempt", owners);
            }

            let throttle_ready = (!scrubbing || urgent) && self.throttle_until.is_none_or(|u| now >= u)
                && shared.meter.cooldown(now).is_none();
            if throttle_ready {
                self.throttle_until = None;
                let max_ahead_end = (plan.playhead / BLOCK * BLOCK)
                    .saturating_add(ahead)
                    .max(plan.playhead.saturating_add(1));
                let max_ahead_end = crate::range_plan::gap_limit(first_block * BLOCK, max_ahead_end);
                let max_ahead_end = if urgent {
                    front.recovery_end(first_block * BLOCK, max_ahead_end)
                } else { max_ahead_end };
                let cooling = reserve && self.retry_after.get(&first_block)
                    .is_some_and(|(until, _)| *until > now);
                let length = if adaptive {front.length} else {SEGMENT};
                while self.active.len() + usize::from(cooling) < desired {
                    let nearest = |from| find_nearest_segment(
                        store, owners, &self.retry_after, from, plan.window_end, plan.end_limit,
                        max_ahead_end, length, now,
                    );
                    let Some((req_start, req_len, blocks)) = nearest(plan.playhead) else { break };
                    let req_id = self.next_req_id;
                    self.next_req_id += 1;
                    for &b in &blocks {
                        debug_assert!(!owners.contains_key(&b));
                        owners.insert(b, req_id);
                    }
                    let req_state = Arc::new(ActiveRequest {
                        id: req_id,
                        start: req_start,
                        len: req_len,
                        blocks,
                        started_at: Instant::now(),
                        first_byte_ms: AtomicU64::new(u64::MAX),
                        last_byte_ms: AtomicU64::new(u64::MAX),
                        bytes: AtomicU64::new(0),
                        status: std::sync::atomic::AtomicU16::new(0),
                        token: tokio_util::sync::CancellationToken::new(),
                        cancel_reason: Mutex::new(None),
                    });
                    self.active.insert(req_id, req_state.clone());
                    let active_at_send = self.active.len();
                    to_spawn.push((req_state, active_at_send, policy, limits.locked));
                }
            }
        }

        for (req_state, active_at_send, policy, locked) in to_spawn {
            let client = self.client.clone();
            let url = source.to_owned();
            let validator = validator.to_owned();
            let shared = shared.clone();
            let done_tx = self.done_tx.clone();
            rt.spawn(async move {
                run_segment_request(
                    client,
                    url,
                    validator,
                    size,
                    req_state,
                    active_at_send,
                    policy, locked,
                    shared,
                    done_tx,
                )
                .await;
            });
        }

        let mut wait = if self.active.is_empty() && self.retry_after.is_empty() {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(200)
        };
        if let Some(sw) = stall_wait {
            wait = wait.min(sw.max(Duration::from_millis(20)));
        }
        if let Some(u) = self.throttle_until {
            if u > now {
                wait = wait.min(u - now);
            }
        }
        for &(until, _) in self.retry_after.values() {
            if until > now {
                wait = wait.min(until - now);
            }
        }
        if self.conn_limit < self.conn_cap {
            if let Some(t) = self.last_throttle_at {
                let rec = THROTTLE_RECOVERY.saturating_sub(now.duration_since(t));
                if !rec.is_zero() {
                    wait = wait.min(rec);
                }
            }
        }
        wait
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_segment_request(
    client: reqwest::Client,
    url: String,
    validator: String,
    size: u64,
    req_state: Arc<ActiveRequest>,
    active_at_send: usize,
    policy: crate::range_plan::Policy, locked: bool,
    shared: Arc<Shared>,
    done_tx: crossbeam_channel::Sender<RequestOutcome>,
) {
    let _active_meter = shared.meter.begin();
    let mut log_guard = RequestLogGuard {
        drive: std::env::var_os("VALOR_DRIVE_TRACE").is_some() && crate::remote_zip::drive::file_id(&url).is_some(),
        req: req_state.clone(),
        end_reason: "stopped",
    };
    let stop = req_state.token.clone();
    let outcome = tokio::select! {
        biased;
        _ = stop.cancelled() => {
            let reason = req_state.cancel_reason.lock().unwrap_or("stopped");
            log_guard.end_reason = reason;
            OutcomeKind::Cancelled
        }
        res = async {
            if policy == crate::range_plan::Policy::YtDlp {
                let mut pos = req_state.start;
                let end = pos + req_state.len - 1;
                match crate::ytdlp::download(&url, &validator, pos, end, size, |chunk| {
                    write_segment(&shared, &req_state, pos, chunk)?;
                    pos += chunk.len() as u64;
                    Ok(())
                }).await {
                    Ok(result) => return result,
                    Err(error) => {
                        eprintln!("yt-dlp direct request {} at {} failed: {error}, locked={locked}", req_state.id, pos);
                        if locked {
                            shared.state.lock().failed = true;
                        } else {
                            shared.meter.3.store(true, Ordering::Release);
                        }
                        return Err(("yt-dlp", OutcomeKind::Failed { requeue_immediate: !locked }));
                    }
                }
            }
            fetch_segment(&client, &url, &validator, size, &req_state, active_at_send, &shared).await
        } => {
            match res {
                Ok(()) => {
                    log_guard.end_reason = "complete";
                    OutcomeKind::Completed
                }
                Err((reason, kind)) => {
                    log_guard.end_reason = reason;
                    kind
                }
            }
        }
    };
    let bytes = req_state.bytes.load(Ordering::Acquire);
    let _ = done_tx.send(RequestOutcome {
        id: req_state.id,
        blocks: req_state.blocks.clone(),
        bytes,
        kind: outcome,
    });
    let _guard = shared.state.lock();
    shared.wake.notify_all();
}

async fn fetch_segment(
    client: &reqwest::Client,
    url: &str,
    validator: &str,
    size: u64,
    req_state: &ActiveRequest,
    active_at_send: usize,
    shared: &Arc<Shared>,
) -> Result<(), (&'static str, OutcomeKind)> {
    let end = req_state.start + req_state.len - 1;
    let range = format!("bytes={}-{end}", req_state.start);
    let mut req = client
        .get(url)
        .header("Accept-Encoding", "identity")
        .header("Range", &range);
    req = apply_reqwest_headers(req, url, url);
    if !validator.is_empty() && !validator.starts_with("W/") {
        req = req.header("If-Range", validator);
    }
    let hedge = || {
        if size < 8 * SEGMENT || active_at_send != 1
            || shared.meter.active() != 1 || shared.meter.cooldown(Instant::now()).is_some()
            || !shared.meter.hedge() { return None; }
        Some(shared.meter.begin())
    };
    let mut started = match tokio::time::timeout(Duration::from_secs(15), crate::range_plan::start(req, hedge)).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => {
            return Err((
                "connect_error",
                OutcomeKind::Failed {
                    requeue_immediate: false,
                },
            ));
        }
        Err(_) => {
            return Err((
                "timeout",
                OutcomeKind::Failed {
                    requeue_immediate: false,
                },
            ));
        }
    };
    let mut response = started.response;
    let status = response.status().as_u16();
    req_state.status.store(status, Ordering::Release);
    if status == 401 {
        return Err(("unavailable", OutcomeKind::Unavailable("VAL-102")));
    }
    if matches!(status, 404 | 410) {
        return Err(("unavailable", OutcomeKind::Unavailable("VAL-104")));
    }
    let html = status == 200 && response.headers().get("content-type")
        .and_then(|v| v.to_str().ok()).is_some_and(|ct| ct.to_ascii_lowercase().starts_with("text/html"));
    if status == 403 || html {
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
            .map(|secs| Duration::from_secs(secs.min(60)));
        let ct = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let mut snippet = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            while snippet.len() < 4096 {
                match response.chunk().await {
                    Ok(Some(c)) => {
                        let take = (4096 - snippet.len()).min(c.len());
                        snippet.extend_from_slice(&c[..take]);
                    }
                    _ => break,
                }
            }
        })
        .await;
        let body = String::from_utf8_lossy(&snippet);
        if hotlink_denied(&body) {
            return Err(("hotlink", OutcomeKind::Unavailable("VAL-116")));
        }
        let rate_limited = retry_after.is_some() || is_rate_limited_body(&ct, &body);
        if html {
            return Err(("html", OutcomeKind::Unavailable(if rate_limited { "VAL-115" } else { "VAL-102" })));
        }
        return Err((
            "forbidden",
            OutcomeKind::Forbidden {
                active_at_send,
                retry_after,
                rate_limited,
            },
        ));
    }
    if matches!(status, 429 | 503) {
        let reason = match status {
            429 => "http_429",
            _ => "http_503",
        };
        let retry_after = crate::range_plan::retry_after(&response);
        shared.meter.defer_until(Instant::now() + retry_after.unwrap_or(Duration::from_millis(500)));
        return Err((reason, OutcomeKind::Throttled { active_at_send, retry_after }));
    }
    if status != 206 {
        return Err((
            "http_status",
            OutcomeKind::Failed {
                requeue_immediate: false,
            },
        ));
    }
    let content_range = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok());
    let cr_total = content_range.and_then(|v| parse_content_range_size(v, req_state.start));
    let etag = response.headers().get("etag").and_then(|v| v.to_str().ok());
    let etag_ok = validator.is_empty() || etag.is_none_or(|e| e == validator);
    if cr_total != Some(size) || !etag_ok {
        return Err((
            "invalid_range",
            OutcomeKind::Failed {
                requeue_immediate: false,
            },
        ));
    }
    let mut pos = req_state.start;
    let limit = req_state.start + req_state.len;
    while pos < limit {
        if shared.stopped.load(Ordering::Acquire) {
            return Err(("stopped", OutcomeKind::Cancelled));
        }
        let next;
        let chunk: &[u8] = if let Some(first) = started.first.as_ref() {
            first
        } else {
            next = match response.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => {
                let bytes = req_state.bytes.load(Ordering::Acquire);
                return Err((
                    "eof",
                    OutcomeKind::Failed {
                        requeue_immediate: bytes > 0,
                    },
                ));
            }
            Err(_) => {
                let bytes = req_state.bytes.load(Ordering::Acquire);
                return Err((
                    "read_error",
                    OutcomeKind::Failed {
                        requeue_immediate: bytes > 0,
                    },
                ));
            }
        };
            &next
        };
        let need = (limit - pos) as usize;
        let take = chunk.len().min(need);
        if take == 0 {
            continue;
        }
        write_segment(shared, req_state, pos, &chunk[..take])?;
        started.first = None;
        pos += take as u64;
    }
    Ok(())
}

fn write_segment(shared: &Shared, req_state: &ActiveRequest, pos: u64, chunk: &[u8])
    -> Result<(), (&'static str, OutcomeKind)> {
    let take = chunk.len();
    {
        let elapsed_ms = req_state
            .started_at
            .elapsed()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let _ = req_state.first_byte_ms.compare_exchange(
            u64::MAX,
            elapsed_ms,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        req_state.last_byte_ms.store(elapsed_ms, Ordering::Release);
        let write_res = {
            let mut s = shared.state.lock();
            let anchor = if s.ranges && s.resuming {
                s.store.as_ref().and_then(Store::median_block)
            } else {
                Some(s.offset / BLOCK)
            };
            let State {
                store,
                owners,
                frontier,
                ..
            } = &mut *s;
            match store.as_mut() {
                Some(store) => {
                    let r =
                        write_pool_span(store, pos, &chunk[..take], anchor, owners, req_state.id);
                    if r.is_ok() {
                        *frontier = store.next_gap(0);
                        shared.wake.notify_all();
                    }
                    r
                }
                None => Err(io::ErrorKind::Interrupted.into()),
            }
        };
        match write_res {
            Ok(n) => {
                if n > 0 {
                    shared.meter.record(n as usize);
                    req_state.bytes.fetch_add(n, Ordering::AcqRel);
                }

            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                let reason = req_state.cancel_reason.lock().unwrap_or("stopped");
                return Err((reason, OutcomeKind::Cancelled));
            }
            Err(_) => {
                return Err((
                    "write_gap",
                    OutcomeKind::Failed {
                        requeue_immediate: false,
                    },
                ));
            }
        }
    }
    Ok(())
}

fn run_range_pool(shared: &Arc<Shared>, url: &str, validator: &str, size: u64, limits: Limits) -> io::Result<()> {
    let mut pool = RangePool::new().ok_or(io::ErrorKind::Other)?;
    while !shared.stopped.load(Ordering::Acquire) {
        let target = shared
            .state
            .lock()
            .redirect
            .clone()
            .unwrap_or_else(|| url.to_owned());
        let wait_for = pool.tick(shared, &target, validator, size, limits);
        let mut s = shared.state.lock();
        if shared.stopped.load(Ordering::Acquire) {
            break;
        }
        if s.failed { break; }
        if !pool.done_rx.is_empty() {
            continue;
        }
        shared.wake.wait_for(&mut s, wait_for);
    }
    let mut s = shared.state.lock();
    pool.cancel_all("stopped", &mut s.owners);
    Ok(())
}

type Preview = (String, Instant, ureq::http::Response<ureq::Body>);
static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);

pub(crate) fn save_preview(url: String, response: ureq::http::Response<ureq::Body>, stop: tokio_util::sync::CancellationToken) {
    let Some(runtime) = direct_runtime() else { return };
    let mut slot = PREVIEW.lock();
    if stop.is_cancelled() { return; }
    let created = Instant::now();
    *slot = Some((url, created, response));
    runtime.spawn(async move {
        let _ = tokio::time::timeout(Duration::from_secs(300), stop.cancelled()).await;
        let mut slot = PREVIEW.lock();
        if slot.as_ref().is_some_and(|(_, time, _)| *time == created) { slot.take(); }
    });
}

fn download(shared: &Arc<Shared>, url: &str, dir: &Path, meta: &Path, limits: Limits, disk: bool) -> io::Result<()> {
    use ureq::ResponseExt;
    let agent = media_agent();
    let mut source = url.to_owned();
    let cold = disk && shared.state.lock().warm_manifest.is_none() && !is_gofile(url);
    let mut open = |at: u64, startup: bool| {
        let request = |target: &str, end: Option<u64>| {
            let range = match end {
                Some(e) => format!("bytes={at}-{e}"),
                None => format!("bytes={at}-"),
            };
            let config = agent
                .get(target)
                .config()
                .http_status_as_error(false)
                .save_redirect_history(true);
            let config = if cold && startup {
                config.timeout_per_read(Some(STALL_TIMEOUT))
            } else {
                config
            };
            let req = config.build()
                .header("Accept-Encoding", "identity")
                .header("Range", range);
            let result = apply_ureq_headers(req, url, target).call();
            if std::env::var_os("VALOR_DRIVE_TRACE").is_some() && crate::remote_zip::drive::file_id(url).is_some() {
                eprintln!("valor-drive {} startup start={at} end={end:?} status={}",
                    crate::disk_cache::drive_time_ms(), result.as_ref().map_or(0, |r| r.status().as_u16()));
            }
            result
        };
        let reject = |code| {
            let mut state = shared.state.lock();
            if state.refresh_at.is_some() || state.store.is_none() || matches!(code, "VAL-115" | "VAL-116") {
                state.issue = Some(code);
            }
            io::Error::from(io::ErrorKind::Unsupported)
        };
        let started = Instant::now();
        let mut delays = [400, 800, 1600, 3000, 4000].into_iter();
        let mut response = loop {
            let req_end = startup.then_some(if cold && at == 0 { STARTUP_BYTES as u64 - 1 } else { at });
            match request(&source, req_end) {
                Ok(r) if r.status().as_u16() == 401 => return Err(reject("VAL-102")),
                Ok(mut r) if r.status().as_u16() == 403 => {
                    let ct = media_type(&r);
                    let code = forbidden_issue(&ct, &mut r);
                    return Err(reject(code));
                }
                Ok(r) if matches!(r.status().as_u16(), 404 | 410) => return Err(reject("VAL-104")),
                Ok(r) if r.status().as_u16() == 429 => return Err(reject("VAL-115")),
                Ok(r) if matches!(r.status().as_u16(), 400..=407 | 409..=499) =>
                    return Err(io::ErrorKind::Unsupported.into()),
                Ok(r) if r.status().as_u16() < 400 => break r,
                Err(ureq::Error::StatusCode(401 | 403)) => return Err(reject("VAL-102")),
                Err(ureq::Error::StatusCode(404 | 410)) => return Err(reject("VAL-104")),
                Err(ureq::Error::StatusCode(429)) => return Err(reject("VAL-115")),
                Err(ureq::Error::StatusCode(400..=407 | 409..=499)) =>
                    return Err(io::ErrorKind::Unsupported.into()),
                Ok(_) | Err(_) if startup && started.elapsed() < Duration::from_secs(15) => {
                    let Some(ms) = delays.next() else {
                        return Err(io::ErrorKind::ConnectionAborted.into());
                    };
                    let deadline = Instant::now() + Duration::from_millis(ms);
                    let mut state = shared.state.lock();
                    while Instant::now() < deadline {
                        if shared.stopped.load(Ordering::Acquire) {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        shared.wake.wait_until(&mut state, deadline);
                    }
                }
                Ok(_) | Err(_) => return Err(io::ErrorKind::ConnectionAborted.into()),
            }
        };
        if matches!(media_type(&response).as_str(), "text/html" | "application/xhtml+xml") {
            if crate::remote_zip::drive::file_id(url).is_some()
                && forbidden_issue("text/html", &mut response) == "VAL-115" {
                return Err(reject("VAL-115"));
            }
            let history = response.get_redirect_history().unwrap_or_default();
            (source, response) = resolve_page(history, |target| request(target, Some(at))).map_err(reject)?;
            shared.state.lock().redirect = Some(source.clone());
        }
        if !disk {
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok(response)
    };
    let (warm, initial_at) = {
        let s = shared.state.lock();
        let warm = s.warm_manifest.clone();
        let at = if let (Some(m), Some(store)) = (&warm, &s.store) {
            store.initial_request(s.offset, m.size, m.ranges)
        } else {
            0
        };
        (warm, at)
    };

    let refresh_at = shared.state.lock().refresh_at;
    if let (Some(at), Some(m)) = (refresh_at, warm.as_ref()) {
        // Never substitute a byte-zero preview or a new URL-keyed store on rotation.
        if at >= m.size {
            heartbeat_until_stopped(shared);
            return Ok(());
        }
        let response = open(at, true)?;
        let header = |name: &str| response.headers().get(name)
            .and_then(|v| v.to_str().ok()).unwrap_or_default();
        if response.status().as_u16() != 206 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if parse_content_range_size(header("content-range"), at) != Some(m.size)
            || !matches!(header("content-encoding"), "" | "identity")
            || (!m.etag.is_empty() && header("etag") != m.etag)
            || (m.etag.is_empty() && !m.last_modified.is_empty()
                && header("last-modified") != m.last_modified)
        {
            shared.state.lock().issue = Some("VAL-122");
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Without a strong validator, compare a cached sample before joining streams.
        if m.etag.is_empty() || m.etag.starts_with("W/") {
            let (start, expected) = {
                let s = shared.state.lock();
                let store = s.store.as_ref().ok_or(io::ErrorKind::Interrupted)?;
                let (&index, &length) = store.sizes.range(..=at.saturating_sub(1)/BLOCK).next_back()
                    .or_else(|| store.sizes.first_key_value()).ok_or(io::ErrorKind::InvalidData)?;
                let n = length.min(256);
                let start = index * BLOCK + length - n;
                let mut expected = vec![0; n as usize];
                if n == 0 || store.read(start, &mut expected)? != expected.len() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                (start, expected)
            };
            let range = format!("bytes={start}-{}", start + expected.len() as u64 - 1);
            let req = agent.get(url).header("Accept-Encoding", "identity").header("Range", &range);
            let mut sample = apply_ureq_headers(req, url, url).call().map_err(io::Error::other)?;
            if sample.status().as_u16() != 206 || sample.headers().get("content-range")
                .and_then(|v| v.to_str().ok()).and_then(|v| parse_content_range_size(v,start)) != Some(m.size) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut bytes = vec![0; expected.len()];
            sample.body_mut().as_reader().read_exact(&mut bytes)?;
            if bytes != expected {
                shared.state.lock().issue = Some("VAL-122");
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        let mut s = shared.state.lock();
        s.warm_manifest = None;
        s.ranges = true;
        if let Some(store) = &mut s.store { store.sequential = false; }
        if response.get_uri().to_string() != url { s.redirect = Some(response.get_uri().to_string()); }
        drop(s);
        drop(response);
        shared.wake.notify_all();
        return run_range_pool(shared, url, &m.etag, m.size, limits);
    }

    let preview = shared.preview.lock().take().or_else(|| {
        let mut slot = PREVIEW.lock();
        if disk && slot.as_ref().is_some_and(|(key, time, _)| key == url && time.elapsed() < Duration::from_secs(300)) {
            slot.take().map(|(_, _, response)| response)
        } else { None }
    });
    let mut from_preview = preview.is_some();
    if !from_preview && disk && !is_gofile(url) && initial_at == 0 {
        if let Some(seed) = take_direct_seed(url) {
            let key = cache_key(url, seed.size, &seed.etag, &seed.last_modified);
            let manifest = Manifest {
                size: seed.size,
                ranges: true,
                key: key.clone(),
                etag: seed.etag.clone(),
                last_modified: seed.last_modified,
            };
            let matched_warm = warm.as_ref().is_some_and(|w| w == &manifest);
            if matched_warm {
                let mut s = shared.state.lock();
                if seed.final_url != url {
                    s.redirect = Some(seed.final_url);
                }
                if let Some(store) = s.store.as_mut() {
                    if store.next_gap(0) == 0
                        && write_span_to_store(store, 0, &seed.prefix, Some(0)).is_ok()
                    {
                        shared.meter.record(seed.prefix.len());
                        s.frontier = store.next_gap(0);
                    }
                }
                s.warm_manifest = None;
                s.handshake_failed = false;
                s.issue = None;
                shared.wake.notify_all();
                drop(s);
                return run_range_pool(shared, url, &seed.etag, seed.size, limits);
            } else {
                if warm.is_some() {
                    let old = shared.state.lock().store.take();
                    drop(old);
                }
                let mut store = Store::open_media(dir.to_path_buf(), key, limits, seed.size)?;
                if write_span_to_store(&mut store, 0, &seed.prefix, Some(0)).is_ok() {
                    shared.meter.record(seed.prefix.len());
                }
                store.meta_path = Some(meta.to_path_buf());
                if let Err(error) = manifest.save(meta) {
                    eprintln!("Could not save streaming cache manifest: {error}");
                }
                start_cleanup();
                let mut s = shared.state.lock();
                if shared.stopped.load(Ordering::Acquire) {
                    return Ok(());
                }
                if seed.final_url != url {
                    s.redirect = Some(seed.final_url);
                }
                s.size = seed.size;
                s.ranges = true;
                s.frontier = store.next_gap(0);
                s.store = Some(store);
                s.warm_manifest = None;
                s.handshake_failed = false;
                s.issue = None;
                shared.wake.notify_all();
                drop(s);
                return run_range_pool(shared, url, &seed.etag, seed.size, limits);
            }
        }
    }

    let (mut response, mut at, mut size, mut ranges, mut validator) =
        if let Some(response) = preview {
            (response, 0, 0, false, String::new())
        } else if let Some(m) = warm.as_ref().filter(|m| m.ranges && initial_at >= m.size) {
            let head_req = agent.head(url).header("Accept-Encoding", "identity");
            if let Ok(head) = apply_ureq_headers(head_req, url, url).call() {
                let h = |name: &str| {
                    head.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default()
                };
                let remote_len = h("content-length").parse::<u64>().ok().filter(|&n| n > 0);
                let remote_etag = h("etag");
                let remote_lm = h("last-modified");
                let same = remote_len.is_none_or(|n| n == m.size)
                    && (m.etag.is_empty() || remote_etag == m.etag)
                    && (m.last_modified.is_empty() || remote_lm == m.last_modified);
                if same {
                    let mut s = shared.state.lock();
                    s.warm_manifest = None;
                    s.handshake_failed = false;
                    s.issue = None;
                    shared.wake.notify_all();
                    drop(s);
                    return run_range_pool(shared, url, &m.etag, m.size, limits);
                } else {
                    let resp = open(0, true)?;
                    (resp, 0, 0, false, String::new())
                }
            } else {
                shared.state.lock().warm_manifest = None;
                heartbeat_until_stopped(shared);
                return Ok(());
            }
        } else {
            let resp = open(initial_at, true)?;
            (resp, initial_at, 0, false, String::new())
        };

    let final_url = if from_preview {
        response.extensions().get::<reqwest::Url>().map(ToString::to_string)
    } else {
        Some(response.get_uri().to_string())
    };
    if let Some(target) = final_url.filter(|target| target != url) {
        if response.status().as_u16() == 200 && !shared.queued.load(Ordering::Acquire) {
            // A redirect can drop Range even when the final media endpoint supports it.
            let end = if cold && initial_at == 0 { STARTUP_BYTES as u64 - 1 } else { initial_at };
            let range = format!("bytes={initial_at}-{end}");
            let probe_req = agent.get(&target).header("Accept-Encoding", "identity").header("Range", range);
            match apply_ureq_headers(probe_req, url, &target).call() {
                Ok(probe) if probe.status().as_u16() == 206 && probe.headers().get("content-range")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| parse_content_range_size(value, initial_at)).is_some() => {
                    tracing::info!(offset = initial_at, "Resolved media endpoint accepted resume range");
                    response = probe;
                    at = initial_at;
                    from_preview = false;
                }
                Err(cause) => tracing::debug!(offset = initial_at, error_kind = ?std::mem::discriminant(&cause), "Resolved media range probe failed"),
                _ => {}
            }
        }
        if response.status().as_u16() == 206 {
            shared.state.lock().redirect = Some(target);
        }
    }
    if size == 0 {
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
        };
        let kind = header("content-type").to_ascii_lowercase();
        if kind.contains("mpegurl")
            || kind.contains("dash+xml")
            || kind.starts_with("text/")
            || !matches!(header("content-encoding"), "" | "identity")
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        ranges = response.status().as_u16() == 206;
        if !ranges && response.status().as_u16() != 200 {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let parsed_at = if ranges { at } else { 0 };
        size = if ranges {
            parse_content_range_size(header("content-range"), parsed_at)
        } else {
            header("content-length").parse::<u64>().ok().filter(|&n| n > 0)
        }
        .ok_or(io::ErrorKind::Unsupported)?;
        at = parsed_at;
        let etag = header("etag").to_owned();
        let last_modified = header("last-modified").to_owned();
        let key = cache_key(url, size, &etag, &last_modified);
        let manifest = Manifest {
            size,
            ranges,
            key: key.clone(),
            etag: etag.clone(),
            last_modified,
        };
        validator = etag;
        if shared.stopped.load(Ordering::Acquire) {
            return Ok(());
        }

        let matched_warm = warm.as_ref().is_some_and(|w| w == &manifest);
        if matched_warm {
            let mut s = shared.state.lock();
            s.warm_manifest = None;
            s.handshake_failed = false;
            s.issue = None;
            shared.wake.notify_all();
        } else {
            if warm.is_some() {
                let old = shared.state.lock().store.take();
                drop(old);
            }
            let mut store = Store::open_media(dir.to_path_buf(), key, limits, size)?;
            let prefix = size.min(STARTUP_BYTES as u64);
            if from_preview && ranges && store.next_gap(0) == 0 {
                let buffered = response.extensions().get::<Arc<std::sync::atomic::AtomicUsize>>()
                    .map_or(0, |n| n.load(Ordering::Acquire));
                let target = buffered.clamp(STARTUP_BYTES.max(65536), 1024 * 1024);
                let mut bytes = vec![0; size.min(target as u64) as usize];
                let mut reader = response.body_mut().as_reader();
                let mut used = 0;
                while used < bytes.len() {
                    match reader.read(&mut bytes[used..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => used += n,
                    }
                }
                if used > 0 {
                    write_span_to_store(&mut store, 0, &bytes[..used], Some(0))?;
                    shared.meter.record(used);
                }
            } else if cold && ranges && at == 0 && store.next_gap(0) == 0
                && header("content-range") == format!("bytes 0-{}/{size}", prefix - 1)
                && header("content-length").parse::<u64>().ok() == Some(prefix)
            {
                let mut bytes = vec![0; prefix as usize];
                if response.body_mut().as_reader().read_exact(&mut bytes).is_ok() {
                    write_span_to_store(&mut store, 0, &bytes, Some(0))?;
                    shared.meter.record(bytes.len());
                }
            }
            store.meta_path = Some(meta.to_path_buf());
            if let Err(error) = manifest.save(meta) {
                eprintln!("Could not save streaming cache manifest: {error}");
            }
            start_cleanup();
            let mut s = shared.state.lock();
            if shared.stopped.load(Ordering::Acquire) {
                return Ok(());
            }
            s.size = size;
            s.ranges = ranges;
            s.frontier = store.next_gap(0);
            s.store = Some(store);
            s.warm_manifest = None;
            s.handshake_failed = false;
            s.issue = None;
            shared.wake.notify_all();
        }
    }

    if ranges {
        drop(response);
        return run_range_pool(shared, url, &validator, size, limits);
    }

    if let Some(store) = shared.state.lock().store.as_mut() {
        store.sequential = true;
    }
    let mut buf = vec![0; 128 * 1024];
    let mut connected = true;
    let max_failures: u32 = 3;
    let mut failures: u32 = 0;
    let mut retry_at: Option<Instant> = None;
    let mut pacer = sequential::Pacer::default();
    let mut replay_budget = 8 * 1024 * 1024u64;
    let mut reader = response.body_mut().as_reader();
    while !shared.stopped.load(Ordering::Acquire) {
        let mut s = shared.state.lock();
        if s.resuming && s.resume_deadline.is_some_and(|t| Instant::now() >= t) {
            s.resuming = false;
            s.resume_deadline = None;
        }
        let offset = s.offset;
        let paused = s.paused;
        let bitrate = if s.duration_secs > 0. {
            size as f64 / s.duration_secs
        } else {
            FALLBACK_BITRATE_BPS
        };
        let limits = shared.requested_limits.lock().unwrap_or(limits);
        if let Some(store) = s.store.as_mut().filter(|store| store.limits != limits) {
            store.resize(limits, offset / BLOCK)?;
            let gap = store.next_gap(offset);
            if gap < at {
                connected = false;
                s.frontier = gap;
            }
        }
        let resume_start = s.resume_start;
        let Some(store) = s.store.as_mut() else { break };
        if store.heartbeat.elapsed() > Duration::from_secs(10) {
            store.touch();
        }
        if let Some(deadline) = retry_at {
            let now = Instant::now();
            if now < deadline {
                let wait = (deadline - now).min(Duration::from_millis(250));
                shared.wake.wait_for(&mut s, wait);
                continue;
            }
            retry_at = None;
        }
        let anchor = if store.is_cached_byte(offset) {
            offset
        } else {
            resume_start.filter(|&r| store.is_cached_byte(r)).unwrap_or(offset)
        };
        let gap = store.next_gap(anchor);
        let capacity = store.forward_limit(limits.ahead);
        let forward_end = anchor.saturating_add(capacity).min(size);
        let discard_until = if connected {
            if store.is_cached_byte(at) {
                Some(store.next_gap(at))
            } else {
                store.discard_until(at, anchor)
            }
        } else {
            None
        };
        let discarding = discard_until.is_some();
        if !discarding && (gap >= forward_end || (shared.scrubbing.load(Ordering::Acquire) && gap > anchor)) {
            shared.wake.wait_for(&mut s, Duration::from_millis(250));
            continue;
        }
        let now = Instant::now();
        let rate = if shared.queued.load(Ordering::Acquire) {
            Some(1024.)
        } else if discarding {
            None
        } else {
            pacer.rate(now, anchor, gap.saturating_sub(anchor), capacity, bitrate, paused)
                .filter(|_| at >= gap)
        };
        if rate.is_some() {
            if let Some(wait) = pacer.wait(now) {
                shared.wake.wait_for(&mut s, wait.min(Duration::from_millis(125)));
                continue;
            }
        }
        if !discarding && at > gap {
            connected = false;
        }
        let write_at = if connected { at } else { gap };
        drop(s);
        if !connected {
            if shared.queued.load(Ordering::Acquire) {
                tracing::warn!(offset = at, "Queued sequential connection closed before playback");
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            match open(write_at, false) {
                Ok(resp) => {
                    let header = |name: &str| resp.headers().get(name)?.to_str().ok();
                    let status = resp.status().as_u16();
                    let valid = match status {
                        206 => header("content-range").and_then(|v| parse_content_range_size(v, write_at)) == Some(size),
                        200 => header("content-length").and_then(|v| v.parse::<u64>().ok()) == Some(size),
                        _ => false,
                    };
                    if !valid || (!validator.is_empty() && header("etag") != Some(validator.as_str()))
                        || header("content-encoding").is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
                        || (status == 200 && write_at > replay_budget)
                    {
                        shared.state.lock().issue = Some("VAL-121");
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    at = if status == 206 { write_at } else {
                        replay_budget -= write_at;
                        0
                    };
                    response = resp;
                    reader = response.body_mut().as_reader();
                    connected = true;
                }
                Err(error) if shared.state.lock().issue.is_some() => return Err(error),
                Err(_) => {
                    connected = false;
                    failures = failures.saturating_add(1);
                    if failures >= max_failures {
                        return Err(io::ErrorKind::ConnectionAborted.into());
                    }
                    let delay_ms = (250u64 << failures.min(4)).min(4000);
                    retry_at = Some(Instant::now() + Duration::from_millis(delay_ms));
                    let mut s = shared.state.lock();
                    if let Some(store) = s.store.as_mut() {
                        if store.heartbeat.elapsed() > Duration::from_secs(10) {
                            store.touch();
                        }
                    }
                    shared.wake.wait_for(&mut s, Duration::from_millis(delay_ms.min(250)));
                    continue;
                }
            }
        }
        let mut len = (BLOCK - at % BLOCK).min(size - at).min(buf.len() as u64);
        if let Some(until) = discard_until {
            len = len.min(until.saturating_sub(at));
        } else {
            len = len.min(forward_end.saturating_sub(at));
        }
        if let Some(r) = rate {
            len = len.min((r / 8.).ceil() as u64);
        }
        if len == 0 {
            connected = false;
            failures = failures.saturating_add(1);
            if failures >= max_failures {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            continue;
        }
        let read_start = Instant::now();
        let n = match reader.read(&mut buf[..len as usize]) {
            Ok(0) => {
                connected = false;
                failures = failures.saturating_add(1);
                if failures >= max_failures {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let delay_ms = (250u64 << failures.min(4)).min(4000);
                retry_at = Some(Instant::now() + Duration::from_millis(delay_ms));
                let mut s = shared.state.lock();
                shared.wake.wait_for(&mut s, Duration::from_millis(delay_ms.min(250)));
                continue;
            }
            Ok(n) => n,
            Err(_) => {
                connected = false;
                failures = failures.saturating_add(1);
                if failures >= max_failures {
                    return Err(io::ErrorKind::ConnectionReset.into());
                }
                let delay_ms = (250u64 << failures.min(4)).min(4000);
                retry_at = Some(Instant::now() + Duration::from_millis(delay_ms));
                let mut s = shared.state.lock();
                if let Some(store) = s.store.as_mut() {
                    if store.heartbeat.elapsed() > Duration::from_secs(10) {
                        store.touch();
                    }
                }
                shared.wake.wait_for(&mut s, Duration::from_millis(delay_ms.min(250)));
                continue;
            }
        };
        pacer.consumed(read_start, n, rate);
        shared.meter.record(n);
        if discarding || at + n as u64 > gap { failures = 0; }
        if discarding {
            at += n as u64;
            continue;
        }
        let mut s = shared.state.lock();
        let reader = s.offset / BLOCK;
        let Some(store) = s.store.as_mut() else { break };
        write_span_to_store(store, at, &buf[..n], Some(reader))?;
        at += n as u64;
        s.frontier = s.frontier.max(at);
        shared.wake.notify_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn limits(slots: usize) -> Limits {
        Limits {
            slots,
            ..NetworkCache::default().into()
        }
    }

    #[test]
    fn pgs_window_measures_padding_without_counting_caption_height() {
        let mut packet = [
            0x16, 0, 19, 7, 128, 4, 56, 16, 0, 0, 128, 0, 0, 1, 0, 0, 0, 0,
            3, 85, 3, 141, 0x17, 0, 10, 1, 0, 3, 85, 3, 141, 0, 211, 0, 39,
        ];
        assert_eq!(pgs_bottom_margin(&packet), Some(1222));
        assert_eq!(pgs_bottom_margin(&packet[..34]), None);
        packet[30] -= 48;
        packet[21] -= 48;
        packet[34] += 48;
        assert_eq!(pgs_bottom_margin(&packet), Some(1222));
        packet[29] = 0;
        assert_eq!(pgs_bottom_margin(&packet), None);
    }

    #[test]
    fn range_pool_never_disables_permanently_and_recovers_limit_after_30s() {
        let mut pool = RangePool::new().unwrap();
        let now = Instant::now();
        assert_eq!(pool.conn_limit, MAX_POOL_CONNS);
        pool.record_throttle(3, now);
        assert_eq!(pool.conn_limit, 2);
        pool.record_throttle(2, now + Duration::from_secs(1));
        assert_eq!(pool.conn_limit, 1);
        pool.record_throttle(1, now + Duration::from_secs(2));
        assert_eq!(pool.conn_limit, 1);
        pool.maybe_recover_limit(now + Duration::from_secs(33));
        assert_eq!(pool.conn_limit, 1);
        pool.success_since_throttle = true;
        pool.maybe_recover_limit(now + Duration::from_secs(33));
        assert_eq!(pool.conn_limit, 2);
    }

    #[test]
    fn write_span_to_store_crosses_block_boundaries_without_dropping_bytes() {
        let _guard = shared_root_lock();
        let dir = std::env::temp_dir().join(format!("valor-span-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut store = Store::open(dir.clone(), "span-".into(), limits(4)).unwrap();
        let start = BLOCK - 6;
        let payload = b"0123456789ab";
        let prefix = vec![b'x'; (BLOCK - 6) as usize];
        store.append_near(0, &prefix, Some(0), |_| false).unwrap();
        store.append_near(start, b"0123", Some(0), |_| false).unwrap();
        let written = write_span_to_store(&mut store, start, payload, Some(0)).unwrap();
        assert_eq!(written, 8);
        let mut out = vec![0u8; payload.len()];
        let read = store.read(start, &mut out[..6]).unwrap();
        assert_eq!(read, 6);
        let read2 = store.read(BLOCK, &mut out[6..]).unwrap();
        assert_eq!(read2, 6);
        assert_eq!(&out, payload);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_pool_span_rejects_write_gap_and_never_evicts_owned_block() {
        let dir = test_dir();
        let mut store = Store::open(dir.clone(), "gap-".into(), limits(3)).unwrap();
        let mut owners = BTreeMap::new();
        owners.insert(0, 1);
        owners.insert(1, 2);
        owners.insert(2, 3);
        store.append_near(0, b"aaaa", Some(2), |k| owners.contains_key(&k)).unwrap();
        store.append_near(BLOCK, b"bbbb", Some(2), |k| owners.contains_key(&k)).unwrap();
        store.append_near(2 * BLOCK, b"cccc", Some(2), |k| owners.contains_key(&k)).unwrap();
        let err = store.append_near(3 * BLOCK, b"dddd", Some(3), |k| owners.contains_key(&k)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::StorageFull);
        owners.remove(&0);
        owners.insert(3, 4);
        store.append_near(3 * BLOCK, b"dddd", Some(3), |k| owners.contains_key(&k)).unwrap();
        assert!(!store.sizes.contains_key(&0));
        assert!(store.sizes.contains_key(&1) && store.sizes.contains_key(&2));
        owners.insert(0, 5);
        let gap_err = write_pool_span(&mut store, 1024, b"oops", Some(0), &owners, 5).unwrap_err();
        assert_eq!(gap_err.kind(), io::ErrorKind::InvalidData);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nearest_segment_assigns_8mib_without_striping_and_single_owner() {
        let dir = test_dir();
        let mut store = Store::open(dir.clone(), "seg-".into(), limits(16)).unwrap();
        let mut owners = BTreeMap::new();
        let retry = BTreeMap::new();
        let now = Instant::now();
        let size = 6 * SEGMENT;
        let count = SEGMENT / BLOCK;
        for i in 0..3 {
            let offset = if i == 2 { 1024 } else { 0 };
            store.sizes.insert(i * count, offset);
            let (start, len, blocks) = find_nearest_segment(
                &store, &owners, &retry, 0, size, size, size, SEGMENT, now,
            ).unwrap();
            assert_eq!((start, len), (i * SEGMENT + offset, SEGMENT - offset));
            assert_eq!(blocks, (i * count..(i + 1) * count).collect::<Vec<_>>());
            for block in blocks {
                assert!(owners.insert(block, i).is_none());
            }
        }
        owners.clear();
        store.sizes.insert(0, 4096);
        assert!(find_nearest_segment(&store, &owners, &retry, 0, 4096, size, size, SEGMENT, now).is_none());
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stalled_links_do_not_fan_out_and_sixty_seconds_keeps_filling() {
        let size = 120 * BLOCK;
        let stalled = compute_window_plan(
            0,
            size,
            120.,
            None,
            size,
            BufferSample { contiguous_bytes: 0, speed_bps: 0., warmup_elapsed: true },
        );
        assert_eq!(stalled.target_conns, 2);
        let boundary = compute_window_plan(
            0,
            size,
            120.,
            None,
            size,
            BufferSample { contiguous_bytes: 60 * BLOCK, speed_bps: 0., warmup_elapsed: true },
        );
        assert!(boundary.window_end > 60 * BLOCK);
    }

    #[test]
    fn speculative_page_never_replaces_the_only_playhead_page() {
        let dir = test_dir();
        let limits = Limits { slots: 1, ahead: BLOCK, ..limits(1) };
        let mut cache = PageCache::open_in(dir.clone(), meta_path(&dir, "head"),
            "abc-".into(), 3 * BLOCK, "v1", BLOCK, limits).unwrap();
        let data = vec![1; BLOCK as usize];
        cache.write(0, &data, BLOCK - 1);
        cache.write(2 * BLOCK, &data, BLOCK - 1);
        assert_eq!(cache.offsets(), vec![0]);
        cache.write(BLOCK, &data, BLOCK);
        assert_eq!(cache.offsets(), vec![BLOCK]);
        drop(cache);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn retry_history_survives_expiry_and_clears_on_progress() {
        let shared = Arc::new(Shared::default());
        let mut pool = RangePool::new().unwrap();
        let now = Instant::now();
        for id in 1..=3 {
            let at = now - Duration::from_secs(4 - id);
            pool.active.insert(id, Arc::new(ActiveRequest {
                id, start: 0, len: BLOCK, blocks: vec![0], started_at: at,
                first_byte_ms: AtomicU64::new(u64::MAX),
                last_byte_ms: AtomicU64::new(u64::MAX),
                bytes: AtomicU64::new(0), status: Default::default(),
                token: Default::default(), cancel_reason: Mutex::new(None),
            }));
            pool.done_tx.send(RequestOutcome {
                id, blocks: vec![0], bytes: if id == 3 { BLOCK } else { 0 },
                kind: if id == 3 { OutcomeKind::Completed }
                    else { OutcomeKind::Failed { requeue_immediate: false } },
            }).unwrap();
            pool.drain_outcomes(&shared, at);
            if id < 3 {
                assert_eq!(pool.retry_after[&0], (at + Duration::from_millis(200 * id), id as u32));
                pool.tick(&shared, "", "", BLOCK, limits(2));
            }
        }
        assert!(pool.retry_after.is_empty());
    }

    #[test]
    fn adaptive_parallelism_retests_flat_links_and_respects_origin_caps() {
        let mut p = Parallelism::default();
        let t = Instant::now();
        let mut target = |secs, bytes, active, cap| {
            p.target(t + Duration::from_secs(secs), bytes, active, cap, 3)
        };
        assert_eq!(target(0, 0, 2, 2), 2);
        assert_eq!(target(2, 2000, 2, 5), 3);
        assert_eq!(target(4, 4050, 3, 5), 2);
        assert_eq!(target(6, 6050, 2, 5), 2);
        assert_eq!(target(10, 10050, 2, 5), 3);
        assert_eq!(target(12, 14050, 3, 5), 4);
        assert_eq!(target(14, 14050, 4, 5), 3);
        assert_eq!(target(16, 16050, 3, 2), 2);
        assert_eq!(target(17, 16500, 1, 1), 1);
    }

    #[test]
    fn full_forward_window_stops_then_grows_when_user_raises_limit() {
        let dir = test_dir();
        let shared = Arc::new(Shared::default());
        let config = NetworkCache { disk_mb: 64, disk_forward_pct: 10, ..Default::default() };
        let limits = Limits::from(config);
        let size = 100 * BLOCK;
        let mut store = Store::open(dir.clone(), "budget-".into(), limits).unwrap();
        for index in 0..limits.ahead / BLOCK {
            store.sizes.insert(index, BLOCK);
        }
        shared.state.lock().store = Some(store);
        let session = Session { shared: shared.clone(), url: String::new() };
        let mut pool = RangePool::new().unwrap();
        let url = "http://127.0.0.1:1/test";
        pool.tick(&shared, url, "", size, limits);
        assert!(pool.active.is_empty());
        let expanded = NetworkCache { disk_forward_pct: 20, ..config };
        session.set_config(expanded);
        pool.tick(&shared, url, "", size, limits);
        let request = pool.active.values().next().unwrap();
        assert_eq!(request.start, limits.ahead);
        assert_eq!(request.end_byte(), Limits::from(expanded).ahead);
        session.set_config(config);
        pool.tick(&shared, url, "", size, limits);
        assert!(pool.active.is_empty());
        assert!(shared.state.lock().owners.is_empty());
        drop(session);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn live_disk_resize_keeps_header_cursor_and_presentation() {
        let dir = test_dir();
        let shared = Arc::new(Shared::default());
        let old = Limits::from(NetworkCache::default());
        let mut store = Store::open(dir.clone(), "live-".into(), old).unwrap();
        for block in 0..150 { store.append(block * BLOCK, &[42]).unwrap(); }
        store.playback_block = Some(8);
        let mut state = shared.state.lock();
        state.store = Some(store);
        state.offset = 132 * BLOCK;
        drop(state);
        let session = Session { shared: shared.clone(), url: String::new() };
        let config = NetworkCache {
            disk_mb: 64, disk_forward_pct: 10, retention_minutes: 0, ..Default::default()
        };
        session.set_config(config);
        let mut pool = RangePool::new().unwrap();
        pool.throttle_until = Some(Instant::now() + Duration::from_secs(30));
        pool.tick(&shared, "", "", 150 * BLOCK, old);
        {
            let state = shared.state.lock();
            let store = state.store.as_ref().unwrap();
            let limits = Limits::from(config);
            assert_eq!(store.limits, limits);
            assert_eq!(store.sizes.len(), limits.slots);
            assert_eq!(blocks(&dir).unwrap().len(), limits.slots);
            for block in [0, 8, 132] { assert!(store.sizes.contains_key(&block)); }
        }
        session.set_config(NetworkCache::default());
        pool.tick(&shared, "", "", 150 * BLOCK, old);
        assert_eq!(shared.state.lock().store.as_ref().unwrap().limits, old);
        drop(session);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn constrained_seek_keeps_bandwidth_at_the_head_until_recovered() {
        let mib = 1 << 20;
        let mut start = Some(20 * mib);
        let mut prioritize = |end, speed| prioritize_landing(&mut start, end * mib, 100 * mib, 100., speed);
        assert!(prioritize(20, 0.));
        assert!(prioritize(21, 500_000.));
        assert!(!prioritize(21, 4_000_000.));
        assert!(!prioritize(22, 500_000.));
        assert_eq!(start, None);
        assert!(!prioritize_landing(&mut None, 0, 100 * mib, 100., 0.));
    }

    #[test]
    fn window_plan_tiers_and_eof_outro_clamping() {
        let size = 100 * 1024 * 1024;
        let duration = 100.0;
        let p_fast = compute_window_plan(
            0,
            size,
            duration,
            None,
            size,
            BufferSample {
                contiguous_bytes: 10 * 1024 * 1024,
                speed_bps: 2.0 * 1024.0 * 1024.0,
                warmup_elapsed: true,
            },
        );
        assert_eq!(p_fast.target_conns, 2);
        assert_eq!(p_fast.window_end, 30 * 1024 * 1024);
        let p_slow = compute_window_plan(
            0,
            size,
            duration,
            None,
            size,
            BufferSample {
                contiguous_bytes: 10 * 1024 * 1024,
                speed_bps: 1.0 * 1024.0 * 1024.0,
                warmup_elapsed: true,
            },
        );
        assert_eq!(p_slow.target_conns, 4);
        let p_mid = compute_window_plan(
            0,
            size,
            duration,
            None,
            size,
            BufferSample {
                contiguous_bytes: 35 * 1024 * 1024,
                speed_bps: 2.0 * 1024.0 * 1024.0,
                warmup_elapsed: true,
            },
        );
        assert_eq!(p_mid.target_conns, 3);
        assert_eq!(p_mid.window_end, 60 * 1024 * 1024);
        let p_high = compute_window_plan(
            0,
            size,
            duration,
            None,
            size,
            BufferSample {
                contiguous_bytes: 65 * 1024 * 1024,
                speed_bps: 2.0 * 1024.0 * 1024.0,
                warmup_elapsed: true,
            },
        );
        assert_eq!(p_high.target_conns, MAX_POOL_CONNS);
        assert!(p_high.window_end >= 90 * 1024 * 1024);
        let p_outro = compute_window_plan(
            10 * 1024 * 1024,
            size,
            duration,
            Some(25.0),
            size,
            BufferSample { contiguous_bytes: 0, speed_bps: 0.0, warmup_elapsed: true },
        );
        assert_eq!(p_outro.end_limit, 25 * 1024 * 1024);
        assert_eq!(p_outro.window_end, 25 * 1024 * 1024);
        let p_eof = compute_window_plan(
            90 * 1024 * 1024,
            size,
            duration,
            None,
            size,
            BufferSample { contiguous_bytes: 0, speed_bps: 0.0, warmup_elapsed: true },
        );
        assert_eq!(p_eof.window_end, size);
    }

    #[test]
    fn partial_content_requires_consistent_offsets() {
        assert_eq!(parse_content_range_size("bytes 1000000000-1000000000/31126457443", 1000000000), Some(31126457443));
        for invalid in ["bytes 0-10/100", "bytes 8-7/100", "bytes 8-100/100", "bytes 8-x/100"] {
            assert_eq!(parse_content_range_size(invalid, 8), None);
        }
    }

    #[test]
    fn gofile_only_tries_public_download_paths() {
        let url = "https://file-eu-par-1.gofile.io/download/web/123-456/video.mkv";
        assert_eq!(
            direct_candidate(url),
            Some(url.replace("/web/", "/direct/"))
        );
        for other in [
            format!("{url}?token=private"),
            url.replace("gofile.io", "gofile.io.example.org"),
            url.replace("file-eu-par-1.", "foo@file-eu-par-1."),
            url.replace("/web/", "/direct/"),
            "https://gofile.io/d/folder".to_owned(),
        ] {
            assert_eq!(direct_candidate(&other), None);
        }
    }

    #[test]
    fn referral_uses_direct_candidate_only_for_media() {
        let history = [
            "https://example.org/ref".parse().unwrap(),
            "https://file-eu-par-1.gofile.io/download/web/abc/video.mkv"
                .parse()
                .unwrap(),
            "https://gofile.io/d/abc".parse().unwrap(),
        ];
        for kind in ["video/x-matroska", "text/html", "application/json"] {
            let result = resolve_page(&history, |url| {
                assert_eq!(
                    url,
                    "https://file-eu-par-1.gofile.io/download/direct/abc/video.mkv"
                );
                Ok(ureq::http::Response::builder()
                    .status(206)
                    .header("content-type", kind)
                    .body(ureq::Body::builder().data(b"test"))
                    .unwrap())
            });
            assert_eq!(result.is_ok(), kind == "video/x-matroska");
        }
        let blocked = resolve_page(&history, |_| {
            Ok(ureq::http::Response::builder()
                .status(403)
                .header("content-type", "application/json")
                .body(ureq::Body::builder().data(b"Hotlinking requires premium"))
                .unwrap())
        });
        assert!(matches!(blocked, Err("VAL-116")));
        let denied = resolve_page(&history, |_| Err(ureq::Error::StatusCode(403)));
        assert!(matches!(denied, Err("VAL-102")));
    }

    #[test]
    fn referral_redirect_to_media_preserves_bytes() {
        let _guard = shared_root_lock();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/referral", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for request in 0..3 {
                let Ok((mut conn, _)) = listener.accept() else { break };
                let mut buf = [0; 2048];
                let n = conn.read(&mut buf).unwrap_or(0);
                if n == 0 { continue; }
                let text = String::from_utf8_lossy(&buf[..n]);
                let path = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
                if path == "/referral" {
                    let _ = write!(conn, "HTTP/1.1 302 Found\r\nLocation: /video.mkv\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                } else if request == 1 {
                    let _ = write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: video/x-matroska\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest");
                } else {
                    let range = text.lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("Range"))
                        .and_then(|(_, v)| v.trim().strip_prefix("bytes=")?.split_once('-'));
                    let start = range.and_then(|(a, _)| a.parse::<usize>().ok()).unwrap_or(0);
                    let end = range.and_then(|(_, b)| b.parse::<usize>().ok()).unwrap_or(3).min(3);
                    let body = &b"test"[start..=end];
                    let _ = write!(
                        conn,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/4\r\nContent-Type: video/x-matroska\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = conn.write_all(body);
                }
            }
        });
        let session = Session::start(&url, NetworkCache::default()).unwrap();
        let response = ureq::get(&session.url).call().unwrap();
        assert_eq!(response.into_body().read_to_vec().unwrap(), b"test");
        assert!(session.shared.state.lock().ranges);
        assert_eq!(session.issue(), None);
        drop(session);
        let _ = server.join();
    }

    #[test]
    #[ignore = "set VALOR_TEST_STREAM to a GoFile web link returning HTML"]
    fn gofile_browser_response() {
        let url = std::env::var("VALOR_TEST_STREAM").unwrap();
        let session = Session::start(
            &url,
            NetworkCache {
                disk_enabled: false,
                ..Default::default()
            },
        )
        .unwrap();
        let start = Instant::now();
        while !session.shared.state.lock().failed && start.elapsed() < Duration::from_secs(30) {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(session.issue(), Some("VAL-114"));
        assert!(session.shared.state.lock().store.is_none());
    }

    #[test]
    fn disabled_bypasses_disk_and_zero_timer_unlinks_on_close() {
        let mut config = NetworkCache {
            disk_enabled: false,
            ..Default::default()
        };
        assert!(Session::start("https://example.org/video", config).is_none());
        config.disk_enabled = true;
        config.disk_mb = 1000;
        config.disk_forward_pct = 70;
        config.retention_minutes = 0;
        let limits = Limits::from(config);
        assert!(limits.slots as u64 * BLOCK <= 1_000_000_000);
        assert!((680_000_000..700_000_000).contains(&limits.ahead));
        let dir = test_dir();
        let mut disk = Store::open(dir.clone(), "sample-".into(), limits).unwrap();
        disk.append(0, b"hello").unwrap();
        assert_eq!(blocks(&dir).unwrap().len(), 1);
        drop(disk);
        assert!(blocks(&dir).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    fn test_dir() -> PathBuf {
        let mut id = [0; 8];
        getrandom::fill(&mut id).unwrap();
        std::env::temp_dir().join(format!("valor-disk-check-{}", u64::from_le_bytes(id)))
    }

    #[test]
    fn active_back_eviction_enforces_forward_split_before_cache_full() {
        let dir = test_dir();
        let cfg = NetworkCache {
            disk_mb: 64,
            disk_forward_pct: 80,
            retention_minutes: 0,
            ..Default::default()
        };
        let lim = Limits::from(cfg);
        let back_budget = {
            let ahead = (lim.ahead / BLOCK).clamp(1, lim.slots as u64 - 1) as usize;
            lim.slots.saturating_sub(ahead)
        };
        let mut store = Store::open_media(dir.clone(), "backevict-".into(), lim, 400 * BLOCK).unwrap();
        let block = vec![7u8; BLOCK as usize];
        let extra_back = 10usize;
        let total_written = 4 + back_budget + extra_back;
        assert!(total_written < lim.slots);
        let target = total_written as u64;
        for b in 0..total_written {
            store.append_near(b as u64 * BLOCK, &block, Some(target), |_| false).unwrap();
        }
        for b in 0..4u64 {
            assert!(store.sizes.contains_key(&b), "startup block {b} should stay pinned");
        }
        let remaining_back = store
            .sizes
            .keys()
            .filter(|&&k| k < target && !store.startup_page(k))
            .count();
        assert_eq!(remaining_back, back_budget);
        for b in 4..(4 + extra_back as u64) {
            assert!(!store.sizes.contains_key(&b), "old back block {b} should have been evicted");
        }
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn timeline_preserves_holes_and_clips_partial_blocks() {
        let dir = test_dir();
        let mut disk = Store::open(dir.clone(), "sample-".into(), limits(6)).unwrap();
        disk.sizes = [(0, BLOCK), (1, BLOCK), (3, BLOCK / 2)].into_iter().collect();
        let session = Session { shared: Arc::default(), url: String::new() };
        {
            let mut state = session.shared.state.lock();
            state.size = 4 * BLOCK;
            state.ranges = true;
            state.store = Some(disk);
        }
        assert_eq!(session.timeline(80.), vec![(0., 40.), (60., 70.)]);
        assert!(session.sequential_window(80.).is_none());
        assert_eq!(session.cached_span_at(80., 20.), Some((0., 40.)));
        assert_eq!(session.cached_span_at(80., 65.), Some((60., 70.)));
        assert_eq!(session.cached_span_at(80., 50.), None);
        drop(session);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn seek_preserves_pages_until_playback_advances() {
        use crate::PlaybackState::*;
        let dir = test_dir();
        let mut cache = PageCache::open_in(dir.clone(), meta_path(&dir, "hold"),
            "abc-".into(), 6 * BLOCK, "v1", BLOCK, limits(2)).unwrap();
        let data = vec![1; BLOCK as usize];
        cache.write(0, &data, 0);
        cache.hold.begin();
        cache.hold.observe(Buffering, false, 50.);
        cache.hold.observe(Playing, false, 50.);
        cache.write(4 * BLOCK, &data, 4 * BLOCK);
        cache.write(5 * BLOCK, &data, 4 * BLOCK);
        assert!(cache.contains(0));
        cache.hold.observe(Playing, false, 50.1);
        cache.trim(4 * BLOCK, 0);
        assert!(!cache.contains(0));
        drop(cache);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn low_disk_uses_bounded_ram_without_writing_pages() {
        let dir = test_dir();
        let mut store = Store::open(dir.clone(), "abc-".into(), limits(100)).unwrap();
        FORCED_FREE.with(|v| v.set(Some(DISK_RESERVE)));
        for i in 0..70 {
            store.append_near(i * BLOCK, &[i as u8], Some(0), |_| false).unwrap();
        }
        FORCED_FREE.with(|v| v.set(None));
        assert_eq!(store.ram.len(), RAM_SLOTS);
        assert!(!store.path(69).exists());
        let mut out = [0];
        assert_eq!(store.read(69 * BLOCK, &mut out).unwrap(), 1);
        assert_eq!(out, [69]);
        drop(store);
        let mut zip = PageCache::open_in(dir.clone(), meta_path(&dir, "low"),
            "abc-".into(), BLOCK, "v1", BLOCK, limits(2)).unwrap();
        FORCED_FREE.with(|v| v.set(Some(DISK_RESERVE + BLOCK - 1)));
        let wrote = zip.write(0, &vec![0; BLOCK as usize], 0);
        FORCED_FREE.with(|v| v.set(None));
        assert!(!wrote && !zip.contains(0));
        drop(zip);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_page_write_is_reported_and_never_published() {
        let dir = test_dir();
        let mut cache = PageCache::open_in(dir.clone(), meta_path(&dir, "write"),
            "abc-".into(), BLOCK, "v1", BLOCK, limits(2)).unwrap();
        fs::create_dir(cache.path(0)).unwrap();
        let before = WRITE_ERRORS.with(|n| n.get());
        cache.write(0, &vec![7; BLOCK as usize], 0);
        assert_eq!(WRITE_ERRORS.with(|n| n.get()), before + 1);
        assert!(!cache.contains(0));
        drop(cache);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_manifest_write_does_not_publish_a_page_cache() {
        let dir = test_dir();
        let meta = meta_path(&dir, "invalid");
        let result = PageCache::open_in(
            dir.clone(), meta.clone(), "invalid-".into(), BLOCK, "v1", BLOCK, limits(1),
        );
        assert!(matches!(result, Err(error) if error.kind() == io::ErrorKind::InvalidData));
        assert!(!meta.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn page_cache_trim_enforces_backward_budget_below_total_capacity() {
        let dir = test_dir();
        let limits = Limits { slots: 4, ahead: 3 * BLOCK, ttl: Duration::from_secs(60), ..limits(4) };
        let mut cache = PageCache::open_in(
            dir.clone(),
            meta_path(&dir, "back"),
            "bac0-".into(),
            10 * BLOCK,
            "v1",
            BLOCK,
            limits,
        )
        .unwrap();
        let data = vec![1u8; BLOCK as usize];
        for i in 0..3 {
            cache.write(i * BLOCK, &data, 0);
        }
        cache.trim(3 * BLOCK, 0);
        assert_eq!(cache.pages.len(), 1);
        assert!(cache.contains(2 * BLOCK));
        assert!(!cache.contains(0));
        assert!(!cache.contains(BLOCK));
        drop(cache);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn zip_staged_pages_yield_to_playback_and_share_one_lease() {
        let dir = test_dir();
        let page = BLOCK / 2;
        let limits = Limits { slots: 1, ahead: page, ..limits(1) };
        let mut cache = PageCache::open_in(dir.clone(), meta_path(&dir, "now"),
            "a0-".into(), 4 * page, "v1", page, limits).unwrap();
        let data = vec![1; page as usize];
        cache.write(0, &data, page);
        assert!(cache.stage("later", 4 * page, "v2"));
        assert!(cache.write_staged(0, &data, page));
        assert!(!cache.write_staged(page, &data, page));
        assert_eq!(blocks(&dir).unwrap().len(), 2);
        cache.write(page, &data, page);
        assert!(!cache.staged().unwrap().contains(0));
        assert!(cache.contains(0) && cache.contains(page));
        assert!(cache.write_staged(page, &data, 2 * page));
        let mut next = cache.promote("later").unwrap();
        assert!(expire(&dir, limits).is_err());
        assert_eq!(next.read(page), Some(data));
        assert_eq!(blocks(&dir).unwrap().len(), 2);
        drop(next);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn zip_budget_counts_bytes_and_favors_the_selected_direction() {
        let dir = test_dir();
        let page = BLOCK / 2;
        let meta = meta_path(&dir, "split");
        let limits = Limits { slots: 1, ahead: BLOCK * 3 / 4, ..limits(1) };
        let mut cache = PageCache::open_in(dir.clone(), meta, "5b17-".into(),
            3 * page, "v1", page, limits).unwrap();
        let data = vec![0; page as usize];
        cache.write(0, &data, page);
        cache.write(2 * page, &data, page);
        cache.write(page, &data, page);
        assert_eq!(cache.offsets(), vec![page, 2 * page]);
        drop(cache);
        assert!(!expire(&dir, limits).unwrap());
        assert_eq!(blocks(&dir).unwrap().len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn zip_page_cache_persists_across_reopen_and_respects_ttl() {
        let dir = test_dir();
        let meta = meta_path(&dir, "zip-test");
        let key = "abcd-".to_string();
        let page_size = 8;
        let total_size = 20;
        let limits = Limits { ahead: 2 * BLOCK, ..limits(4) };
        let mut cache = PageCache::open_in(dir.clone(), meta.clone(), key.clone(), total_size, "\"e1\"", page_size, limits).unwrap();
        cache.write(0, b"01234567", 0);
        cache.write(16, b"6789", 16);
        assert!(expire(&dir, limits).is_err());
        drop(cache);
        assert!(!expire(&dir, limits).unwrap());

        let mut reopened = PageCache::open_in(dir.clone(), meta.clone(), key, total_size, "\"e1\"", page_size, limits).unwrap();
        assert_eq!(reopened.read(0).as_deref(), Some(&b"01234567"[..]));
        assert_eq!(reopened.read(16).as_deref(), Some(&b"6789"[..]));
        assert!(reopened.read(8).is_none());
        drop(reopened);

        for (_, path) in blocks(&dir).unwrap() {
            File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - limits.ttl).unwrap();
        }
        File::options().write(true).open(&meta).unwrap().set_modified(SystemTime::now() - limits.ttl).unwrap();
        assert!(expire(&dir, limits).unwrap());
        assert!(!meta.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn retained_chunks_reopen_and_expire_only_when_unlocked() {
        let dir = test_dir();
        let key = "a-".to_string();
        let mut disk = Store::open(dir.clone(), key.clone(), limits(2)).unwrap();
        disk.append(0, b"first").unwrap();
        assert!(expire(&dir, limits(2)).is_err());
        drop(disk);
        assert!(!expire(&dir, limits(2)).unwrap());
        let mut disk = Store::open(dir.clone(), key, limits(2)).unwrap();
        assert_eq!(disk.next_gap(0), 5);
        disk.append(5, b" second").unwrap();
        let mut buf = [0; 12];
        assert_eq!(disk.read(0, &mut buf).unwrap(), 12);
        assert_eq!(&buf, b"first second");
        drop(disk);
        let path = blocks(&dir).unwrap().pop().unwrap().1;
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - limits(2).ttl)
            .unwrap();
        assert!(expire(&dir, limits(2)).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cap_includes_older_media_and_keeps_nearby_blocks() {
        let dir = test_dir();
        let mut first = Store::open(dir.clone(), "a-".into(), limits(3)).unwrap();
        first.append(0, b"old").unwrap();
        drop(first);
        let mut store = Store::open(dir.clone(), "b-".into(), Limits { ahead: BLOCK, ..limits(3) }).unwrap();
        for index in 0..6 {
            store.append(index * BLOCK, b"bytes").unwrap();
            assert!(blocks(&dir).unwrap().len() <= 3);
        }
        assert_eq!(
            store.sizes.keys().copied().collect::<Vec<_>>(),
            vec![3, 4, 5]
        );
        assert!(Limits::from(NetworkCache::default()).slots as u64 * BLOCK <= 3_000_000_000);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reopen_lock_waits_for_brief_cleanup_lease() {
        let dir = test_dir();
        fs::create_dir_all(&dir).unwrap();
        let guard = lock(&dir).unwrap();
        let dir_bg = dir.clone();
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            drop(guard);
        });
        let opened = Store::open(dir_bg, "a-".into(), limits(3)).unwrap();
        t.join().unwrap();
        drop(opened);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manifest_roundtrips_and_expires_when_orphaned() {
        let dir = test_dir();
        fs::create_dir_all(&dir).unwrap();
        let key = "abcd1234-".to_string();
        let manifest = Manifest {
            size: 1024,
            ranges: true,
            key: key.clone(),
            etag: "\"v1\"".into(),
            last_modified: "Mon, 01 Jan 2026 00:00:00 GMT".into(),
        };
        let meta = meta_path(&dir, "urlhash");
        manifest.save_inner(&meta, Some((90., 900))).unwrap();
        assert_eq!(Manifest::resume_start(&meta, 90., 1024), Some(0));
        assert_eq!(Manifest::resume_start(&meta, 20., 1024), None);
        assert_eq!(Manifest::resume_start(&meta, 90., 900), None);
        assert_eq!(Manifest::load(&meta), Some(manifest));
        assert!(!valid_cache_key("../escape-"));
        assert!(!valid_cache_key("no_dash"));
        assert!(expire(&dir, limits(4)).unwrap());
        assert!(!meta.exists());
        let mut store = Store::open(dir.clone(), key.clone(), limits(4)).unwrap();
        store.meta_path = Some(meta.clone());
        store.append(0, b"data").unwrap();
        Manifest {
            size: 4,
            ranges: true,
            key,
            etag: String::new(),
            last_modified: String::new(),
        }
        .save(&meta)
        .unwrap();
        drop(store);
        assert!(!expire(&dir, limits(4)).unwrap());
        assert!(meta.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pruning_preserves_presentation_block_and_decoder_cursor() {
        let dir = test_dir();
        let mut store = Store::open(dir.clone(), "abc-".into(), Limits { ahead: BLOCK, ..limits(4) }).unwrap();
        for i in [1, 5, 6, 7] {
            store.append(i * BLOCK, b"old").unwrap();
        }
        store.playback_block = Some(1);
        store.append_near(8 * BLOCK, b"new", Some(6), |_| false).unwrap();
        assert!(store.sizes.contains_key(&1));
        assert!(store.sizes.contains_key(&6));
        assert!(store.sizes.contains_key(&8));
        assert_eq!(store.sizes.len(), 4);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sequential_cache_keeps_unread_pages_when_forward_share_exceeds_half() {
        let dir = test_dir();
        let split = Limits { ahead: 70 * BLOCK, ..limits(100) };
        let mut store = Store::open_media(dir.clone(), "seq-".into(), split, 300 * BLOCK).unwrap();
        store.sequential = true;
        for i in 0..100 {
            store.append_near(i * BLOCK, b"frame", Some(0), |_| false).unwrap();
        }
        for i in 100..112 {
            store.append_near(i * BLOCK, b"frame", Some(30), |_| false).unwrap();
        }
        assert_eq!(store.sizes.len(), 100);
        assert!((30..112).all(|i| store.sizes.contains_key(&i)));
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn header_block_zero_is_pinned_when_window_is_full() {
        let dir = test_dir();
        let mut store = Store::open(dir.clone(), "p-".into(), limits(10)).unwrap();
        for index in 0..20 {
            store.append(index * BLOCK, b"chunk").unwrap();
            assert!(blocks(&dir).unwrap().len() <= 10);
        }
        assert!(store.sizes.contains_key(&0), "header block 0 must stay pinned");
        assert!(store.sizes.contains_key(&19), "newest block must be kept");
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn link_refresh_keeps_live_pages_and_requests_first_uncached_byte() {
        use std::io::{BufRead, BufReader};
        let _guard = shared_root_lock();
        for mode in ["ok", "ignored", "changed", "complete", "sample"] {
            let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let url = format!("http://{}/movie?new", origin.local_addr().unwrap());
            let config = NetworkCache {
                disk_enabled: true,
                retention_minutes: 0,
                ..native_range_config()
            };
            let size = 8192u64;
            let cached = if mode == "complete" { size } else { 3507 };
            let etag = if mode == "sample" { "" } else { "\"file-a\"" };
            let key = cache_key("old", size, etag, "");
            let dir = root();
            let meta = meta_path(&dir, &blake3::hash(b"old").to_hex());
            let mut store = Store::open_media(dir, key.clone(), Limits::from(config), size).unwrap();
            store.meta_path = Some(meta.clone());
            store.append(0, &vec![42; cached as usize]).unwrap();
            Manifest {
                size,
                key,
                etag: etag.into(),
                ranges: true,
                last_modified: String::new(),
            }
            .save(&meta)
            .unwrap();
            let old = Session {
                shared: Arc::default(),
                url: String::new(),
            };
            {
                let mut state = old.shared.state.lock();
                state.offset = 1300;
                state.ranges = true;
                state.size = size;
                state.store = Some(store);
            }
            let session = old.refreshed(&url, config, 12.).unwrap();
            drop(old);
            if mode == "complete" {
                origin.set_nonblocking(true).unwrap();
                assert_eq!(
                    ureq::get(&session.url)
                        .call()
                        .unwrap()
                        .into_body()
                        .read_to_vec()
                        .unwrap(),
                    vec![42; size as usize]
                );
                assert!(origin.accept().is_err());
                continue;
            }
            let server = thread::spawn(move || {
                let mut starts = vec![];
                let requests = match mode {
                    "ok" => 2,
                    "sample" => 3,
                    _ => 1,
                };
                for _ in 0..requests {
                    let (mut socket, _) = origin.accept().unwrap();
                    let headers = BufReader::new(&socket)
                        .lines()
                        .map(Result::unwrap)
                        .take_while(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let (start, end) = parse_http_range(&headers, size as usize).unwrap();
                    starts.push(start);
                    if mode == "ignored" {
                        write!(
                            socket,
                            "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
                        )
                        .unwrap();
                        break;
                    }
                    let tag = if mode == "changed" {
                        "\"file-b\""
                    } else {
                        etag
                    };
                    let n = end - start + 1;
                    write!(socket,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{size}\r\nContent-Length: {n}\r\nETag: {tag}\r\nConnection: close\r\n\r\n").unwrap();
                    let _ = socket.write_all(&vec![if start < cached as usize { 42 } else { 73 }; n]);
                }
                starts
            });
            let ready = matches!(mode, "ok" | "sample");
            let deadline = Instant::now() + Duration::from_secs(5);
            while session.issue().is_none()
                && session
                    .shared
                    .state
                    .lock()
                    .store
                    .as_ref()
                    .unwrap()
                    .next_gap(0)
                    < size
            {
                assert!(Instant::now() < deadline, "timeout: {mode}");
                thread::sleep(Duration::from_millis(10));
            }
            let starts = server.join().unwrap();
            assert_eq!(starts[0], cached as usize);
            assert!(!starts.contains(&0));
            let state = session.shared.state.lock();
            let store = state.store.as_ref().unwrap();
            assert_eq!(store.next_gap(0), if ready { size } else { cached });
            assert_eq!(
                state.issue,
                if ready {
                    None
                } else if mode == "changed" {
                    Some("VAL-122")
                } else {
                    Some("VAL-121")
                }
            );
            let mut bytes = vec![0; size as usize];
            store.read(0, &mut bytes).unwrap();
            assert!(bytes[..cached as usize].iter().all(|&b| b == 42));
            if ready {
                assert!(bytes[cached as usize..].iter().all(|&b| b == 73));
            }
        }
    }

    #[test]
    fn full_cache_reopens_header_index_and_resume_before_origin_replies() {
        let _guard = shared_root_lock();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/resume.mkv", origin.local_addr().unwrap());
        let dir = root();
        let config = NetworkCache { disk_mb: 64, ..NetworkCache::default() };
        let limits = Limits::from(config);
        let size = 42685 * BLOCK + 340_000;
        let key = cache_key(&url, size, "", "");
        let meta = meta_path(&dir, &blake3::hash(url.as_bytes()).to_hex());
        {
            let mut store = Store::open_media(dir.clone(), key.clone(), limits, size).unwrap();
            store.append(0, b"header").unwrap();
            store.append(BLOCK, b"tracks").unwrap();
            store.append(42685 * BLOCK, b"cues").unwrap();
            for i in 8200..8450 {
                store.append_near(i * BLOCK, b"frame", Some(8350), |_| false).unwrap();
            }
            assert_eq!(store.sizes.len(), limits.slots);
            store.playback_block = Some(8423);
            store.hold.begin();
            store.append(8500 * BLOCK, b"seek").unwrap();
            assert_eq!(store.sizes.len(), limits.slots + 1);
            Manifest { size, ranges: true, key, etag: String::new(), last_modified: String::new() }
                .save(&meta).unwrap();
        }
        assert_eq!(blocks(&dir).unwrap().len(), limits.slots);
        let session = Session::start_with_resume(&url, config, true).unwrap();
        for (page, expected) in [(0, "header"), (1, "tracks"), (42685, "cues"), (8423, "frame")] {
            let start = page * BLOCK;
            let range = format!("bytes={start}-{}", start + expected.len() as u64 - 1);
            let response = ureq::get(&session.url)
                .config().timeout_global(Some(Duration::from_secs(1))).build()
                .header("Range", &range).call().unwrap();
            assert_eq!(response.into_body().read_to_string().unwrap(), expected, "page {page}");
        }
        drop(session);
        drop(origin);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn warm_cache_serves_bytes_immediately_before_remote_handshake() {
        let _dir_guard = shared_root_lock();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin_addr = origin.local_addr().unwrap();
        let url = format!("http://{origin_addr}/movie.mp4");
        let url_hash = blake3::hash(url.as_bytes()).to_hex().to_string();
        let payload = b"cached-header-bytes-for-instant-open";
        let size = payload.len() as u64;
        let key = cache_key(&url, size, "", "");
        let dir = root();
        let _ = fs::create_dir_all(&dir);
        let meta = meta_path(&dir, &url_hash);
        {
            let mut store = Store::open(dir.clone(), key.clone(), limits(4)).unwrap();
            store.meta_path = Some(meta.clone());
            store.append(0, payload).unwrap();
            Manifest {
                size,
                ranges: true,
                key,
                etag: String::new(),
                last_modified: String::new(),
            }
            .save(&meta)
            .unwrap();
        }
        let origin_thread = thread::spawn(move || {
            if let Ok((mut s, _)) = origin.accept() {
                thread::sleep(Duration::from_millis(450));
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
                );
            }
        });

        let session = Session::start_with_resume(&url, NetworkCache::default(), false).unwrap();
        let local_url = session.url.clone();
        let started = Instant::now();
        let resp = ureq::get(&local_url).call().unwrap();
        let body = resp.into_body().read_to_vec().unwrap();
        let elapsed = started.elapsed();
        assert_eq!(&body, payload);
        assert!(
            elapsed < Duration::from_millis(200),
            "expected instant cache hit before 450ms remote handshake, took {elapsed:?}"
        );

        drop(session);
        let _ = origin_thread.join();
        let _ = fs::remove_dir_all(&dir);
    }

    fn shared_root_lock() -> parking_lot::MutexGuard<'static, ()> {
        super::test_root_lock()
    }

    #[test]
    fn proxy_waits_for_delayed_headers_on_nonblocking_accepted_socket() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        socket.set_nonblocking(true).unwrap();
        let worker = thread::spawn(move || {
            let shared = Shared::default();
            shared.state.lock().size = 100;
            shared.state.lock().ranges = true;
            serve(socket, &shared, "/check", "").unwrap();
        });
        thread::sleep(Duration::from_millis(40));
        client.write_all(b"HEAD /check HTTP/1.1\r\nRange: bytes=10-19\r\n\r\n").unwrap();
        let mut headers = String::new();
        client.read_to_string(&mut headers).unwrap();
        worker.join().unwrap();
        assert!(headers.contains("206 Partial Content"));
        assert!(headers.contains("Content-Range: bytes 10-19/100"));
    }

    fn native_range_config() -> NetworkCache {
        NetworkCache {
            downloader: valor_core::settings::Downloader::Adaptive,
            ..NetworkCache::default()
        }
    }

    #[test]
    fn download_retries_cold_origin_and_resumes_after_mid_stream_drop() {
        let _dir_guard = shared_root_lock();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin_addr = origin.local_addr().unwrap();
        let url = format!("http://{origin_addr}/resilient.bin");
        let payload: Vec<u8> = (0..STARTUP_BYTES + 1024).map(|i| (i % 251) as u8).collect();
        let expected = payload.clone();
        let total = payload.len() as u64;
        let dir = root();
        let _ = fs::remove_dir_all(&dir);

        let server = thread::spawn(move || {
            let mut req_num = 0;
            while req_num < 5 {
                let Ok((mut s, _)) = origin.accept() else { break };
                req_num += 1;
                let mut req = [0u8; 1024];
                let n = s.read(&mut req).unwrap_or(0);
                let text = String::from_utf8_lossy(&req[..n]);
                let (start, req_end) = text
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case("Range"))
                    .and_then(|(_, v)| v.trim().strip_prefix("bytes=")?.split_once('-'))
                    .map(|(a, b)| (a.parse::<usize>().unwrap_or(0), b.parse::<usize>().ok()))
                    .unwrap_or((0, None));
                if req_num <= 2 {
                    assert_eq!(start, 0);
                    write!(s, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                if req_num == 3 {
                    let end = req_end.unwrap_or(0).min(payload.len() - 1);
                    let slice = &payload[start..=end];
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    );
                    let _ = s.write_all(slice);
                } else if req_num == 4 {
                    let end = payload.len() - 1;
                    let slice = &payload[start..start + 300];
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len() - start
                    );
                    let _ = s.write_all(slice);
                } else {
                    assert_eq!(start, STARTUP_BYTES + 300);
                    let end = payload.len() - 1;
                    let slice = &payload[start..];
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    );
                    let _ = s.write_all(slice);
                    break;
                }
            }
        });

        let session = Session::start_with_resume(&url, native_range_config(), false).unwrap();
        let resp = ureq::get(&session.url).call().unwrap();
        let got = resp.into_body().read_to_vec().unwrap();
        assert_eq!(got, expected);
        assert_eq!(session.transfer().unwrap().bytes, total);
        assert!(session.shared.state.lock().store.is_some());
        drop(session);
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cached_tail_does_not_hide_a_missing_middle() {
        let dir = test_dir();
        let mut store = Store::open(dir.clone(), "gap-".into(), limits(8)).unwrap();
        store.sizes = [(0, BLOCK), (2, BLOCK)].into_iter().collect();
        assert_eq!(store.initial_request(2 * BLOCK, 3 * BLOCK, true), BLOCK);
        assert_eq!(store.initial_request(2 * BLOCK, 3 * BLOCK, false), 0);
        store.sizes.insert(1, BLOCK);
        assert_eq!(store.initial_request(2 * BLOCK, 3 * BLOCK, true), 3 * BLOCK);
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn header_probe_during_resume_preserves_resume_cluster() {
        let dir = test_dir();
        // This fixture needs three retained back blocks before the header read.
        let mut store = Store::open(dir.clone(), "a-".into(), Limits { ahead: BLOCK, ..limits(4) }).unwrap();
        for index in 10..14 {
            store.append(index * BLOCK, b"cached").unwrap();
        }
        let anchor = store.median_block();
        store.append_near(0, b"header", anchor, |_| false).unwrap();
        assert_eq!(blocks(&dir).unwrap().len(), 4);
        assert!(store.sizes.contains_key(&0));
        assert!(store.sizes.contains_key(&11));
        assert!(store.sizes.contains_key(&12));
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }

    fn parse_http_range(text: &str, total: usize) -> Option<(usize, usize)> {
        let (a, b) = text
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case("Range"))?
            .1
            .trim()
            .strip_prefix("bytes=")?
            .split_once('-')?;
        let start = a.parse::<usize>().ok()?;
        let end = b
            .parse::<usize>()
            .ok()
            .unwrap_or(total.saturating_sub(1))
            .min(total.saturating_sub(1));
        (start <= end).then_some((start, end))
    }

    fn make_pattern_payload(len: usize) -> Vec<u8> {
        (0..len).map(|i| ((i >> 12) ^ (i * 31)) as u8).collect()
    }

    #[test]
    fn mock_server_slow_first_segment_cancels_at_4s_and_never_gets_early_eof() {
        let _dir_guard = shared_root_lock();
        let payload = Arc::new(make_pattern_payload(24 * 1024 * 1024));
        let total = payload.len();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        origin.set_nonblocking(true).unwrap();
        let url = format!("http://{}/slow-first.bin", origin.local_addr().unwrap());
        let dir = root();
        let _ = fs::remove_dir_all(&dir);

        let stop_server = Arc::new(AtomicBool::new(false));
        let stop_srv = stop_server.clone();
        let first_seg_starts = Arc::new(Mutex::new(Vec::<usize>::new()));
        let first_seg_starts_srv = first_seg_starts.clone();
        let payload_srv = payload.clone();

        let server = thread::spawn(move || {
            let mut handles = Vec::new();
            while !stop_srv.load(Ordering::Acquire) {
                match origin.accept() {
                    Ok((mut s, _)) => {
                        let data = payload_srv.clone();
                        let starts = first_seg_starts_srv.clone();
                        let stop = stop_srv.clone();
                        handles.push(thread::spawn(move || {
                            let _ = s.set_nonblocking(false);
                            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut buf = [0u8; 2048];
                            let n = s.read(&mut buf).unwrap_or(0);
                            if n == 0 { return; }
                            let text = String::from_utf8_lossy(&buf[..n]);
                            let Some((start, end)) = parse_http_range(&text, data.len()) else { return; };
                            let len = end - start + 1;
                            if start == 0 && len == STARTUP_BYTES {
                                let _ = write!(
                                    s,
                                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                    data.len()
                                );
                                let _ = s.write_all(&data[..len]);
                                return;
                            }
                            if start < SEGMENT as usize {
                                let attempt = {
                                    let mut g = starts.lock();
                                    g.push(start);
                                    g.len()
                                };
                                if attempt == 1 {
                                    let _ = write!(
                                        s,
                                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                        data.len()
                                    );
                                    let partial = 65536.min(len);
                                    let _ = s.write_all(&data[start..start + partial]);
                                    let _ = s.flush();
                                    for _ in 0..70 {
                                        if stop.load(Ordering::Acquire) { break; }
                                        thread::sleep(Duration::from_millis(100));
                                    }
                                    return;
                                }
                            }
                            let _ = write!(
                                s,
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                data.len()
                            );
                            let _ = s.write_all(&data[start..=end]);
                        }));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            for h in handles {
                let _ = h.join();
            }
        });

        let session = Session::start_with_resume(&url, native_range_config(), false).unwrap();
        session.set_duration(24.0);
        let resp = ureq::get(&session.url).call().unwrap();
        let got = resp
            .into_body()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .unwrap();
        assert_eq!(got.len(), total, "playback must never get early EOF");
        assert_eq!(got, *payload);
        let starts = first_seg_starts.lock().clone();
        assert!(starts.len() >= 2, "expected stalled first segment to be cancelled and re-requested, starts={starts:?}");
        assert_eq!(starts[0], STARTUP_BYTES);
        assert_eq!(starts[1], STARTUP_BYTES + 65536, "re-request must resume from last written byte");

        stop_server.store(true, Ordering::Release);
        drop(session);
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mock_server_mid_body_disconnect_429_on_third_and_seek_never_get_early_eof() {
        let _dir_guard = shared_root_lock();
        let payload = Arc::new(make_pattern_payload(32 * 1024 * 1024));
        let total = payload.len();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        origin.set_nonblocking(true).unwrap();
        let url = format!("http://{}/resilient-multi.bin", origin.local_addr().unwrap());
        let dir = root();
        let _ = fs::remove_dir_all(&dir);

        let stop_server = Arc::new(AtomicBool::new(false));
        let stop_srv = stop_server.clone();
        let concurrent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let saw_429 = Arc::new(AtomicBool::new(false));
        let saw_429_srv = saw_429.clone();
        let mid_disconnect_done = Arc::new(AtomicBool::new(false));
        let seg0_starts = Arc::new(Mutex::new(Vec::<usize>::new()));
        let seg0_starts_srv = seg0_starts.clone();
        let payload_srv = payload.clone();

        let server = thread::spawn(move || {
            let mut handles = Vec::new();
            while !stop_srv.load(Ordering::Acquire) {
                match origin.accept() {
                    Ok((mut s, _)) => {
                        let data = payload_srv.clone();
                        let conc = concurrent.clone();
                        let saw_429 = saw_429_srv.clone();
                        let disc_done = mid_disconnect_done.clone();
                        let starts = seg0_starts_srv.clone();
                        let stop = stop_srv.clone();
                        handles.push(thread::spawn(move || {
                            let _ = s.set_nonblocking(false);
                            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut buf = [0u8; 2048];
                            let n = s.read(&mut buf).unwrap_or(0);
                            if n == 0 { return; }
                            let text = String::from_utf8_lossy(&buf[..n]);
                            let Some((start, end)) = parse_http_range(&text, data.len()) else { return; };
                            let len = end - start + 1;
                            if start == 0 && len == STARTUP_BYTES {
                                let _ = write!(
                                    s,
                                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                    data.len()
                                );
                                let _ = s.write_all(&data[..len]);
                                return;
                            }
                            let active = conc.fetch_add(1, Ordering::AcqRel) + 1;
                            struct Dec(Arc<std::sync::atomic::AtomicUsize>);
                            impl Drop for Dec {
                                fn drop(&mut self) {
                                    self.0.fetch_sub(1, Ordering::AcqRel);
                                }
                            }
                            let _dec = Dec(conc.clone());

                            if active >= 3 {
                                saw_429.store(true, Ordering::Release);
                                let _ = write!(
                                    s,
                                    "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                                );
                                return;
                            }

                            if start < SEGMENT as usize {
                                starts.lock().push(start);
                            }

                            let _ = write!(
                                s,
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                data.len()
                            );

                            if start == STARTUP_BYTES && !disc_done.swap(true, Ordering::AcqRel) {
                                let cut = start + (512 * 1024).min(len);
                                let _ = s.write_all(&data[start..cut]);
                                return;
                            }

                            let mut pos = start;
                            let limit = end + 1;
                            while pos < limit && !stop.load(Ordering::Acquire) {
                                let take = (limit - pos).min(512 * 1024);
                                if s.write_all(&data[pos..pos + take]).is_err() {
                                    break;
                                }
                                pos += take;
                                thread::sleep(Duration::from_millis(25));
                            }
                        }));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            for h in handles {
                let _ = h.join();
            }
        });

        let session = Session::start_with_resume(&url, native_range_config(), false).unwrap();
        session.set_duration(2.0);
        let mut resp = ureq::get(&session.url).call().unwrap();
        let mut head = vec![0u8; 1024 * 1024];
        resp.body_mut().as_reader().read_exact(&mut head).unwrap();
        assert_eq!(head, payload[..1024 * 1024]);
        drop(resp);

        let deadline = Instant::now() + Duration::from_secs(3);
        while !saw_429.load(Ordering::Acquire) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
        assert!(saw_429.load(Ordering::Acquire), "expected 429 on 3rd connection");

        let seek_pos = 24 * 1024 * 1024;
        let seek_resp = ureq::get(&session.url)
            .header("Range", format!("bytes={seek_pos}-"))
            .call()
            .unwrap();
        let tail = seek_resp.into_body().read_to_vec().unwrap();
        assert_eq!(tail.len(), total - seek_pos, "seek playback must never get early EOF");
        assert_eq!(tail, payload[seek_pos..]);

        let starts = seg0_starts.lock().clone();
        assert!(starts.contains(&STARTUP_BYTES));
        assert!(starts.contains(&(STARTUP_BYTES + 512 * 1024)), "expected resume from 512 KiB after mid-body drop, got {starts:?}");

        stop_server.store(true, Ordering::Release);
        drop(session);
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_range_source_still_uses_sequential_ureq_loop() {
        let _dir_guard = shared_root_lock();
        let payload = make_pattern_payload(128 * 1024);
        let total = payload.len();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/sequential.bin", origin.local_addr().unwrap());
        let dir = root();
        let _ = fs::remove_dir_all(&dir);
        let expected = payload.clone();

        let server = thread::spawn(move || {
            let (mut s, _) = origin.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf);
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
            );
            let _ = s.write_all(&payload);
        });

        let session = Session::start(&url, NetworkCache::default()).unwrap();
        let resp = ureq::get(&session.url).call().unwrap();
        let got = resp.into_body().read_to_vec().unwrap();
        assert_eq!(got, expected);
        assert!(session.is_sequential());
        drop(session);
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stall_4s_cancels_furthest_request_first_when_buffer_under_30s() {
        let dir = test_dir();
        let store = Store::open(dir.clone(), "stall-".into(), limits(16)).unwrap();
        let shared = Arc::new(Shared::default());
        let size = 12 * BLOCK;
        {
            let mut s = shared.state.lock();
            s.store = Some(store);
            s.size = size;
            s.ranges = true;
            s.duration_secs = 48.0;
        }
        let mut pool = RangePool::new().unwrap();
        let old = Instant::now() - Duration::from_secs(5);
        let make_req = |id, start, blocks: Vec<u64>, started_at| {
            Arc::new(ActiveRequest {
                id,
                start,
                len: SEGMENT,
                blocks,
                started_at,
                first_byte_ms: AtomicU64::new(u64::MAX),
                last_byte_ms: AtomicU64::new(u64::MAX),
                bytes: AtomicU64::new(0),
                status: std::sync::atomic::AtomicU16::new(0),
                token: tokio_util::sync::CancellationToken::new(),
                cancel_reason: Mutex::new(None),
            })
        };
        let req1 = make_req(1, 0, vec![0, 1], old);
        let req2 = make_req(2, 2 * BLOCK, vec![2, 3], Instant::now());
        let req3 = make_req(3, 4 * BLOCK, vec![4, 5], Instant::now());
        pool.active.insert(1, req1.clone());
        pool.active.insert(2, req2.clone());
        pool.active.insert(3, req3.clone());
        pool.next_req_id = 4;
        {
            let mut s = shared.state.lock();
            for b in [0, 1] { s.owners.insert(b, 1); }
            for b in [2, 3] { s.owners.insert(b, 2); }
            for b in [4, 5] { s.owners.insert(b, 3); }
        }
        let _ = pool.tick(&shared, "http://127.0.0.1:1/dummy", "", size, limits(16));
        assert_eq!(*req3.cancel_reason.lock(), Some("preempt"));
        assert_eq!(*req1.cancel_reason.lock(), Some("stall"));
        assert_eq!(*req2.cancel_reason.lock(), None);
        assert!(pool.active.contains_key(&2));
        assert!(pool.active.contains_key(&4));
        assert_eq!(pool.active[&4].start, 0);
        {
            let mut s = shared.state.lock();
            pool.cancel_all("stopped", &mut s.owners);
        }
        drop(shared);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pool_403_concurrency_cap_lowers_limit_and_recovers() {
        let _dir_guard = shared_root_lock();
        let payload = Arc::new(make_pattern_payload(24 * 1024 * 1024));
        let total = payload.len();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        origin.set_nonblocking(true).unwrap();
        let url = format!("http://{}/cap-403.mkv", origin.local_addr().unwrap());
        let dir = root();
        let _ = fs::remove_dir_all(&dir);

        let stop_server = Arc::new(AtomicBool::new(false));
        let stop_srv = stop_server.clone();
        let concurrent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let saw_403 = Arc::new(AtomicBool::new(false));
        let saw_403_srv = saw_403.clone();
        let payload_srv = payload.clone();

        let server = thread::spawn(move || {
            let mut handles = Vec::new();
            while !stop_srv.load(Ordering::Acquire) {
                match origin.accept() {
                    Ok((mut s, _)) => {
                        let data = payload_srv.clone();
                        let conc = concurrent.clone();
                        let saw_403 = saw_403_srv.clone();
                        let stop = stop_srv.clone();
                        handles.push(thread::spawn(move || {
                            let _ = s.set_nonblocking(false);
                            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut buf = [0u8; 2048];
                            let n = s.read(&mut buf).unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            let text = String::from_utf8_lossy(&buf[..n]);
                            let Some((start, end)) = parse_http_range(&text, data.len()) else {
                                return;
                            };
                            let len = end - start + 1;
                            if start == 0 && len == STARTUP_BYTES {
                                let _ = write!(
                                    s,
                                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                    data.len()
                                );
                                let _ = s.write_all(&data[..len]);
                                return;
                            }
                            let active = conc.fetch_add(1, Ordering::AcqRel) + 1;
                            struct Dec(Arc<std::sync::atomic::AtomicUsize>);
                            impl Drop for Dec {
                                fn drop(&mut self) {
                                    self.0.fetch_sub(1, Ordering::AcqRel);
                                }
                            }
                            let _dec = Dec(conc.clone());

                            if active >= 3 {
                                saw_403.store(true, Ordering::Release);
                                let body = br#"{"success":false,"value":"file_rate_limited_captcha_required"}"#;
                                let _ = write!(
                                    s,
                                    "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                    body.len()
                                );
                                let _ = s.write_all(body);
                                return;
                            }

                            let _ = write!(
                                s,
                                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                data.len()
                            );
                            let mut pos = start;
                            let limit = end + 1;
                            while pos < limit && !stop.load(Ordering::Acquire) {
                                let take = (limit - pos).min(512 * 1024);
                                if s.write_all(&data[pos..pos + take]).is_err() {
                                    break;
                                }
                                pos += take;
                                thread::sleep(Duration::from_millis(15));
                            }
                        }));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            for h in handles {
                let _ = h.join();
            }
        });

        let session = Session::start_with_resume(&url, native_range_config(), false).unwrap();
        session.set_duration(1.5);
        let resp = ureq::get(&session.url).call().unwrap();
        let got = resp
            .into_body()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .unwrap();
        assert_eq!(got.len(), total);
        assert_eq!(got, *payload);
        assert_eq!(session.issue(), None);
        assert!(saw_403.load(Ordering::Acquire), "expected >=3rd connection 403");

        stop_server.store(true, Ordering::Release);
        drop(session);
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pool_persistent_403_rate_limit_maps_to_val_115_and_serves_cached_bytes() {
        let _dir_guard = shared_root_lock();
        let payload = Arc::new(make_pattern_payload(8 * 1024 * 1024));
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        origin.set_nonblocking(true).unwrap();
        let url = format!("http://{}/quota-403.mkv", origin.local_addr().unwrap());
        let dir = root();
        let _ = fs::remove_dir_all(&dir);

        let stop_server = Arc::new(AtomicBool::new(false));
        let stop_srv = stop_server.clone();
        let payload_srv = payload.clone();

        let server = thread::spawn(move || {
            let mut handles = Vec::new();
            while !stop_srv.load(Ordering::Acquire) {
                match origin.accept() {
                    Ok((mut s, _)) => {
                        let data = payload_srv.clone();
                        handles.push(thread::spawn(move || {
                            let _ = s.set_nonblocking(false);
                            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                            let mut buf = [0u8; 2048];
                            let n = s.read(&mut buf).unwrap_or(0);
                            if n == 0 {
                                return;
                            }
                            let text = String::from_utf8_lossy(&buf[..n]);
                            let Some((start, end)) = parse_http_range(&text, data.len()) else {
                                return;
                            };
                            let len = end - start + 1;
                            if start == 0 && len == STARTUP_BYTES {
                                let _ = write!(
                                    s,
                                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{end}/{}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
                                    data.len()
                                );
                                let _ = s.write_all(&data[..len]);
                                return;
                            }
                            let body = br#"{"success":false,"value":"file_rate_limited_captcha_required"}"#;
                            let _ = write!(
                                s,
                                "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = s.write_all(body);
                        }));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            for h in handles {
                let _ = h.join();
            }
        });

        let session = Session::start_with_resume(&url, native_range_config(), false).unwrap();
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline && session.issue().is_none() {
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(session.issue(), Some("VAL-115"));

        let mut cached_resp = ureq::get(&session.url)
            .header("Range", &format!("bytes=0-{}", STARTUP_BYTES - 1))
            .call()
            .unwrap();
        let mut cached_got = Vec::new();
        cached_resp
            .body_mut()
            .as_reader()
            .read_to_end(&mut cached_got)
            .unwrap();
        assert_eq!(cached_got, payload[..STARTUP_BYTES]);

        let err = ureq::get(&session.url)
            .header("Range", "bytes=1048576-1048600")
            .call()
            .unwrap_err();
        assert!(matches!(err, ureq::Error::StatusCode(422)));

        stop_server.store(true, Ordering::Release);
        drop(session);
        let _ = server.join();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn range_pool_403_respects_conn_cap_across_recovery() {
        let mut pool = RangePool::new().unwrap();
        let shared = Arc::new(Shared::default());
        let now = Instant::now();
        pool.active.insert(
            1,
            Arc::new(ActiveRequest {
                id: 1,
                start: 0,
                len: BLOCK,
                blocks: vec![0],
                started_at: now,
                first_byte_ms: AtomicU64::new(u64::MAX),
                last_byte_ms: AtomicU64::new(u64::MAX),
                bytes: AtomicU64::new(0),
                status: Default::default(),
                token: Default::default(),
                cancel_reason: Mutex::new(None),
            }),
        );
        pool.done_tx
            .send(RequestOutcome {
                id: 1,
                blocks: vec![0],
                bytes: 0,
                kind: OutcomeKind::Forbidden {
                    active_at_send: 4,
                    retry_after: None,
                    rate_limited: false,
                },
            })
            .unwrap();
        pool.drain_outcomes(&shared, now);
        assert_eq!(pool.conn_cap, 3);
        assert_eq!(pool.conn_limit, 3);
        pool.success_since_throttle = true;
        pool.maybe_recover_limit(now + THROTTLE_RECOVERY + Duration::from_secs(1));
        assert_eq!(pool.conn_limit, 3, "must not exceed 403-discovered conn_cap");
    }

    #[test]
    fn drive_handoff_retains_context_until_manual_paste() {
        let url = "https://drive.usercontent.google.com/download?id=test&confirm=t&uuid=fresh&at=a%3Ab";
        set_request_headers(url, RequestHeaders { referer: Some("https://example.org".into()),
            user_agent: Some("Mock".into()), ..Default::default() }).unwrap();
        assert_eq!(request_headers_for(url, url).unwrap().user_agent.as_deref(), Some("Mock"));
        let rotated = url.replace("fresh", "rotated");
        assert!(request_headers_for(&rotated, &rotated).is_none());
        clear_request_headers(url);
        assert!(request_headers_for(url, url).is_none());
    }

    #[test]
    fn request_headers_validate_and_scope_cookies_to_same_origin() {
        let url = "https://store-example.gofile.io/download/web/unit-test-1/video.mkv";
        clear_request_headers(url);
        assert!(validate_handoff_url("file:///tmp/a.mkv").is_err());
        assert!(validate_handoff_url("https://user:pass@example.com/a.mkv").is_err());
        assert!(set_request_headers(
            url,
            RequestHeaders {
                cookie: Some("a=b\r\nX-Injected: 1".into()),
                ..Default::default()
            }
        )
        .is_err());
        set_request_headers(
            url,
            RequestHeaders {
                cookie: Some("accountToken=abc".into()),
                referer: Some("https://gofile.io/".into()),
                origin: Some("https://gofile.io".into()),
                user_agent: Some("TestBrowser/1.0".into()),
            },
        )
        .unwrap();
        let same = request_headers_for(url, url).unwrap();
        assert_eq!(same.cookie.as_deref(), Some("accountToken=abc"));
        assert_eq!(same.referer.as_deref(), Some("https://gofile.io/"));
        let cross = request_headers_for(url, "https://cdn.other.example/video.mkv").unwrap();
        assert!(cross.cookie.is_none());
        assert_eq!(cross.referer.as_deref(), Some("https://gofile.io/"));
        clear_request_headers(url);
        assert!(request_headers_for(url, url).is_none());
    }
}

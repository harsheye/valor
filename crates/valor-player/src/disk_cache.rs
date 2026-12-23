//! A rolling, byte-addressable cache for finite HTTP files. mpv's native disk
//! cache is append-only and cannot be reused on reopen. Here the demuxer reads
//! through a private loopback endpoint and only keeps a small packet queue.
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

const BLOCK: u64 = 4 * 1024 * 1024;
#[derive(Clone, Copy)]
struct Limits {
    slots: usize,
    ahead: u64,
    ttl: Duration,
}

impl From<NetworkCache> for Limits {
    fn from(config: NetworkCache) -> Self {
        let c = config.normalized();
        // Reserve one percent for filesystem metadata and round down to whole blocks.
        let slots = c.disk_mb as u64 * 990_000 / BLOCK;
        let forward = ((slots * c.disk_forward_pct as u64 + 50) / 100).clamp(1, slots - 1);
        Self {
            slots: slots as usize,
            ahead: forward * BLOCK,
            ttl: Duration::from_secs(c.retention_minutes as u64 * 60),
        }
    }
}

const TICK: Duration = Duration::from_secs(2);

#[cfg(not(test))]
fn root() -> PathBuf {
    crate::service::valor_cache_root().join("playback-v1")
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
        if !valid_cache_key(&self.key)
            || self.size == 0
            || self.etag.chars().any(char::is_control)
            || self.last_modified.chars().any(char::is_control)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let body = format!(
            "v1\n{}\n{}\n{}\n{}\n{}",
            self.size,
            if self.ranges { "1" } else { "0" },
            self.key,
            self.etag,
            self.last_modified
        );
        let tmp = path.with_extension("meta.tmp");
        fs::write(&tmp, body)?;
        fs::rename(tmp, path)
    }
}

fn expire(dir: &Path, limits: Limits) -> io::Result<bool> {
    let _guard = lock(dir)?;
    let mut empty = true;
    let mut live_keys = std::collections::HashSet::new();
    // The directory mixes HTTP blocks and smaller ZIP pages.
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

/// A separate process can still observe the lease after the GUI crashes.
/// It never receives a media URL or a caller-supplied directory.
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
        // The helper outlives the UI. Pick up timer and capacity edits even
        // when no other video has been opened since the settings changed.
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
            // Release the worker lock before the final check to avoid missing a
            // concurrent session that started as the previous cache expired.
            drop(single);
            if dir.exists() && !matches!(expire(&dir, limits), Ok(true)) {
                start_cleanup();
            }
            return;
        }
        thread::sleep(TICK);
    }
}

/// Recover leftovers if both the app and the cleanup process were killed.
pub fn recover_on_startup() {
    if root().is_dir() {
        start_cleanup();
    }
}

fn start_cleanup() {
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

struct Store {
    _guard: File,
    dir: PathBuf,
    key: String,
    meta_path: Option<PathBuf>,
    sizes: BTreeMap<u64, u64>,
    older: Vec<PathBuf>,
    limits: Limits,
    heartbeat: Instant,
}

impl Store {
    fn open(dir: PathBuf, key: String, limits: Limits) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let guard = lock_wait(&dir, Duration::from_secs(2))?;
        let mut store = Self {
            _guard: guard,
            dir,
            key,
            meta_path: None,
            sizes: BTreeMap::new(),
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
    // An EOF index probe can put the reader inside a retained tail. Only a
    // continuous prefix from byte zero proves the whole file is available.
    fn initial_request(&self, offset: u64, size: u64, ranges: bool) -> u64 {
        if !ranges || !self.sizes.contains_key(&0) {
            return 0;
        }
        let gap = self.next_gap(offset);
        if gap >= size { self.next_gap(0).min(size) } else { gap }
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
    fn median_block(&self) -> Option<u64> {
        let count = self.sizes.len();
        (count > 0).then(|| *self.sizes.keys().nth(count / 2).unwrap())
    }
    #[cfg(test)]
    fn append(&mut self, pos: u64, bytes: &[u8]) -> io::Result<()> {
        self.append_near(pos, bytes, None)
    }
    fn append_near(&mut self, pos: u64, bytes: &[u8], anchor: Option<u64>) -> io::Result<()> {
        let i = pos / BLOCK;
        if !self.sizes.contains_key(&i) {
            while self.sizes.len() + self.older.len() >= self.limits.slots {
                if let Some(path) = self.older.pop() {
                    fs::remove_file(path)?;
                } else {
                    let target = anchor.unwrap_or(i);
                    let pin_header = self.limits.slots >= 8 && self.sizes.len() > 2;
                    let victim = *self
                        .sizes
                        .keys()
                        .filter(|&&k| k != i && (!pin_header || k != 0))
                        .max_by_key(|k| k.abs_diff(target))
                        .ok_or(io::ErrorKind::StorageFull)?;
                    fs::remove_file(self.path(victim))?;
                    self.sizes.remove(&victim);
                }
            }
        }
        let offset = pos % BLOCK;
        if self.sizes.get(&i).copied().unwrap_or(0) != offset || bytes.len() as u64 > BLOCK - offset
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(i))?;
        file.write_all(bytes)?;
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
            self.touch();
        }
    }
}

pub(crate) struct PageCache {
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
        let cache = Self::open_in(dir, meta, key, total_size, etag, page_size, limits).ok()?;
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
        let _ = manifest.save(&cache.meta_path);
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

    // A second entry can share this directory lease. Only the active cache
    // owns the budget and can evict pages from the staged entry.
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
            let meta = meta_path(&self.dir, &blake3::hash(identity.as_bytes()).to_hex().to_string());
            let manifest = Manifest {
                key: key.clone(), size, ranges: true,
                etag: etag.chars().filter(|c| !c.is_control()).collect(),
                last_modified: String::new(),
            };
            let valid = Manifest::load(&meta).as_ref() == Some(&manifest);
            let Ok(guard) = self._guard.try_clone() else { return false };
            let mut staged = Box::new(Self {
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
            let _ = manifest.save(&staged.meta_path);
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
        if staged.meta_path != meta_path(&self.dir, &blake3::hash(identity.as_bytes()).to_hex().to_string()) {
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
        // Reclaim old files and excess history only. The current forward
        // window and configured backward share remain available.
        let budget = self.limits.slots as u64 * BLOCK;
        let mut used = self.pages.values().sum::<u64>() + self.older.iter().map(|(_, n)| n).sum::<u64>()
            + self.staged.as_ref().unwrap().pages.values().sum::<u64>() + bytes;
        while used > budget {
            if let Some((file, n)) = self.older.pop() {
                let _ = fs::remove_file(file);
                used -= n;
            } else if let Some((&index, _)) = self.pages.first_key_value().filter(|(i, _)| **i * self.page_size < focus) {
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

    fn trim(&mut self, focus: u64, incoming: u64) {
        let budget = self.limits.slots as u64 * BLOCK;
        let mut used = incoming + self.staged.as_ref().map_or(0, |s| s.pages.values().sum::<u64>()) + self.pages.values().sum::<u64>()
            + self.older.iter().map(|(_, n)| n).sum::<u64>();
        while used > budget {
            if let Some((path, bytes)) = self.older.pop() {
                let _ = fs::remove_file(path);
                used -= bytes;
            } else if let Some(stage) = self.staged.as_mut().filter(|s| !s.pages.is_empty()) {
                let (index, bytes) = stage.pages.pop_last().unwrap();
                let _ = fs::remove_file(stage.path(index));
                used -= bytes;
            } else if let Some(&victim) = self.pages.keys().max_by_key(|&&index| {
                let pos = index * self.page_size;
                let allowance = if pos >= focus { self.limits.ahead } else { budget.saturating_sub(self.limits.ahead) };
                pos.abs_diff(focus) as u128 * budget as u128 / allowance.max(1) as u128
            }) {
                let _ = fs::remove_file(self.path(victim));
                used -= self.pages.remove(&victim).unwrap();
            } else {
                break;
            }
        }
    }

    pub fn discard_on_drop(&mut self) {
        self.discard_on_drop = true;
        if let Some(stage) = self.staged.as_mut() { stage.discard_on_drop = true; }
    }

    pub fn read(&mut self, base: u64) -> Option<Vec<u8>> {
        if base % self.page_size != 0 || base >= self.total_size {
            return None;
        }
        let index = base / self.page_size;
        let expected = *self.pages.get(&index)?;
        let data = fs::read(self.path(index)).ok()?;
        if data.len() as u64 != expected {
            self.pages.remove(&index);
            return None;
        }
        if self.heartbeat.elapsed() > Duration::from_secs(10) {
            self.touch();
        }
        Some(data)
    }

    pub fn write(&mut self, base: u64, data: &[u8], focus: u64) {
        if base % self.page_size != 0 || base >= self.total_size {
            return;
        }
        let expected = self.page_size.min(self.total_size - base);
        if data.len() as u64 != expected {
            return;
        }
        let index = base / self.page_size;
        if !self.pages.contains_key(&index) {
            self.trim(focus, expected);
        }
        let dest = self.path(index);
        let tmp = self.dir.join(format!("{}{index}.part.tmp", self.key));
        if fs::write(&tmp, data).is_ok() && fs::rename(&tmp, &dest).is_ok() {
            self.pages.insert(index, expected);
            if self.heartbeat.elapsed() > Duration::from_secs(10) {
                self.touch();
            }
        } else {
            let _ = fs::remove_file(tmp);
        }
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
    ranges: bool,
    resuming: bool,
    resume_deadline: Option<Instant>,
    failed: bool,
    issue: Option<&'static str>,
    redirect: Option<String>,
    handshake_failed: bool,
    warm_manifest: Option<Manifest>,
    frontier: u64,
}
#[derive(Default)]
struct Shared {
    meter: crate::transfer::Meter,
    stopped: AtomicBool,
    reader: AtomicU64,
    // Only inspect media being served to mpv when a single PGS track is selected.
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
        let store = self.shared.state.lock().store.take();
        drop(store);
    }
}

impl Session {
    #[cfg(test)]
    pub fn start(url: &str, config: NetworkCache) -> Option<Self> {
        Self::start_with_resume(url, config, false)
    }

    pub fn start_with_resume(url: &str, config: NetworkCache, resuming: bool) -> Option<Self> {
        // ZIP and torrent proxies already translate seeks and must never be prefetched to EOF.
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
        let url_hash = blake3::hash(url.as_bytes()).to_hex().to_string();
        let dir = root();
        let meta = meta_path(&dir, &url_hash);
        {
            let mut s = shared.state.lock();
            s.resuming = resuming;
            // An index probe near EOF is not proof the resume seek succeeded.
            // Bound the guard even when opening fails before FileLoaded.
            if resuming {
                s.resume_deadline = Some(Instant::now() + Duration::from_secs(70));
            }
            // Instant cache-first open: expose cached bytes to mpv immediately
            // while the remote handshake validates in the background.
            if let Some(manifest) = config.disk_enabled.then(|| Manifest::load(&meta)).flatten() {
                if let Ok(mut store) = Store::open(dir.clone(), manifest.key.clone(), limits) {
                    if !store.sizes.is_empty() {
                        store.meta_path = Some(meta.clone());
                        s.size = manifest.size;
                        s.ranges = manifest.ranges;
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
                if download(&shared, &original, &dir, &meta, limits, config.disk_enabled).is_err() {
                    let mut s = shared.state.lock();
                    if s.warm_manifest.is_some() || s.store.is_some() {
                        s.handshake_failed = true;
                    } else {
                        s.failed = true;
                    }
                    shared.wake.notify_all();
                }
            })
            .ok()?;
        Some(session)
    }

    pub(crate) fn pgs_margin_percent(&self) -> f64 {
        self.shared.measure_pgs.store(true, Ordering::Relaxed);
        self.shared.pgs_margin.load(Ordering::Relaxed) as f64 / 100.
    }

    pub(crate) fn transfer(&self) -> Option<crate::TransferStats> {
        // A failed handshake can redirect mpv to the upstream URL.
        (!self.shared.state.lock().failed).then(|| self.shared.meter.stats())
    }

    pub fn issue(&self) -> Option<&'static str> {
        self.shared.state.lock().issue
    }

    pub fn finish_resume(&self) {
        let mut s = self.shared.state.lock();
        if s.resuming {
            s.resume_deadline = Some(Instant::now() + Duration::from_secs(2));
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

    pub fn sequential_window(&self, duration: f64) -> Option<(f64, f64)> {
        let s = self.shared.state.lock();
        if s.ranges || s.failed || s.size == 0 || duration <= 0. || !duration.is_finite() {
            return None;
        }
        let store = s.store.as_ref()?;
        // An interrupted download can leave a gap between the new prefix and
        // an older retained tail. Expose only the contiguous window.
        let mut first = s.frontier.saturating_sub(1) / BLOCK;
        while first > 0 && store.sizes.get(&(first - 1)) == Some(&BLOCK) {
            first -= 1;
        }
        let time = |b: u64| duration * b as f64 / s.size as f64;
        Some((time(first * BLOCK), time(s.frontier)))
    }
}

fn serve(mut stream: TcpStream, shared: &Shared, route: &str, url: &str) -> io::Result<()> {
    // The accept loop polls, but each client has its own blocking worker.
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
        if state.issue.is_some() {
            drop(state);
            return stream.write_all(b"HTTP/1.1 422 Unprocessable Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        let target = state.redirect.clone();
        let url = target.as_deref().unwrap_or(url);
        drop(state);
        return write!(stream,"HTTP/1.1 307 Temporary Redirect\r\nLocation: {url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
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
    let generation = shared.reader.fetch_add(1, Ordering::AcqRel) + 1;
    let mut block = vec![0; 128 * 1024];
    while pos < end
        && !shared.stopped.load(Ordering::Acquire)
        && shared.reader.load(Ordering::Acquire) == generation
    {
        let mut s = shared.state.lock();
        s.offset = pos;
        let Some(store) = &s.store else { break };
        let len = (end - pos).min(block.len() as u64) as usize;
        let n = store.read(pos, &mut block[..len])?;
        if n == 0 {
            if s.failed || s.handshake_failed || (!s.ranges && pos < s.frontier) {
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

// Matroska stores PGS segments inline. A single-object presentation followed
// by a single window gives the authored bottom inset in canvas coordinates.
// Ignore signs, multi-window layouts and incomplete packets. Units are 0.01%.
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
        blake3::hash(format!("{url}\n{size}\n{etag}\n{last_modified}").as_bytes()).to_hex()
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

fn validate_range_response(
    response: &ureq::http::Response<ureq::Body>,
    write_at: u64,
    size: u64,
    validator: &str,
) -> bool {
    response.status().as_u16() == 206
        && (validator.is_empty()
            || response.headers().get("etag").and_then(|v| v.to_str().ok()) == Some(validator))
        && response
            .headers()
            .get("content-range")
            .and_then(|s| s.to_str().ok())
            .and_then(|s| parse_content_range_size(s, write_at)) == Some(size)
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

// Only try the public direct counterpart of a plain GoFile download URL.
// Never rewrite a signed query, send cookies, or guess a file from a folder ID.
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

fn resolve_page(
    history: &[ureq::http::Uri],
    request: impl FnOnce(&str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(String, ureq::http::Response<ureq::Body>), &'static str> {
    // A referral may pass through the file host before landing on HTML.
    let candidate = history
        .iter()
        .rev()
        .find_map(|uri| direct_candidate(&uri.to_string()))
        .ok_or("VAL-114")?;
    let media = request(&candidate).map_err(|err| match err {
        ureq::Error::StatusCode(401 | 403) => "VAL-102",
        _ => "VAL-114",
    })?;
    let mime = media_type(&media);
    if matches!(media.status().as_u16(), 200 | 206)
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

pub(crate) fn media_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn direct_runtime() -> Option<&'static tokio::runtime::Runtime> {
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

fn direct_http_client() -> Option<reqwest::Client> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .ok()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(25))
        .build()
        .ok()
}

/// First two connections prioritize the earliest missing blocks closest to
/// playback; additional connections stripe every 60s (or `stride_blocks`).
fn direct_targets(
    start_block: u64,
    end_block: u64,
    stride_blocks: u64,
    count: usize,
    running: &std::collections::HashSet<u64>,
    mut cached: impl FnMut(u64) -> bool,
) -> Vec<u64> {
    let mut result = Vec::new();
    let stride = stride_blocks.max(1);
    let mut priority_running = 0usize;
    let mut b = start_block;
    while b < end_block && result.len() < count {
        if cached(b) {
            b += 1;
            continue;
        }
        if running.contains(&b) {
            priority_running += 1;
        } else if priority_running + result.len() < 2 {
            result.push(b);
        } else {
            break;
        }
        if priority_running + result.len() >= 2 {
            break;
        }
        b += 1;
    }
    let mut stripe = start_block;
    while stripe < end_block && result.len() < count {
        let limit = stripe.saturating_add(stride).min(end_block);
        if !(stripe..limit).any(|x| running.contains(&x) || result.contains(&x)) {
            let mut b = stripe;
            while b < limit && cached(b) {
                b += 1;
            }
            if b < limit {
                result.push(b);
            }
        }
        stripe = limit;
    }
    let mut b = start_block;
    while result.len() < count && b < end_block {
        if !running.contains(&b) && !result.contains(&b) && !cached(b) {
            result.push(b);
        }
        b += 1;
    }
    result
}

const DIRECT_CONNECTIONS: usize = 16;
const BOUNDED_RANGE_CHUNK: u64 = 8 * 1024 * 1024;

struct DirectPool {
    client: reqwest::Client,
    epoch: Arc<std::sync::atomic::AtomicU64>,
    token: tokio_util::sync::CancellationToken,
    running: Arc<parking_lot::Mutex<std::collections::HashSet<u64>>>,
    retry: Arc<parking_lot::Mutex<std::collections::BTreeMap<u64, Instant>>>,
    workers: usize,
    sample: Option<Instant>,
    last_focus_block: Option<u64>,
}

impl DirectPool {
    fn new() -> Option<Self> {
        Some(Self {
            client: direct_http_client()?,
            epoch: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            token: tokio_util::sync::CancellationToken::new(),
            running: Default::default(),
            retry: Default::default(),
            workers: 2,
            sample: None,
            last_focus_block: None,
        })
    }

    fn cancel_all(&mut self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.token.cancel();
        self.token = tokio_util::sync::CancellationToken::new();
        self.running.lock().clear();
        self.retry.lock().clear();
        self.last_focus_block = None;
    }

    fn adjust(&mut self, now: Instant) {
        self.workers = self.workers.max(2);
        if now.duration_since(*self.sample.get_or_insert(now)) >= Duration::from_secs(1) {
            self.sample = Some(now);
            self.workers = (self.workers * 2).min(DIRECT_CONNECTIONS - 1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn schedule(
        &mut self,
        shared: &Arc<Shared>,
        source: &str,
        validator: &str,
        size: u64,
        offset: u64,
        ahead: u64,
        primary_block: u64,
    ) {
        let Some(rt) = direct_runtime() else { return };
        let focus_block = offset / BLOCK;
        if self
            .last_focus_block
            .is_some_and(|last| last.abs_diff(focus_block) > 2)
        {
            self.cancel_all();
        }
        self.last_focus_block = Some(focus_block);
        let now = Instant::now();
        self.retry.lock().retain(|_, until| *until > now);
        self.adjust(now);
        let active = self.running.lock().len();
        let avail = self.workers.saturating_sub(active);
        if avail == 0 {
            return;
        }
        let end_block = offset.saturating_add(ahead).min(size).div_ceil(BLOCK);
        // Approximate 60s stride using observed transfer rate when available.
        let bps = shared.meter.stats().bytes_per_second;
        let stride_blocks = if bps > 0 {
            (bps.saturating_mul(60) / BLOCK).max(1)
        } else {
            4
        };
        let mut running = self.running.lock();
        let retry = self.retry.lock();
        let blocks = {
            let s = shared.state.lock();
            let Some(store) = s.store.as_ref() else {
                return;
            };
            direct_targets(focus_block, end_block, stride_blocks, avail, &running, |b| {
                b == primary_block
                    || retry.contains_key(&b)
                    || store.sizes.get(&b).copied().unwrap_or(0)
                        >= BLOCK.min(size.saturating_sub(b * BLOCK))
            })
        };
        drop(retry);
        let epoch_val = self.epoch.load(Ordering::Acquire);
        for b in blocks {
            let block_start = b * BLOCK;
            let block_len = BLOCK.min(size.saturating_sub(block_start));
            if block_len == 0 {
                continue;
            }
            running.insert(b);
            let client = self.client.clone();
            let url = source.to_owned();
            let validator = validator.to_owned();
            let shared = shared.clone();
            let epoch = self.epoch.clone();
            let stop = self.token.clone();
            let running_ref = self.running.clone();
            let retry_ref = self.retry.clone();
            rt.spawn(async move {
                let res = tokio::select! {
                    biased;
                    _ = stop.cancelled() => Err(io::ErrorKind::Interrupted),
                    r = fetch_direct_block(&client, &url, &validator, block_start, block_len, size, &shared, &epoch, epoch_val) => r,
                };
                if epoch.load(Ordering::Acquire) == epoch_val {
                    running_ref.lock().remove(&b);
                    if res.is_err() {
                        retry_ref.lock().insert(b, Instant::now() + Duration::from_secs(5));
                    }
                }
            });
        }
    }
}

impl Drop for DirectPool {
    fn drop(&mut self) {
        self.cancel_all();
    }
}

#[allow(clippy::too_many_arguments)]
async fn fetch_direct_block(
    client: &reqwest::Client,
    url: &str,
    validator: &str,
    start: u64,
    len: u64,
    size: u64,
    shared: &Arc<Shared>,
    epoch: &Arc<std::sync::atomic::AtomicU64>,
    epoch_val: u64,
) -> Result<(), io::ErrorKind> {
    let end = start + len - 1;
    let range = format!("bytes={start}-{end}");
    let mut attempt = 0u32;
    let mut response = loop {
        let mut req = client
            .get(url)
            .header("Accept-Encoding", "identity")
            .header("Range", &range);
        if !validator.is_empty() {
            req = req.header("If-Match", validator);
        }
        match tokio::time::timeout(Duration::from_secs(15), req.send()).await {
            Ok(Ok(r)) if r.status().as_u16() == 206 => break r,
            Ok(Ok(r)) if r.status().as_u16() == 403 && attempt < 2 => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt))).await;
            }
            _ => return Err(io::ErrorKind::ConnectionAborted),
        }
    };
    let ok_range = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| parse_content_range_size(v, start))
        == Some(size);
    if !ok_range {
        return Err(io::ErrorKind::InvalidData);
    }
    let mut data = Vec::with_capacity(len as usize);
    while data.len() < len as usize {
        if shared.stopped.load(Ordering::Acquire) || epoch.load(Ordering::Acquire) != epoch_val {
            return Err(io::ErrorKind::Interrupted);
        }
        let chunk = response
            .chunk()
            .await
            .map_err(|_| io::ErrorKind::ConnectionReset)?
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        let need = len as usize - data.len();
        let take = chunk.len().min(need);
        shared.meter.record(take);
        data.extend_from_slice(&chunk[..take]);
    }
    if shared.stopped.load(Ordering::Acquire) || epoch.load(Ordering::Acquire) != epoch_val {
        return Err(io::ErrorKind::Interrupted);
    }
    let mut s = shared.state.lock();
    let offset = s.offset;
    let Some(store) = s.store.as_mut() else {
        return Err(io::ErrorKind::Interrupted);
    };
    let block = start / BLOCK;
    let existing = store.sizes.get(&block).copied().unwrap_or(0);
    if existing < len {
        let _ = store.append_near(start + existing, &data[existing as usize..], Some(offset / BLOCK));
        shared.wake.notify_all();
    }
    Ok(())
}

fn download(shared: &Arc<Shared>, url: &str, dir: &Path, meta: &Path, limits: Limits, disk: bool) -> io::Result<()> {
    use ureq::ResponseExt;
    let agent = media_agent();
    let mut source = url.to_owned();
    let mut bounded_ranges = false;
    let mut open = |at: u64, startup: bool| {
        let request = |target: &str, end: Option<u64>| {
            let range = match end {
                Some(e) => format!("bytes={at}-{e}"),
                None => format!("bytes={at}-"),
            };
            agent.get(target)
                .config().save_redirect_history(true).build()
                .header("Accept-Encoding", "identity")
                .header("Range", range)
                .call()
        };
        let reject = |code| {
            let mut state = shared.state.lock();
            if state.store.is_none() || code == "VAL-115" {
                state.issue = Some(code);
            }
            io::Error::from(io::ErrorKind::Unsupported)
        };
        // Keep the same local socket open while a cold origin becomes ready.
        // Retry at the requested byte, including partially cached resumes.
        // Some CDN/Drive workers return 403 (downloadQuotaExceeded) on
        // open-ended ranges while serving bounded byte ranges normally.
        let started = Instant::now();
        let mut delays = [400, 800, 1600, 3000, 4000].into_iter();
        let mut forbidden_retries = 0u32;
        let mut response = loop {
            let req_end = bounded_ranges.then(|| at.saturating_add(BOUNDED_RANGE_CHUNK - 1));
            match request(&source, req_end) {
                Ok(r) => break r,
                Err(ureq::Error::StatusCode(401)) => return Err(reject("VAL-102")),
                Err(ureq::Error::StatusCode(403)) if forbidden_retries < 3 => {
                    forbidden_retries += 1;
                    bounded_ranges = true;
                    let deadline = Instant::now() + Duration::from_millis(250 * u64::from(forbidden_retries));
                    let mut state = shared.state.lock();
                    while Instant::now() < deadline {
                        if shared.stopped.load(Ordering::Acquire) {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        shared.wake.wait_until(&mut state, deadline);
                    }
                }
                Err(ureq::Error::StatusCode(403)) => return Err(reject("VAL-102")),
                Err(ureq::Error::StatusCode(404 | 410)) => return Err(reject("VAL-104")),
                Err(ureq::Error::StatusCode(429)) => return Err(reject("VAL-115")),
                Err(ureq::Error::StatusCode(400..=407 | 409..=499)) =>
                    return Err(io::ErrorKind::Unsupported.into()),
                Err(_) if startup && started.elapsed() < Duration::from_secs(15) => {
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
                Err(_) => return Err(io::ErrorKind::ConnectionAborted.into()),
            }
        };
        if matches!(media_type(&response).as_str(), "text/html" | "application/xhtml+xml") {
            let history = response.get_redirect_history().unwrap_or_default();
            (source, response) = resolve_page(history, |target| request(target, None)).map_err(reject)?;
            // Retain the selected URL if the disk store cannot open or length is unknown.
            shared.state.lock().redirect = Some(source.clone());
        }
        if !disk {
            // Pass the validated source to mpv without writing a cache file.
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

    // If the entire file is already cached on disk, skip fetching a body and
    // run only a lightweight header check (keeping cached playback alive if HEAD fails).
    let (mut response, mut at, mut size, mut ranges, mut validator) =
        if let Some(ref m) = warm.as_ref().filter(|m| m.ranges && initial_at >= m.size) {
            if let Ok(head) = agent.head(url).header("Accept-Encoding", "identity").call() {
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
                    shared.wake.notify_all();
                    drop(s);
                    heartbeat_until_stopped(shared);
                    return Ok(());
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
            shared.wake.notify_all();
        } else {
            // Release any prior warm store lock before reopening under the new key.
            if warm.is_some() {
                let old = shared.state.lock().store.take();
                drop(old);
            }
            let mut store = Store::open(dir.to_path_buf(), key, limits)?;
            store.meta_path = Some(meta.to_path_buf());
            let _ = manifest.save(meta);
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
            shared.wake.notify_all();
        }
    }
    let mut buf = vec![0; 128 * 1024];
    let mut connected = true;
    let max_failures = if ranges { 10 } else { 3 };
    let mut failures: u32 = 0;
    let mut retry_at: Option<Instant> = None;
    let mut last_offset = u64::MAX;
    let pool_source = shared.state.lock().redirect.clone().unwrap_or_else(|| url.to_owned());
    let mut pool = if ranges { DirectPool::new() } else { None };
    let mut reader = response.body_mut().as_reader();
    while !shared.stopped.load(Ordering::Acquire) {
        let mut s = shared.state.lock();
        if s.resuming && s.resume_deadline.is_some_and(|t| Instant::now() >= t) {
            s.resuming = false;
            s.resume_deadline = None;
        }
        let offset = s.offset;
        if offset / BLOCK != last_offset / BLOCK {
            failures = 0;
            retry_at = None;
            last_offset = offset;
        }
        let guard_resume = s.ranges && s.resuming;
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
        let ahead = if guard_resume && !store.sizes.is_empty() {
            limits.ahead.min(2 * BLOCK)
        } else {
            limits.ahead
        };
        let gap = store.next_gap(offset);
        if gap >= size || gap >= offset.saturating_add(ahead) {
            shared.wake.wait_for(&mut s, Duration::from_millis(250));
            continue;
        }
        let write_at = if ranges {
            let index = gap / BLOCK;
            index * BLOCK + store.sizes.get(&index).copied().unwrap_or(0)
        } else if connected {
            at
        } else {
            0
        };
        let cached = store.next_gap(write_at);
        drop(s);
        if ranges {
            if let Some(p) = pool.as_mut() {
                p.schedule(shared, &pool_source, &validator, size, offset, ahead, write_at / BLOCK);
            }
        }
        if !connected || at != write_at {
            match open(write_at, false) {
                Ok(resp) => {
                    if ranges {
                        if !validate_range_response(&resp, write_at, size, &validator) {
                            return Err(io::ErrorKind::InvalidData.into());
                        }
                    } else if resp.status().as_u16() != 200
                        || (!validator.is_empty()
                            && resp.headers().get("etag").and_then(|v| v.to_str().ok())
                                != Some(validator.as_str()))
                    {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    response = resp;
                    reader = response.body_mut().as_reader();
                    at = write_at;
                    connected = true;
                }
                Err(error) if shared.state.lock().issue.is_some() => return Err(error),
                Err(_) => {
                    connected = false;
                    failures = failures.saturating_add(1);
                    if failures >= max_failures {
                        return Err(io::ErrorKind::ConnectionAborted.into());
                    }
                    let delay_ms = (250u64 << failures.min(3)).min(2000);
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
        if cached > at {
            len = len.min(cached - at);
        }
        if len == 0 {
            connected = false;
            failures = failures.saturating_add(1);
            if failures >= max_failures {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            continue;
        }
        let n = match reader.read(&mut buf[..len as usize]) {
            Ok(0) => {
                connected = false;
                failures = failures.saturating_add(1);
                if failures >= max_failures {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let delay_ms = (250u64 << failures.min(3)).min(2000);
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
                let delay_ms = (250u64 << failures.min(3)).min(2000);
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
        shared.meter.record(n);
        failures = 0;
        let mut s = shared.state.lock();
        let anchor = if s.ranges && s.resuming {
            s.store.as_ref().and_then(Store::median_block)
        } else {
            None
        };
        let Some(store) = s.store.as_mut() else { break };
        if cached == at {
            store.append_near(at, &buf[..n], anchor)?;
        }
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
    fn direct_targets_prioritize_first_two_blocks_and_stripe() {
        let running = std::collections::HashSet::new();
        let jobs = direct_targets(0, 12, 4, 3, &running, |_| false);
        assert_eq!(jobs, vec![0, 1, 4]);
        let mut busy = std::collections::HashSet::new();
        busy.insert(0);
        let next = direct_targets(0, 12, 4, 2, &busy, |_| false);
        assert_eq!(next, vec![1, 4]);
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
        let denied = resolve_page(&history, |_| Err(ureq::Error::StatusCode(403)));
        assert!(matches!(denied, Err("VAL-102")));
    }

    #[test]
    fn referral_redirect_to_media_preserves_bytes() {
        let _guard = shared_root_lock();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/referral", listener.local_addr().unwrap());
        thread::spawn(move || {
            for reply in [
                "302 Found\r\nLocation: /video.mkv\r\nContent-Length: 0\r\n\r\n",
                "206 Partial Content\r\nContent-Range: bytes 0-3/4\r\nContent-Type: video/x-matroska\r\nContent-Length: 4\r\n\r\ntest",
            ] {
                let (mut conn, _) = listener.accept().unwrap();
                let mut buf = [0; 2048];
                let _ = conn.read(&mut buf).unwrap();
                write!(conn, "HTTP/1.1 {reply}").unwrap();
            }
        });
        let session = Session::start(&url, NetworkCache::default()).unwrap();
        let response = ureq::get(&session.url).call().unwrap();
        assert_eq!(response.into_body().read_to_vec().unwrap(), b"test");
        assert_eq!(session.issue(), None);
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
    fn zip_staged_pages_yield_to_playback_and_share_one_lease() {
        let dir = test_dir();
        let page = BLOCK / 2;
        let limits = Limits { slots: 1, ahead: page, ..limits(1) };
        let mut cache = PageCache::open_in(dir.clone(), meta_path(&dir, "now"),
            "now-".into(), 4 * page, "v1", page, limits).unwrap();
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
        let mut cache = PageCache::open_in(dir.clone(), meta.clone(), "split-".into(),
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
        let mut cache = PageCache::open_in(dir.clone(), meta.clone(), key.clone(), total_size, "\"e1\"", page_size, limits(4)).unwrap();
        cache.write(0, b"01234567", 0);
        cache.write(16, b"6789", 16);
        assert!(expire(&dir, limits(4)).is_err());
        drop(cache);
        assert!(!expire(&dir, limits(4)).unwrap());

        let mut reopened = PageCache::open_in(dir.clone(), meta.clone(), key.clone(), total_size, "\"e1\"", page_size, limits(4)).unwrap();
        assert_eq!(reopened.read(0).as_deref(), Some(&b"01234567"[..]));
        assert_eq!(reopened.read(16).as_deref(), Some(&b"6789"[..]));
        assert!(reopened.read(8).is_none());
        drop(reopened);

        for (_, path) in blocks(&dir).unwrap() {
            File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - limits(4).ttl).unwrap();
        }
        File::options().write(true).open(&meta).unwrap().set_modified(SystemTime::now() - limits(4).ttl).unwrap();
        assert!(expire(&dir, limits(4)).unwrap());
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
        let mut store = Store::open(dir.clone(), "b-".into(), limits(3)).unwrap();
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
        manifest.save(&meta).unwrap();
        assert_eq!(Manifest::load(&meta), Some(manifest));
        assert!(!valid_cache_key("../escape-"));
        assert!(!valid_cache_key("no_dash"));
        // Orphaned manifest (no matching .part files) is removed on expire().
        assert!(expire(&dir, limits(4)).unwrap());
        assert!(!meta.exists());
        // Live manifest with a matching .part file is retained.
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
    fn warm_cache_serves_bytes_immediately_before_remote_handshake() {
        let _dir_guard = shared_root_lock();
        // Bind a mock origin that deliberately stalls before replying.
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
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock()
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

    #[test]
    fn download_retries_cold_origin_and_resumes_after_mid_stream_drop() {
        let _dir_guard = shared_root_lock();
        let origin = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin_addr = origin.local_addr().unwrap();
        let url = format!("http://{origin_addr}/resilient.bin");
        let payload: Vec<u8> = (0..1024).map(|i| (i % 251) as u8).collect();
        let expected = payload.clone();
        let total = payload.len() as u64;
        let dir = root();
        let _ = fs::remove_dir_all(&dir);

        let server = thread::spawn(move || {
            let mut req_num = 0;
            while req_num < 4 {
                let Ok((mut s, _)) = origin.accept() else { break };
                req_num += 1;
                let mut req = [0u8; 1024];
                let n = s.read(&mut req).unwrap_or(0);
                let text = String::from_utf8_lossy(&req[..n]);
                let start = text
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case("Range"))
                    .and_then(|(_, v)| v.trim().strip_prefix("bytes=")?.split_once('-'))
                    .and_then(|(a, _)| a.parse::<usize>().ok())
                    .unwrap_or(0);
                let end = payload.len() - 1;
                if req_num <= 2 {
                    assert_eq!(start, 0);
                    write!(s, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                    continue;
                }
                if req_num == 3 {
                    // Send only the first 300 bytes and drop the connection abruptly.
                    let slice = &payload[start..start + 300];
                    let _ = write!(
                        s,
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload.len() - start
                    );
                    let _ = s.write_all(slice);
                } else {
                    assert_eq!(start, 300);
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

        let session = Session::start_with_resume(&url, NetworkCache::default(), false).unwrap();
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
        let mut store = Store::open(dir.clone(), "a-".into(), limits(4)).unwrap();
        for index in 10..14 {
            store.append(index * BLOCK, b"cached").unwrap();
        }
        let anchor = store.median_block();
        store.append_near(0, b"header", anchor).unwrap();
        // Only one edge block should be evicted to fit the header probe.
        assert_eq!(blocks(&dir).unwrap().len(), 4);
        assert!(store.sizes.contains_key(&0));
        assert!(store.sizes.contains_key(&11));
        assert!(store.sizes.contains_key(&12));
        drop(store);
        fs::remove_dir_all(dir).unwrap();
    }
}

//! Background media downloads. The caller owns the unpublished staging file.
use crate::disk_cache::{direct_candidate, media_agent, media_type};
use parking_lot::Mutex;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    sync::atomic::{AtomicBool, Ordering},
};
use ureq::{http::Response, Body, ResponseExt};

type Result<T> = std::result::Result<T, &'static str>;
const INCOMPLETE: &str = "Incomplete download. Try again.";
const CANCELLED: &str = "Download cancelled";
const RANGE: &str = "Range unavailable";
const NOT_MEDIA: &str = "This link is not a downloadable media file";
const CONNECTION: &str = "Cannot connect to media server";
const WRITE: &str = "Cannot save file. Check free space and permissions.";

fn header<'a>(r: &'a Response<Body>, key: &str) -> &'a str {
    r.headers()
        .get(key)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

fn get(
    agent: &ureq::Agent,
    url: &str,
    range: Option<(u64, u64)>,
    validator: &str,
) -> Result<Response<Body>> {
    let mut req = agent.get(url).header("Accept-Encoding", "identity");
    if let Some((start, end)) = range {
        req = req.header("Range", format!("bytes={start}-{end}"));
        if !validator.is_empty() {
            req = req.header("If-Range", validator);
        }
    }
    let response = req.call().map_err(|e| match e {
        ureq::Error::StatusCode(401) => "Download access denied",
        ureq::Error::StatusCode(403) if range.is_some() => RANGE,
        ureq::Error::StatusCode(403) => "Download access denied",
        ureq::Error::StatusCode(429) => "Download rate limited. Try later.",
        ureq::Error::StatusCode(416 | 400 | 501 | 503) if range.is_some() => RANGE,
        _ => CONNECTION,
    })?;
    let mime = media_type(&response);
    if mime.starts_with("text/")
        || mime.contains("html")
        || mime.contains("json")
        || mime.contains("mpegurl")
        || mime.contains("dash+xml")
        || mime.contains("xml")
        || !matches!(header(&response, "content-encoding"), "" | "identity")
    {
        return Err(NOT_MEDIA);
    }
    Ok(response)
}

/// Reserve bandwidth for the active remote decoder, including the first
/// handshake and the gap between dispatching a seek and receiving new data.
pub fn worker_budget(snapshot: &crate::PlayerSnapshot) -> usize {
    use crate::PlaybackState::*;
    if !snapshot.path.as_deref().is_some_and(crate::is_network_source) {
        return 4;
    }
    match snapshot.state {
        Loading | Seeking | Buffering => 0,
        Playing if snapshot.seek_in_progress || snapshot.remote_starving => 0,
        Playing if crate::range_plan::adaptive() && snapshot.duration_secs > 0.
            && !snapshot.ram_ranges.iter().any(|&(a,b)| a <= snapshot.position_secs
                && b >= snapshot.position_secs + 10.) => 0,
        Playing => 1,
        _ => 4,
    }
}

// Share the allowance across concurrent saves. Permits cover one bounded
// range or a single sequential response and are released on every error path.
static SAVING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct SavePermit;

impl Drop for SavePermit {
    fn drop(&mut self) {
        SAVING.fetch_sub(1, Ordering::AcqRel);
    }
}

struct Sink<'a, F> {
    file: Mutex<(&'a mut File, u64)>,
    stop: &'a AtomicBool,
    playback: Option<&'a crate::SharedSnapshot>,
    abort: AtomicBool,
    progress: F,
}

impl<F: Fn(u64, Option<u64>, usize) + Sync> Sink<'_, F> {
    // Never hold the file or snapshot lock while waiting for playback.
    fn wait_for_budget(&self) -> Result<usize> {
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(CANCELLED);
            }
            if self.abort.load(Ordering::Relaxed) {
                return Err(RANGE);
            }
            let budget = self.playback.map_or(4, |s| worker_budget(&s.read()));
            if budget > 0 {
                return Ok(budget);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    fn acquire(&self) -> Result<SavePermit> {
        loop {
            let limit = self.wait_for_budget()?;
            if SAVING.try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                (used < limit).then_some(used + 1)
            }).is_ok() {
                return Ok(SavePermit);
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    fn copy(
        &self,
        mut response: Response<Body>,
        mut pos: u64,
        length: Option<u64>,
        total: Option<u64>,
        workers: usize,
    ) -> Result<()> {
        let mut reader = response.body_mut().as_reader();
        let mut buf = vec![0; 256 * 1024];
        let mut written = 0;
        loop {
            let active = workers.min(self.wait_for_budget()?);
            let n = reader.read(&mut buf).map_err(|_| INCOMPLETE)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if length.is_some_and(|len| written > len) {
                return Err(INCOMPLETE);
            }
            let mut out = self.file.lock();
            out.0.seek(SeekFrom::Start(pos)).map_err(|_| WRITE)?;
            out.0.write_all(&buf[..n]).map_err(|_| WRITE)?;
            pos += n as u64;
            out.1 += n as u64;
            (self.progress)(out.1, total, active);
        }
        if written == 0 || length.is_some_and(|len| written != len) {
            return Err(INCOMPLETE);
        }
        Ok(())
    }

    fn single(&self, response: Response<Body>) -> Result<()> {
        if response.status() != 200 || !header(&response, "content-range").is_empty() {
            return Err(INCOMPLETE);
        }
        let total = header(&response, "content-length").parse().ok();
        self.copy(response, 0, total, total, 1)
    }
}

pub fn save(
    url: &str,
    file: &mut File,
    stop: &AtomicBool,
    progress: impl Fn(u64, Option<u64>, usize) + Sync,
) -> Result<()> {
    save_with_playback(url, file, stop, None, progress)
}

pub fn save_with_playback(
    url: &str,
    file: &mut File,
    stop: &AtomicBool,
    playback: Option<&crate::SharedSnapshot>,
    progress: impl Fn(u64, Option<u64>, usize) + Sync,
) -> Result<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains("/api/valor/") {
        return Err("Use Save offline for server originals");
    }
    let agent = media_agent();
    let sink = Sink {
        file: Mutex::new((file, 0)),
        stop,
        playback,
        abort: AtomicBool::new(false),
        progress,
    };
    let probe_permit = sink.acquire()?;
    let direct = direct_candidate(url);
    let probe = match get(&agent, url, Some((0, 0)), "") {
        Err(NOT_MEDIA) if direct.is_some() => {
            get(&agent, direct.as_deref().unwrap(), Some((0, 0)), "")
        }
        other => other,
    };
    let probe = match probe {
        Ok(r) if r.status() == 200 => return sink.single(r),
        Ok(r) => r,
        Err(RANGE) => return sink.single(get(&agent, url, None, "")?),
        Err(e) => return Err(e),
    };
    let total = header(&probe, "content-range")
        .strip_prefix("bytes 0-0/")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|size| *size > 0);
    let Some(total) = total.filter(|_| probe.status() == 206) else {
        drop(probe);
        return sink.single(get(&agent, url, None, "")?);
    };
    let tag = header(&probe, "etag").to_owned();
    let modified = header(&probe, "last-modified").to_owned();
    let validator = if tag.starts_with('"') {
        &tag
    } else {
        &modified
    };
    let source = probe.get_uri().to_string();
    // Without a validator use one continuous response for interactive downloads.
    if playback.is_some() && validator.is_empty() && total > 1 {
        drop(probe);
        sink.wait_for_budget()?;
        return sink.single(get(&agent, &source, None, "")?);
    }
    let workers = (total - 1).div_ceil(1024 * 1024).clamp(1, sink.wait_for_budget()? as u64) as usize;
    sink.copy(probe, 0, Some(1), Some(total), workers)?;
    drop(probe_permit);
    if total == 1 {
        return Ok(());
    }
    // Re-evaluate after bounded ranges, so a download started while idle
    // does not reserve four connections for the entire movie. No worker is
    // required to wait for a sibling while holding a response or file lock.
    let wave = |start: u64, end: u64, workers: usize| {
        let span = (end - start).div_ceil(workers as u64);
        let part = |start, end| {
            let _permit = sink.acquire()?;
            let r = get(&agent, &source, Some((start, end)), validator)?;
            if r.status() != 206
                || header(&r, "content-range") != format!("bytes {start}-{end}/{total}")
                || header(&r, "etag") != tag
                || header(&r, "last-modified") != modified
            {
                return Err(RANGE);
            }
            sink.copy(r, start, Some(end - start + 1), Some(total), workers)
        };
        if workers == 1 {
            return part(start, end - 1);
        }
        std::thread::scope(|scope| {
            let mut tasks = Vec::new();
            for i in 0..workers {
                let a = start + i as u64 * span;
                let b = a.saturating_add(span).min(end) - 1;
                let part = &part;
                let abort = &sink.abort;
                tasks.push(scope.spawn(move || {
                    let result = part(a, b);
                    if result.is_err() {
                        abort.store(true, Ordering::Relaxed);
                    }
                    result
                }));
            }
            let mut result = Ok(());
            for task in tasks {
                if let Err(e) = task.join().unwrap_or(Err(INCOMPLETE)) {
                    if result.is_ok() || e != RANGE {
                        result = Err(e);
                    }
                }
            }
            result
        })
    };
    let mut start = 1;
    let result = loop {
        let workers = (total - start).div_ceil(1024 * 1024)
            .min(sink.wait_for_budget()? as u64) as usize;
        let end = if playback.is_some() && !validator.is_empty() {
            total.min(start.saturating_add(workers as u64 * 2 * 1024 * 1024))
        } else {
            total
        };
        let result = wave(start, end, workers);
        if result.is_err() || end == total {
            break result;
        }
        start = end;
    };
    if stop.load(Ordering::Relaxed) {
        return Err(CANCELLED);
    }
    if matches!(result, Err(RANGE | INCOMPLETE | CONNECTION)) {
        // Never append a full response to partially written segments.
        let mut out = sink.file.lock();
        out.0.set_len(0).map_err(|_| WRITE)?;
        out.1 = 0;
        drop(out);
        sink.abort.store(false, Ordering::Relaxed);
        let _permit = sink.acquire()?;
        return sink.single(get(&agent, &source, None, "")?);
    }
    result
}

#[test]
fn download_budget_yields_to_remote_open_seek_and_starvation() {
    use crate::{PlaybackState::*, PlayerSnapshot};
    let mut s = PlayerSnapshot {
        path: Some("https://example.invalid/movie".into()),
        state: Loading,
        ..Default::default()
    };
    assert_eq!(worker_budget(&s), 0);
    s.state = Playing;
    assert_eq!(worker_budget(&s), 1);
    s.duration_secs = 120.;
    s.ram_ranges = vec![(0., 9.9)];
    assert_eq!(worker_budget(&s), usize::from(!crate::range_plan::adaptive()));
    s.ram_ranges = vec![(0., 10.)];
    assert_eq!(worker_budget(&s), 1);
    s.seek_in_progress = true;
    assert_eq!(worker_budget(&s), 0);
    s.seek_in_progress = false;
    s.remote_starving = true;
    assert_eq!(worker_budget(&s), 0);
    s.state = Paused;
    assert_eq!(worker_budget(&s), 4);
    s.state = Playing;
    s.path = Some("local.mkv".into());
    assert_eq!(worker_budget(&s), 4);
}

pub mod lan_link;

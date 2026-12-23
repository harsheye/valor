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
        ureq::Error::StatusCode(401 | 403) => "Download access denied",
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

struct Sink<'a, F> {
    file: Mutex<(&'a mut File, u64)>,
    stop: &'a AtomicBool,
    abort: AtomicBool,
    progress: F,
}

impl<F: Fn(u64, Option<u64>, usize) + Sync> Sink<'_, F> {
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
            if self.stop.load(Ordering::Relaxed) {
                return Err(CANCELLED);
            }
            if self.abort.load(Ordering::Relaxed) {
                return Err(RANGE);
            }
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
            (self.progress)(out.1, total, workers);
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
    if stop.load(Ordering::Relaxed) {
        return Err(CANCELLED);
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains("/api/valor/") {
        return Err("Use Save offline for server originals");
    }
    let agent = media_agent();
    let sink = Sink {
        file: Mutex::new((file, 0)),
        stop,
        abort: AtomicBool::new(false),
        progress,
    };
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
    let workers = (total - 1).div_ceil(1024 * 1024).clamp(1, 4) as usize;
    sink.copy(probe, 0, Some(1), Some(total), workers)?;
    if total == 1 {
        return Ok(());
    }
    let span = (total - 1).div_ceil(workers as u64);
    let part = |start, end| {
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
    let result = std::thread::scope(|scope| {
        let mut tasks = Vec::new();
        for i in 0..workers {
            let start = 1 + i as u64 * span;
            let end = start.saturating_add(span - 1).min(total - 1);
            let part = &part;
            let abort = &sink.abort;
            tasks.push(scope.spawn(move || {
                let result = part(start, end);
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
    });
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
        return sink.single(get(&agent, &source, None, "")?);
    }
    result
}

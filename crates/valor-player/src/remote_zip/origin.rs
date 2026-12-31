//! Cancellable HTTP range reads. Only the existing ZIP workers wait on the
//! result channel. The network runtime never takes a playlist or cache lock.
use super::{scheduler::Request, Archive, Media, Result, CANCELLED, RANGE};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::runtime::Runtime;

pub(super) struct ProbeResponse {
    pub live: Option<ureq::http::Response<ureq::Body>>,
    pub length: Option<u64>,
    pub status: u16,
    pub final_url: String,
    pub content_range: Option<String>,
    pub content_encoding: Option<String>,
    pub content_disposition: Option<String>,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub body: Vec<u8>,
}

pub(super) fn probe_range(
    url: &str,
    range: &str,
    max_bytes: usize,
    read_only_if_206: bool,
    fallback_200_bytes: usize,
    stop: Option<&tokio_util::sync::CancellationToken>,
) -> std::result::Result<ProbeResponse, &'static str> {
    probe_events(url, range, max_bytes, read_only_if_206, fallback_200_bytes, stop, None)
}

pub(super) fn probe_events(url: &str, range: &str, max_bytes: usize, read_only_if_206: bool,
    fallback_200_bytes: usize, stop: Option<&tokio_util::sync::CancellationToken>,
    events: Option<super::Notify>) -> Result<ProbeResponse> {
    let client = client()?;
    let req = client
        .get(url)
        .header("Accept-Encoding", "identity")
        .header("Range", range);
    let stop = stop.cloned().unwrap_or_default();
    let mut probe = Request::new(0, false);
    probe.stopped = stop.clone();
    let permit = probe.acquire(None)?;
    let (tx, rx) = crossbeam_channel::bounded(1);
    let live = range == "bytes=0-";
    runtime()?.spawn(async move {
        let result = tokio::select! {
            biased;
            _ = stop.cancelled() => Err(CANCELLED),
            result = run_probe(req, max_bytes, read_only_if_206, fallback_200_bytes, live, events) => result,
        };
        drop(permit);
        let _ = tx.send(result);
    });
    rx.recv().unwrap_or(Err(RANGE))
}

async fn run_probe(
    req: reqwest::RequestBuilder,
    max_bytes: usize,
    read_only_if_206: bool,
    fallback_200_bytes: usize,
    live: bool,
    events: Option<super::Notify>,
) -> Result<ProbeResponse> {
    let mut response = tokio::time::timeout(Duration::from_secs(15), req.send())
        .await
        .map_err(|_| RANGE)?
        .map_err(|_| RANGE)?;
    let status = response.status().as_u16();
    tracing::info!(status, "remote headers");
    let final_url = response.url().to_string();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let content_range = header("content-range");
    let content_encoding = header("content-encoding");
    let content_disposition = header("content-disposition");
    let content_type = header("content-type");
    let etag = header("etag");
    let last_modified = header("last-modified");
    let length = header("content-length").and_then(|s| s.parse().ok());
    let live = live && matches!(status, 200 | 206);
    if let Some(send) = events.filter(|_| live) {
        let range = content_range.as_deref().and_then(super::parse_prefix_range)
            .filter(|&(end, total)| status == 206 && end < total && length.is_none_or(|n| n == end + 1));
        send(super::PreviewEvent::Headers(range.map(|(_, size)| size).or(length), content_type.clone(), range.is_some()));
        if let Some(name) = content_disposition.as_deref().and_then(crate::service::parse_content_disposition) {
            send(super::PreviewEvent::Name(name));
        }
    }
    let cap = if live || status == 206 {
        max_bytes
    } else if status == 403
        || (status == 200
            && content_type.as_deref().is_some_and(|ct| {
                let ct = ct.to_ascii_lowercase();
                ct.contains("json") || ct.starts_with("text/plain")
            }))
    {
        2048
    } else if status == 200 && !read_only_if_206 && !content_type.as_deref().is_some_and(|mime| {
        let mime = mime.to_ascii_lowercase();
        mime.starts_with("video/") || mime.starts_with("audio/")
    }) {
        fallback_200_bytes
    } else {
        0
    };
    let mut body = Vec::with_capacity(cap.min(65536));
    while body.len() < cap {
        let chunk = match tokio::time::timeout(Duration::from_secs(10), response.chunk()).await {
            Ok(Ok(Some(c))) => c,
            Ok(Ok(None)) => break,
            Ok(Err(_)) | Err(_) if status == 403 => break,
            Ok(Err(_)) | Err(_) => return Err(RANGE),
        };
        let take = if live { chunk.len() } else { chunk.len().min(cap - body.len()) };
        if body.is_empty() && take > 0 {
            tracing::info!("remote first byte");
        }
        body.extend_from_slice(&chunk[..take]);
    }
    let live = live.then(|| buffered_response(response, body.clone()));
    Ok(ProbeResponse {
        live, length,
        status,
        final_url,
        content_range,
        content_encoding,
        content_disposition,
        content_type,
        etag,
        last_modified,
        body,
    })
}

struct PreviewReader {
    current: std::io::Cursor<Vec<u8>>,
    chunks: tokio::sync::mpsc::Receiver<Vec<u8>>,
}

impl std::io::Read for PreviewReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let n = self.current.read(out)?;
            if n > 0 || out.is_empty() { return Ok(n); }
            let Some(chunk) = self.chunks.blocking_recv() else { return Ok(0) };
            self.current = std::io::Cursor::new(chunk);
        }
    }
}

fn buffered_response(mut response: reqwest::Response, first: Vec<u8>) -> ureq::http::Response<ureq::Body> {
    // Backpressure keeps at most 32 queued blocks of 32 KiB per preview.
    let (tx, chunks) = tokio::sync::mpsc::channel(32);
    let available = Arc::new(std::sync::atomic::AtomicUsize::new(first.len()));
    let reader = PreviewReader { current: std::io::Cursor::new(first), chunks };
    let mut result = ureq::http::Response::new(ureq::Body::builder().reader(reader));
    result.extensions_mut().insert(available.clone());
    *result.status_mut() = response.status();
    *result.headers_mut() = response.headers().clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = tx.closed() => break,
                next = tokio::time::timeout(Duration::from_secs(15), response.chunk()) => {
                    match next {
                        Ok(Ok(Some(chunk))) => for block in chunk.chunks(32768) {
                            if tx.send(block.to_vec()).await.is_err() { return; }
                            available.fetch_add(block.len(), std::sync::atomic::Ordering::Release);
                        },
                        Ok(Ok(None)) => break,
                        _ => { tracing::warn!("preview stream stalled or disconnected"); break; }
                    }
                }
            }
        }
    });
    result
}

pub(super) fn client() -> Result<reqwest::Client> {
    // Share keep-alive connections with direct playback after inspecting a URL.
    crate::disk_cache::direct_http_client().ok_or(RANGE)
}

fn runtime() -> Result<&'static Runtime> {
    static RUNTIME: OnceLock<Result<Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .thread_name("zip-http")
                .enable_all()
                .build()
                .map_err(|_| RANGE)
        })
        .as_ref()
        .map_err(|e| *e)
}

const MAX_RANGE: u64 = 8 * 1024 * 1024 + 8192;
// Only streamed entry reads can exceed the buffered directory limit.
// A DEFLATE stored block adds five bytes to every 32 KiB of media.
const MAX_STREAM_RANGE: u64 =
    crate::range_plan::MAX_REQUEST + (crate::range_plan::MAX_REQUEST / super::BLOCK) * 5;

impl Archive {
    pub(super) fn fetch_metered(
        &self,
        start: u64,
        n: u64,
        media: Option<&Media>,
        request: &Request,
    ) -> Result<Vec<u8>> {
        // Directory sizes come from the archive. Bound them before allocating.
        if n > MAX_RANGE {
            return Err(super::BAD);
        }
        let data = Arc::new(parking_lot::Mutex::new(Vec::with_capacity(n as usize)));
        let out = data.clone();
        self.fetch_metered_stream(start, n, media, request, move |chunk| {
            out.lock().extend_from_slice(chunk);
            Ok(())
        })?;
        let taken = std::mem::take(&mut *data.lock());
        Ok(taken)
    }

    pub(super) fn fetch_metered_stream(
        &self,
        start: u64,
        n: u64,
        media: Option<&Media>,
        request: &Request,
        on_chunk: impl FnMut(&[u8]) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let end = start
            .checked_add(n)
            .filter(|&x| x <= self.len && n > 0 && n <= MAX_STREAM_RANGE)
            .ok_or(super::BAD)?
            - 1;
        // All readers of this entry observe the same server cooldown. Never
        // occupy a global connection permit or hold the cache lock while idle.
        if let Some(media) = media {
            while let Some(wait) = media.meter.cooldown(std::time::Instant::now()) {
                if request.cancelled(Some(media)) {
                    return Err(CANCELLED);
                }
                std::thread::sleep(wait.min(Duration::from_millis(50)));
            }
        }
        let permit = request.acquire(media)?;
        if media.is_some_and(Media::obsolete) || request.cancelled(media) {
            return Err(CANCELLED);
        }
        let mut req = self
            .agent
            .get(&self.url)
            .header("Accept-Encoding", "identity")
            .header("Range", format!("bytes={start}-{end}"));
        if let Some(tag) = &self.tag {
            if !tag.starts_with("W/") {
                req = req.header("If-Range", tag);
            }
        }
        let expected = format!("bytes {start}-{end}/{}", self.len);
        let meter = media.map(|m| m.meter.clone());
        let access = media.map(|m| m.prefetch.access.clone());
        let landing = media.is_some_and(|m| {
            let cursor = m.active_pos.load(std::sync::atomic::Ordering::Relaxed);
            let at = m.start
                + cursor
                + if m.e.method == 8 {
                    cursor / super::BLOCK * 5
                } else {
                    0
                };
            at >= start && at <= end && n >= super::PAGE
        });
        let worker = media.and_then(|m| {
            let cfg = *m.config.lock();
            let policy = m.meter.ranges(0).downloader.unwrap_or(cfg.downloader);
            (policy == crate::range_plan::Policy::YtDlp &&
                (cfg.lock_downloader || !m.meter.3.load(std::sync::atomic::Ordering::Acquire)))
                .then(|| (self.url.clone(), self.tag.clone().unwrap_or_default(), self.len, cfg.lock_downloader))
        });
        let stop = request.stopped.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        runtime()?.spawn(async move {
            let result = tokio::select! {
                biased;
                _ = stop.cancelled() => Err(CANCELLED),
                result = async {
                    let mut on_chunk = on_chunk;
                    if let (Some((url, tag, len, locked)), Some(m)) = (worker, meter.as_ref()) {
                        let _active = m.begin();
                        match crate::ytdlp::download(&url, &tag, start, end, len, |chunk| {
                            m.record(chunk.len());
                            on_chunk(chunk)
                        }).await {
                            Ok(result) => return result,
                            Err(error) => {
                                eprintln!("yt-dlp ZIP range {start}-{end} failed: {error}, locked={locked}");
                                // The worker does not expose Retry-After. Apply the native
                                // minimum backoff before another request reaches this origin.
                                m.defer_until(std::time::Instant::now() + Duration::from_secs(1));
                                if locked { return Err(RANGE); }
                                m.3.store(true, std::sync::atomic::Ordering::Release);
                                // Let the caller's retry budget and cooldown govern fallback.
                                return Err(RANGE);
                            }
                        }
                    }
                    download_stream(req, expected, n as usize, meter, access, landing, on_chunk).await
                } => result,
            };
            // select drops the losing future, including the response body or
            // pending header exchange, before the permit becomes available.
            drop(permit);
            let _ = tx.send(result);
        });
        rx.recv().unwrap_or(Err(RANGE))
    }
}

#[derive(Default)]
pub(super) struct Access {
    gate: tokio::sync::RwLock<()>,
    pub(super) denied: std::sync::atomic::AtomicBool,
    retry_used: std::sync::atomic::AtomicBool,
}

impl Access {
    pub(super) fn retry(&self) {
        use std::sync::atomic::Ordering;
        self.retry_used.store(false, Ordering::Release);
        self.denied.store(false, Ordering::Release);
    }
}

async fn download_stream(
    req: reqwest::RequestBuilder,
    expected: String,
    size: usize,
    meter: Option<Arc<crate::transfer::Meter>>,
    access: Option<Arc<Access>>,
    landing: bool,
    mut on_chunk: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    use std::sync::atomic::Ordering;
    let mut shared = match &access {
        Some(a) => Some(a.gate.read().await),
        None => None,
    };
    if access
        .as_ref()
        .is_some_and(|a| a.denied.load(Ordering::Acquire))
    {
        return Err(super::ACCESS_DENIED);
    }
    // Siblings already in flight when a 403 arrived yield to the one
    // exclusive retry. A new 403 after that retry is terminal.
    let after_retry = access
        .as_ref()
        .is_some_and(|a| a.retry_used.load(Ordering::Acquire));
    let mut exclusive = None;
    let mut retry = req.try_clone();
    let mut request = req;
    let mut started = loop {
        if meter
            .as_ref()
            .is_some_and(|m| m.cooldown(std::time::Instant::now()).is_some())
        {
            return Err(RANGE);
        }
        let _active = meter.as_ref().map(|m| m.begin());
        let hedge = || {
            let m = meter.as_ref()?;
            if !landing || exclusive.is_some() {
                return None;
            }
            let permit = super::scheduler::spare()?;
            m.hedge().then(|| (permit, m.begin()))
        };
        let start = tokio::time::timeout(
            Duration::from_secs(if landing { 6 } else { 20 }),
            crate::range_plan::start(request, hedge),
        )
        .await
        .map_err(|_| RANGE)?
        .map_err(|_| RANGE)?;
        if start.response.status().as_u16() != 403 {
            break start;
        }
        let Some(a) = &access else {
            return Err(super::ACCESS_DENIED);
        };
        if after_retry || exclusive.is_some() || meter.as_ref().is_none_or(|m| m.stats().bytes == 0)
        {
            a.denied.store(true, Ordering::Release);
            return Err(super::ACCESS_DENIED);
        }
        if a.retry_used.swap(true, Ordering::AcqRel) {
            return Err(if a.denied.load(Ordering::Acquire) {
                super::ACCESS_DENIED
            } else {
                RANGE
            });
        }
        // Drain siblings before retrying once. The write guard remains held
        // until the retry body finishes or the parent seek cancels this task.
        drop(start);
        drop(shared.take());
        exclusive = Some(a.gate.write().await);
        request = retry.take().ok_or(super::ACCESS_DENIED)?;
        if let Some(m) = &meter {
            m.retry();
        }
    };
    let _active = meter.as_ref().map(|m| m.begin());
    let response = started.response;
    match response.status().as_u16() {
        401 | 403 => return Err(super::ACCESS_DENIED),
        404 | 410 => return Err(super::LINK_GONE),
        429 | 503 => {
            if let Some(meter) = &meter {
                let delay =
                    crate::range_plan::retry_after(&response).unwrap_or(Duration::from_secs(1));
                meter.defer_until(std::time::Instant::now() + delay.max(Duration::from_secs(1)));
            }
            // The page scheduler retries after releasing the global permit.
            return Err(RANGE);
        }
        _ => {}
    }
    let mut response = validate_zip_response(response, &expected, size)?;
    let mut received = 0usize;
    if let Some(bytes) = started.first.take() {
        if bytes.len() > size {
            return Err(RANGE);
        }
        if let Some(m) = &meter {
            m.record(bytes.len());
        }
        on_chunk(&bytes)?;
        received = bytes.len();
    }
    while received < size {
        // Bound gaps between chunks without imposing a total transfer
        // deadline on slow connections. Metadata keeps the client timeout.
        let chunk = if meter.is_some() {
            tokio::time::timeout(Duration::from_secs(4), response.chunk())
                .await
                .map_err(|_| RANGE)?
        } else {
            response.chunk().await
        };
        let bytes = chunk.map_err(|_| RANGE)?.ok_or(RANGE)?;
        if bytes.len() > size - received {
            return Err(RANGE);
        }
        if let Some(meter) = &meter {
            meter.record(bytes.len());
        }
        received += bytes.len();
        on_chunk(&bytes)?;
    }
    Ok(())
}

fn validate_zip_response(
    response: reqwest::Response,
    expected: &str,
    size: usize,
) -> Result<reqwest::Response> {
    let status = response.status().as_u16();
    let content_range = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok());
    let content_length = response.headers().get("content-length").map(|v| {
        v.to_str()
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(u64::MAX)
    });
    let ok = status == 206
        && response
            .headers()
            .get("content-encoding")
            .is_none_or(|v| v == "identity")
        && content_range == Some(expected)
        && content_length.is_none_or(|len| len == size as u64);
    if !ok {
        eprintln!(
            "remote_zip: range rejected status={status} expected={expected} content_range={content_range:?} content_length={content_length:?} expected_size={size}"
        );
        return Err(RANGE);
    }
    Ok(response)
}

#[cfg(test)]
mod landing_tests {
    use super::*;
    use crate::transfer::Meter;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Instant;

    fn accept(listener: &TcpListener) -> TcpStream {
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(7) =>
                {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("missing range request: {e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        let mut input = BufReader::new(&mut socket);
        let mut line = String::new();
        loop {
            line.clear();
            assert!(input.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
        }
        socket
    }

    const HEAD: &str = "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/4\r\nContent-Length: 4\r\nConnection: close\r\n\r\n";

    fn run(responses: &'static [u16]) -> (Result<()>, Arc<Meter>, Vec<u8>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/media", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut stalled = None;
            for &code in responses {
                let mut socket = accept(&listener);
                match code {
                    0 => {
                        socket.write_all(HEAD.as_bytes()).unwrap();
                        stalled = Some(socket);
                    }
                    206 => write!(socket,"{HEAD}fast").unwrap(),
                    _ => write!(socket,"HTTP/1.1 {code} Error\r\nRetry-After: 120\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
                }
            }
            if let Some(mut socket) = stalled {
                match socket.read(&mut [0; 1]) {
                    Ok(0) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
                    other => panic!("losing socket still open: {other:?}"),
                }
            }
        });
        let meter = Arc::new(Meter::default());
        meter.record(1);
        let mut out = Vec::new();
        let req = client().unwrap().get(url).header("Range", "bytes=0-3");
        let result = runtime().unwrap().block_on(download_stream(
            req,
            "bytes 0-3/4".into(),
            4,
            Some(meter.clone()),
            Some(Arc::default()),
            true,
            |bytes| {
                out.extend_from_slice(bytes);
                Ok(())
            },
        ));
        server.join().unwrap();
        (result, meter, out)
    }

    #[test]
    fn slow_body_hedges_once_and_closes_loser() {
        let t = Instant::now();
        let (result, meter, out) = run(&[0, 206]);
        result.unwrap();
        assert!(t.elapsed() >= Duration::from_secs(2));
        assert_eq!(out, b"fast");
        assert_eq!(meter.active(), 0);
        assert!(!meter.hedge());
        meter.seek();
        assert!(meter.hedge());
    }

    #[test]
    fn throttle_blocks_hedges_across_seeks() {
        for code in [&[429][..], &[503][..]] {
            let (result, meter, out) = run(code);
            assert_eq!(result, Err(RANGE));
            assert!(out.is_empty());
            meter.seek();
            assert!(meter.cooldown(Instant::now()).unwrap().as_secs() >= 119);
            assert!(!meter.hedge());
        }
    }

    #[test]
    fn forbidden_after_success_retries_only_once() {
        let (result, meter, out) = run(&[403, 206]);
        result.unwrap();
        assert_eq!(out, b"fast");
        assert_eq!(meter.ranges(0).retries, 1);
        let (result, meter, out) = run(&[403, 403]);
        assert_eq!(result, Err(super::super::ACCESS_DENIED));
        assert!(out.is_empty());
        assert_eq!(meter.ranges(0).retries, 1);
    }
}

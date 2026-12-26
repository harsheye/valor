//! Cancellable HTTP range reads. Only the existing ZIP workers wait on the
//! result channel. The network runtime never takes a playlist or cache lock.
use super::{scheduler::Request, Archive, Media, Result, CANCELLED, RANGE};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::runtime::Runtime;

pub(super) struct ProbeResponse {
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
    runtime()?.spawn(async move {
        let result = tokio::select! {
            biased;
            _ = stop.cancelled() => Err(CANCELLED),
            result = run_probe(req, max_bytes, read_only_if_206, fallback_200_bytes) => result,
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
) -> Result<ProbeResponse> {
    let mut response = tokio::time::timeout(Duration::from_secs(15), req.send())
        .await
        .map_err(|_| RANGE)?
        .map_err(|_| RANGE)?;
    let status = response.status().as_u16();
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
    let cap = if status == 206 {
        max_bytes
    } else if status == 403 || (status == 200
        && content_type.as_deref().is_some_and(|ct| {
            let ct = ct.to_ascii_lowercase();
            ct.contains("json") || ct.starts_with("text/plain")
        }))
    {
        2048
    } else if status == 200 && !read_only_if_206 {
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
        let take = chunk.len().min(cap - body.len());
        body.extend_from_slice(&chunk[..take]);
    }
    Ok(ProbeResponse {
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
            .filter(|&x| x <= self.len && n > 0 && n <= MAX_RANGE)
            .ok_or(super::BAD)?
            - 1;
        // All readers of this entry observe the same server cooldown. Never
        // occupy a global connection permit or hold the cache lock while idle.
        if let Some(media) = media {
            while let Some(wait) = media.meter.cooldown(std::time::Instant::now()) {
                if request.cancelled(Some(media)) { return Err(CANCELLED); }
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
        let stop = request.stopped.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        runtime()?.spawn(async move {
            let result = tokio::select! {
                biased;
                _ = stop.cancelled() => Err(CANCELLED),
                result = download_stream(req, expected, n as usize, meter, on_chunk) => result,
            };
            // select drops the losing future, including the response body or
            // pending header exchange, before the permit becomes available.
            drop(permit);
            let _ = tx.send(result);
        });
        rx.recv().unwrap_or(Err(RANGE))
    }
}

async fn download_stream(
    req: reqwest::RequestBuilder,
    expected: String,
    size: usize,
    meter: Option<Arc<crate::transfer::Meter>>,
    mut on_chunk: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    let _active = meter.as_ref().map(|m| m.begin());
    let response = tokio::time::timeout(Duration::from_secs(20), req.send())
        .await
        .map_err(|_| RANGE)?
        .map_err(|_| RANGE)?;
    match response.status().as_u16() {
        401 | 403 => return Err(super::ACCESS_DENIED),
        404 | 410 => return Err(super::LINK_GONE),
        429 | 503 => {
            if let Some(meter) = &meter {
                let delay = response.headers().get("retry-after")
                    .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
                    .unwrap_or(1).clamp(1, 60);
                meter.defer_until(std::time::Instant::now() + Duration::from_secs(delay));
            }
            // The page scheduler retries after releasing the global permit.
            return Err(RANGE);
        }
        _ => {}
    }
    let mut response = validate_zip_response(response, &expected, size)?;
    let mut received = 0usize;
    while received < size {
        // Bound gaps between chunks without imposing a total transfer
        // deadline on slow connections. Metadata keeps the client timeout.
        let chunk = if meter.is_some() {
            tokio::time::timeout(Duration::from_secs(4), response.chunk())
                .await.map_err(|_| RANGE)?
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
    let content_length = response.content_length();
    let ok = status == 206
        && response.headers().get("content-encoding").is_none_or(|v| v == "identity")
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

//! Cancellable HTTP range reads. Only the existing ZIP workers wait on the
//! result channel. The network runtime never takes a playlist or cache lock.
use super::{scheduler::Request, Archive, Media, Result, CANCELLED, RANGE};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::runtime::Runtime;

pub(super) fn client() -> Result<reqwest::Client> {
    static CLIENT: OnceLock<Result<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            // Reuse one pooled TLS client across probes and archive reads to avoid
            // repeated root-store builds and redundant TLS handshakes.
            let roots = rustls::RootCertStore::from_iter(
                webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
            );
            let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|_| RANGE)?
            .with_root_certificates(roots)
            .with_no_client_auth();
            reqwest::Client::builder()
                .tls_backend_preconfigured(tls)
                .connect_timeout(Duration::from_secs(6))
                .read_timeout(Duration::from_secs(15))
                .build()
                .map_err(|_| RANGE)
        })
        .clone()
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

impl Archive {
    pub(super) fn fetch_metered(
        &self,
        start: u64,
        n: u64,
        media: Option<&Media>,
        request: &Request,
    ) -> Result<Vec<u8>> {
        let end = start
            .checked_add(n)
            .filter(|&x| x <= self.len && n > 0 && n <= 8388608)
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
                result = download(req, expected, n as usize, meter) => result,
            };
            // select drops the losing future, including the response body or
            // pending header exchange, before the permit becomes available.
            drop(permit);
            let _ = tx.send(result);
        });
        rx.recv().unwrap_or(Err(RANGE))
    }
}

async fn download(
    req: reqwest::RequestBuilder,
    expected: String,
    size: usize,
    meter: Option<Arc<crate::transfer::Meter>>,
) -> Result<Vec<u8>> {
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
    let mut data = Vec::with_capacity(size);
    while data.len() < size {
        let bytes = response.chunk().await.map_err(|_| RANGE)?.ok_or(RANGE)?;
        if bytes.len() > size - data.len() {
            return Err(RANGE);
        }
        if let Some(meter) = &meter {
            meter.record(bytes.len());
        }
        data.extend_from_slice(&bytes);
    }
    Ok(data)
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

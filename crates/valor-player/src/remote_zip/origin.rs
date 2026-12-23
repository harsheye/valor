//! Cancellable HTTP range reads. Only the existing ZIP workers wait on the
//! result channel. The network runtime never takes a playlist or cache lock.
use super::{scheduler::Request, Archive, Media, Result, CANCELLED, RANGE};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::runtime::Runtime;

pub(super) fn client() -> Result<reqwest::Client> {
    // Match the archive probe's WebPKI roots and explicit provider even in
    // builds that link multiple rustls providers.
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| RANGE)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| RANGE)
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
            req = req.header("If-Match", tag);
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
    let mut response = tokio::time::timeout(Duration::from_secs(20), req.send())
        .await
        .map_err(|_| RANGE)?
        .map_err(|_| RANGE)?;
    if response.status() != 206
        || response
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            != Some(&expected)
        || response
            .content_length()
            .is_some_and(|len| len != size as u64)
    {
        return Err(RANGE);
    }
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

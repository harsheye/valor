//! One fixed HTTPS media URL per loopback listener. No client-selected destinations.
use reqwest::{Client, Proxy, Url};
use std::{io, sync::{Arc, OnceLock}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpStream, task::JoinSet};
use valor_core::settings::PlaybackSource;

type Auth = fn(&str, Proxy) -> Option<Proxy>;
static AUTH: OnceLock<Auth> = OnceLock::new();

pub fn install_proxy_auth(auth: Auth) {
    let _ = AUTH.set(auth);
}

pub(crate) struct Session {
    pub url: String,
    worker: tokio::task::JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) { self.worker.abort(); }
}

struct Route {
    client: Client,
    target: Url,
    path: String,
    token: u64,
}

fn client(endpoint: &str, auth: Auth) -> Result<Client, String> {
    if !endpoint.starts_with("https://") || !PlaybackSource::valid_proxy(endpoint) {
        return Err("Authentication requires an HTTPS proxy.".into());
    }
    let proxy = Proxy::all(endpoint).map_err(|_| "Invalid HTTPS proxy.")?;
    let proxy = auth(endpoint, proxy).ok_or("Check the Valor HTTPS Proxy entry in Keychain Access.")?;
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(crate::disk_cache::current_media_provider()))
        .with_safe_default_protocol_versions().map_err(|_| "Cannot configure proxy TLS.")?
        .with_root_certificates(roots).with_no_client_auth();
    Client::builder().no_proxy().proxy(proxy).https_only(true)
        .tls_backend_preconfigured(tls).http1_only()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10)).read_timeout(Duration::from_secs(20))
        .build().map_err(|_| "Cannot initialize HTTPS proxy.".into())
}

impl Session {
    pub(crate) fn start(endpoint: &str, media: &str, token: u64) -> Result<Self, String> {
        let target = Url::parse(media).map_err(|_| "Invalid media address.")?;
        if target.scheme() != "https" || !target.username().is_empty() || target.password().is_some() {
            return Err("Authenticated proxies require a direct HTTPS media URL without credentials.".into());
        }
        let client = client(endpoint, *AUTH.get().ok_or("HTTPS proxy authentication requires macOS.")?)?;
        let runtime = crate::disk_cache::direct_runtime().ok_or("Media runtime unavailable.")?;
        let mut key = [0u8; 24];
        getrandom::fill(&mut key).map_err(|_| "Cannot secure proxy session.")?;
        let path = format!("/{}", key.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "Cannot bind media relay.")?;
        listener.set_nonblocking(true).map_err(|_| "Cannot configure media relay.")?;
        let url = format!("http://{}{path}", listener.local_addr().map_err(|_| "Missing relay address.")?);
        let _guard = runtime.enter();
        let listener = tokio::net::TcpListener::from_std(listener).map_err(|_| "Cannot start media relay.")?;
        let route = Arc::new(Route { client, target, path, token });
        let worker = runtime.spawn(async move {
            let mut tasks = JoinSet::new();
            loop {
                tokio::select! {
                    _ = tasks.join_next(), if !tasks.is_empty() => {}
                    accepted = listener.accept(), if tasks.len() < 8 => {
                        let (socket, _) = match accepted {
                            Ok(pair) => pair,
                            Err(e) => { tracing::warn!(token, cause=?e.kind(), "Media relay stopped"); break; }
                        };
                        let route = route.clone();
                        tasks.spawn(async move {
                            if let Err(e) = serve(socket, route).await {
                                tracing::debug!(token, cause=?e.kind(), "Media relay connection ended");
                            }
                        });
                    }
                }
            }
        });
        Ok(Self { url, worker })
    }
}

fn request<'a>(input: &'a str, path: &str) -> Option<Option<&'a str>> {
    let mut lines = input.split("\r\n");
    let first = lines.next()?;
    if first != format!("GET {path} HTTP/1.1") && first != format!("GET {path} HTTP/1.0") { return None; }
    let mut range = None;
    for line in lines.take_while(|line| !line.is_empty()) {
        let (key, value) = line.split_once(':')?;
        if key.eq_ignore_ascii_case("range") {
            let value = value.trim();
            let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
            let start = start.parse::<u64>().ok()?;
            if range.is_some() || (!end.is_empty() && end.parse::<u64>().ok()? < start) { return None; }
            range = Some(value);
        }
    }
    Some(range)
}

async fn serve(mut socket: TcpStream, route: Arc<Route>) -> io::Result<()> {
    let mut buf = [0; 16384];
    let mut n = 0;
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            let count = socket.read(&mut buf[n..]).await?;
            if count == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
            n += count;
            if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") { return Ok::<_, io::Error>(()); }
        }
    }).await??;
    let Some(range) = std::str::from_utf8(&buf[..n]).ok().and_then(|s| request(s, &route.path)) else {
        return socket.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n").await;
    };
    let mut req = route.client.get(route.target.clone()).header("Accept-Encoding", "identity");
    if let Some(range) = range { req = req.header("Range", range); }
    let mut response = match req.send().await {
        Ok(r) if matches!(r.status().as_u16(), 200 | 206) => r,
        result => {
            tracing::warn!(token=route.token, status=?result.as_ref().ok().map(|r| r.status().as_u16()),
                connect=result.as_ref().is_err_and(|e| e.is_connect()), "HTTPS proxy media request failed");
            return socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n").await;
        }
    };
    let mut headers = format!("HTTP/1.1 {}\r\nConnection: close\r\n", response.status());
    for name in ["content-length", "content-range", "accept-ranges", "content-type"] {
        if let Some(value) = response.headers().get(name).and_then(|v| v.to_str().ok()) {
            headers.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    headers.push_str("\r\n");
    socket.write_all(headers.as_bytes()).await?;
    while let Some(chunk) = response.chunk().await.map_err(|_| io::ErrorKind::ConnectionAborted)? {
        tokio::time::timeout(Duration::from_secs(30), socket.write_all(&chunk)).await??;
    }
    Ok(())
}

#[test]
fn vlc_secure_proxy_requires_tls_before_connect() {
    crate::disk_cache::direct_runtime().unwrap().block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("https://{}", listener.local_addr().unwrap());
        let client = client(&endpoint, |_, proxy| Some(proxy.basic_auth("fixture", "fixture"))).unwrap();
        let task = tokio::spawn(async move { client.get("https://media.invalid/test").send().await });
        tokio::time::timeout(Duration::from_secs(5), async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut prefix = [0u8; 3];
            stream.read_exact(&mut prefix).await.unwrap();
            assert_eq!(&prefix[..2], &[22, 3]); // TLS handshake, never plaintext CONNECT.
            drop(stream);
            assert!(task.await.unwrap().is_err());
        }).await.unwrap();
    });
}

#[test]
fn vlc_secure_proxy_isolation() {
    assert!(client("http://proxy.example:80", |_, _| panic!()).is_err());
    assert!(client("https://u:p@proxy.example:443", |_, _| panic!()).is_err());
    assert!(client("https://proxy.example:443", |_, _| None).is_err());
    assert!(client("https://proxy.example:443", |key, proxy| {
        assert_eq!(key, "https://proxy.example:443");
        Some(proxy.basic_auth("fixture", "fixture"))
    }).is_ok());
    assert_eq!(request("GET /key HTTP/1.1\r\nRange: bytes=50-\r\n\r\n", "/key"), Some(Some("bytes=50-")));
    for invalid in ["GET /wrong HTTP/1.1", "CONNECT host:443 HTTP/1.1", "GET /key HTTP/1.1\r\nRange: bytes=5-2"] {
        assert!(request(invalid, "/key").is_none());
    }
}

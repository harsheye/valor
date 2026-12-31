//! Last.fm Web Auth. Only the two opt-in flags go into Valor settings.
use ring::rand::{SecureRandom, SystemRandom};
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc},
    time::{Duration, Instant},
};
use valor_ui::skins::vlc::settings_pages::{LastFmAction, LastFmStatus};
use zeroize::Zeroizing;

const SERVICE: &str = "Valor Last.fm";
const SESSION: &str = "session";
const ENDPOINT: &str = "https://ws.audioscrobbler.com/2.0/";
const SETUP: &str = "Add api-key and shared-secret under Valor Last.fm in Keychain Access.";
const STORAGE: &str = "Check Last.fm access in Keychain Access and try again.";
const INVALID: &str = "Last.fm session expired. Connect again.";
const CANCELLED: &str = "Sign-in cancelled.";
type Result<T> = std::result::Result<T, &'static str>;

fn read_item(account: &str) -> Result<Zeroizing<String>> {
    let bytes = get_generic_password(SERVICE, account).map_err(|e| {
        tracing::warn!(code = e.code(), "Last.fm Keychain read failed");
        if e.code() == -25300 && account != SESSION { SETUP } else { STORAGE }
    })?;
    String::from_utf8(bytes).map(Zeroizing::new).map_err(|_| STORAGE)
}

fn forget() -> Result<()> {
    match delete_generic_password(SERVICE, SESSION) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == -25300 => Ok(()),
        Err(e) => {
            tracing::warn!(code = e.code(), "Last.fm Keychain deletion failed");
            Err(STORAGE)
        }
    }
}

fn is_key(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| c.is_ascii_alphanumeric())
}

fn session(value: &Value) -> Result<(&str, &str)> {
    let name = value["name"].as_str().filter(|s| !s.is_empty() && s.len() <= 64
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))).ok_or(INVALID)?;
    let key = value["key"].as_str().filter(|s| is_key(s)).ok_or(INVALID)?;
    Ok((name, key))
}

fn saved_session() -> Result<Value> {
    let data = read_item(SESSION)?;
    let value = serde_json::from_str(&data).map_err(|_| INVALID)?;
    session(&value)?;
    Ok(value)
}

fn signature(params: &BTreeMap<&str, &str>, secret: &str) -> String {
    // Last.fm requires MD5 over the sorted, unescaped UTF-8 fields.
    let mut digest = md5::Context::new();
    for (key, value) in params {
        digest.consume(key.as_bytes());
        digest.consume(value.as_bytes());
    }
    digest.consume(secret.as_bytes());
    format!("{:x}", digest.finalize())
}

fn response(status: u16, data: Value) -> Result<Value> {
    if let Some(code) = data["error"].as_u64() {
        tracing::warn!(status, code, "Last.fm API rejected request");
        return Err(match code {
            9 => INVALID,
            10 | 13 | 26 => SETUP,
            4 | 14 | 15 => "Authorization expired or denied. Connect again.",
            29 => "Last.fm rate limit reached. Try again later.",
            _ => "Last.fm rejected the request.",
        });
    }
    if status != 200 { return Err("Last.fm service unavailable."); }
    Ok(data)
}

fn accepted(data: &Value) -> Result<()> {
    let count = &data["scrobbles"]["@attr"]["accepted"];
    if count == "1" || count == 1 { Ok(()) }
    else { Err("Last.fm did not accept this play.") }
}

fn request(method: &'static str, fields: &[(&str, &str)], api: &str, secret: &str) -> Result<Value> {
    let mut params = BTreeMap::from([("api_key", api), ("method", method)]);
    params.extend(fields.iter().copied());
    let sig = signature(&params, secret);
    params.insert("api_sig", &sig);
    params.insert("format", "json");
    tracing::debug!(method, "Sending Last.fm request");
    let mut res = super::integrations::https_agent().post(ENDPOINT).send_form(params)
        .map_err(|e| {
            let cause = match e {
                ureq::Error::Timeout(_) => "timeout",
                ureq::Error::HostNotFound => "DNS",
                ureq::Error::Io(_) => "I/O",
                _ => "HTTPS request",
            };
            tracing::warn!(method, cause, "Last.fm transport failed");
            "Could not reach Last.fm. Check your connection."
        })?;
    let status = res.status().as_u16();
    tracing::debug!(method, status, "Received Last.fm response");
    let body = res.body_mut().with_config().limit(65536).read_to_vec()
        .map_err(|_| "Could not read the Last.fm response.")?;
    response(status, serde_json::from_slice(&body).map_err(|_| "Unexpected Last.fm response.")?)
}

fn callback(data: &[u8], host: &str, nonce: &str) -> Option<String> {
    let mut headers = [httparse::EMPTY_HEADER; 48];
    let mut req = httparse::Request::new(&mut headers);
    if !req.parse(data).ok()?.is_complete() || req.method != Some("GET") { return None; }
    let mut hosts = req.headers.iter().filter(|h| h.name.eq_ignore_ascii_case("host"));
    if hosts.next()?.value != host.as_bytes() || hosts.next().is_some() { return None; }
    let query = req.path?.strip_prefix("/lastfm/?")?;
    let mut token = None;
    let mut state = false;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "state" if !state && value == nonce => state = true,
            "token" if token.is_none() && is_key(&value) => token = Some(value.into_owned()),
            _ => return None,
        }
    }
    if state { token } else { None }
}

fn receive(mut stream: TcpStream, host: &str, nonce: &str) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut data = [0; 8192];
    let mut used = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) && used < data.len() {
        let count = stream.read(&mut data[used..]).ok()?;
        if count == 0 { break; }
        used += count;
        if data[..used].windows(4).any(|w| w == b"\r\n\r\n") { break; }
    }
    let token = callback(&data[..used], host, nonce);
    let status = if token.is_some() { "200 OK" } else { "400 Bad Request" };
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\nConnection: close\r\n\r\nReturn to Valor to check your Last.fm connection. You can close this tab.");
    token
}

fn authorize(api: &str, cancelled: &AtomicBool) -> Result<String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 47653)).map_err(|e| {
        tracing::warn!(cause = ?e.kind(), "Last.fm callback bind failed");
        "Local port 47653 is unavailable. Close the other sign-in and retry."
    })?;
    listener.set_nonblocking(true).map_err(|_| "Could not start Last.fm sign-in.")?;
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "Could not secure Last.fm sign-in.")?;
    let nonce = hex::encode(bytes);
    let host = "127.0.0.1:47653";
    let cb = format!("http://{host}/lastfm/?state={nonce}");
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("api_key", api).append_pair("cb", &cb).finish();
    let address = std::ffi::CString::new(format!("https://www.last.fm/api/auth?{query}"))
        .map_err(|_| SETUP)?;
    extern "C" { fn valor_open_lastfm(address: *const std::ffi::c_char) -> bool; }
    if cancelled.load(Ordering::Acquire) { return Err(CANCELLED); }
    // SAFETY: NSWorkspace copies the valid, NUL-terminated URL during the call.
    if !unsafe { valor_open_lastfm(address.as_ptr()) } { return Err("Could not open the browser."); }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(300) {
        if cancelled.load(Ordering::Acquire) { return Err(CANCELLED); }
        match listener.accept() {
            Ok((socket, peer)) if peer.ip().is_loopback() => {
                if let Some(token) = receive(socket, host, &nonce) { return Ok(token); }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return Err("Last.fm sign-in interrupted."),
        }
    }
    Err("Last.fm sign-in timed out. Connect again.")
}

pub(super) struct Track {
    artist: String,
    title: String,
    timestamp: i64,
}

#[derive(Default)]
pub(super) struct Listen {
    start: Option<i64>,
    seconds: f64,
    sent: bool,
}

impl Listen {
    pub(super) fn clear_progress(&mut self) {
        self.start = None;
        self.seconds = 0.;
    }

    pub(super) fn advance(&mut self, delta: f64, duration: f64, tags: Option<&(String, String)>) -> Option<Track> {
        if self.sent || !delta.is_finite() || delta <= 0. { return None; }
        self.start.get_or_insert_with(|| chrono::Utc::now().timestamp() - delta.floor() as i64);
        self.seconds += delta;
        if !duration.is_finite() || duration <= 30. || self.seconds < (duration / 2.).min(240.) {
            return None;
        }
        let (artist, title) = tags?;
        let valid = |s: &str| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
            && !s.contains("://") && !s.contains(['\\', '?']) && !s.starts_with('/');
        if !valid(artist) || !valid(title) { return None; }
        self.sent = true;
        Some(Track { artist: artist.trim().into(), title: title.trim().into(), timestamp: self.start? })
    }
}

enum Work { Restore, Connect, Forget, Submit(Track) }
enum Done { Connected(String), Removed, Submitted }

fn run(work: Work, cancelled: &AtomicBool) -> Result<Done> {
    match work {
        Work::Forget => return forget().map(|_| Done::Removed),
        Work::Restore => return Ok(Done::Connected(session(&saved_session()?)?.0.to_owned())),
        _ => {}
    }
    let api = read_item("api-key")?;
    let secret = read_item("shared-secret")?;
    if !is_key(&api) || !is_key(&secret) { return Err(SETUP); }
    if let Work::Submit(track) = work {
        let saved = saved_session()?;
        let (_, sk) = session(&saved)?;
        if cancelled.load(Ordering::Acquire) { return Err(CANCELLED); }
        let data = request("track.scrobble", &[
            ("artist", &track.artist), ("track", &track.title),
            ("timestamp", &track.timestamp.to_string()), ("sk", sk),
        ], &api, &secret)?;
        accepted(&data)?;
        return Ok(Done::Submitted);
    }
    let token = authorize(&api, cancelled)?;
    if cancelled.load(Ordering::Acquire) { return Err(CANCELLED); }
    let data = request("auth.getSession", &[("token", &token)], &api, &secret)?;
    let (name, key) = session(&data["session"])?;
    if cancelled.load(Ordering::Acquire) { return Err(CANCELLED); }
    let value = Zeroizing::new(serde_json::json!({"name": name, "key": key}).to_string());
    set_generic_password(SERVICE, SESSION, value.as_bytes()).map_err(|e| {
        tracing::warn!(code = e.code(), "Last.fm session save failed");
        STORAGE
    })?;
    Ok(Done::Connected(name.to_owned()))
}

#[derive(Default)]
pub(super) struct Client {
    status: LastFmStatus,
    initialized: bool,
    pending: Option<mpsc::Receiver<Result<Done>>>,
    cancel: Arc<AtomicBool>,
    removing: bool,
}

impl Drop for Client {
    fn drop(&mut self) { self.cancel.store(true, Ordering::Release); }
}

impl Client {
    fn launch(&mut self, work: Work, ctx: &egui::Context) {
        self.status.connecting = matches!(work, Work::Connect);
        self.status.message = match work {
            Work::Connect => "Authorize Valor in your browser within five minutes.",
            Work::Restore => "Reading your session from Keychain…",
            Work::Forget => "Removing your session…",
            Work::Submit(_) => "Submitting a play…",
        };
        let (tx, rx) = mpsc::channel();
        self.cancel = Arc::default();
        let cancel = self.cancel.clone();
        let wake = ctx.clone();
        match std::thread::Builder::new().name("valor-lastfm".into()).spawn(move || {
            let result = run(work, &cancel);
            if let Err(reason) = &result { tracing::warn!(reason, "Last.fm operation ended"); }
            let _ = tx.send(result);
            wake.request_repaint();
        }) {
            Ok(_) => {
                self.pending = Some(rx);
                self.status.busy = true;
            }
            Err(error) => {
                tracing::warn!(%error, "Last.fm worker unavailable");
                self.status.connecting = false;
                self.status.message = "Could not start Last.fm. Try again.";
            }
        }
        self.status.publish(ctx);
    }

    pub(super) fn submit(&mut self, track: Track, ctx: &egui::Context) {
        if self.status.enabled && self.pending.is_none() && self.status.name.is_some() {
            self.launch(Work::Submit(track), ctx);
        }
    }
}

impl super::ValorShellApp {
    pub(super) fn update_lastfm(&mut self, ctx: &egui::Context) {
        use LastFmAction::*;
        let client = &mut self.lastfm;
        let s = &mut self.state.settings;
        let before = (s.lastfm_linked, s.lastfm_scrobble);
        if !client.initialized {
            client.initialized = true;
            if s.lastfm_linked { client.launch(Work::Restore, ctx); }
            else { s.lastfm_scrobble = false; }
        }
        match LastFmAction::take(ctx) {
            Some(Connect) if client.pending.is_none() && client.status.name.is_none() => {
                client.launch(Work::Connect, ctx);
            }
            Some(Disconnect) => {
                client.cancel.store(true, Ordering::Release);
                client.removing = true;
                client.status = LastFmStatus::default();
                s.lastfm_linked = false;
                s.lastfm_scrobble = false;
            }
            Some(Cancel) if client.status.connecting => {
                client.cancel.store(true, Ordering::Release);
                client.status.message = "Cancelling sign-in…";
            }
            Some(Enable(on)) if client.status.name.is_some() => {
                s.lastfm_scrobble = on;
                if !on { client.cancel.store(true, Ordering::Release); }
            }
            _ => {}
        }
        let finished = client.pending.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("Last.fm worker stopped. Try again.")),
        });
        if let Some(result) = finished {
            client.pending = None;
            client.status.busy = false;
            client.status.connecting = false;
            client.status.message = match result {
                Ok(Done::Connected(_)) if client.cancel.load(Ordering::Acquire) => {
                    client.removing = true;
                    CANCELLED
                }
                Ok(Done::Connected(name)) => {
                    client.status.name = Some(name);
                    s.lastfm_linked = true;
                    if s.lastfm_scrobble { "Connected." } else { "Connected. Turn on submissions to share eligible plays." }
                }
                Ok(Done::Removed) => "Disconnected. You can also revoke Valor in Last.fm settings.",
                Ok(Done::Submitted) => "Last.fm accepted your last play.",
                Err(INVALID) => {
                    s.lastfm_scrobble = false;
                    s.lastfm_linked = false;
                    client.status.name = None;
                    INVALID
                }
                Err(message) => message,
            };
        }
        if client.removing && client.pending.is_none() {
            client.removing = false;
            client.launch(Work::Forget, ctx);
        }
        client.status.enabled = client.status.name.is_some() && s.lastfm_scrobble && s.lastfm_linked;
        client.status.publish(ctx);
        self.music.configure_lastfm(client.status.enabled, &s.vlc_history_exclusions);
        if before != (s.lastfm_linked, s.lastfm_scrobble) { self.state.persist_settings(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lastfm_callback_requires_exact_origin_and_nonce() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let token = "a".repeat(32);
        let send = |authority: &str, query: &str| {
            let mut socket = TcpStream::connect(&host).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            write!(socket, "GET /lastfm/?{query} HTTP/1.1\r\nHost: {authority}\r\n\r\n").unwrap();
            let result = receive(listener.accept().unwrap().0, &host, "expected");
            let mut html = String::new();
            socket.read_to_string(&mut html).unwrap();
            assert!(!html.contains(&token));
            assert!(html.contains("Cache-Control: no-store"));
            result
        };
        let good = format!("state=expected&token={token}");
        assert!(send("example.org", &good).is_none());
        assert!(send(&host, &format!("state=wrong&token={token}")).is_none());
        assert!(send(&host, &format!("{good}&token={token}")).is_none());
        assert!(send(&host, "state=expected&token=bad").is_none());
        assert_eq!(send(&host, &good), Some(token));
    }

    #[test]
    fn lastfm_signing_session_and_submission_responses() {
        let params = BTreeMap::from([("token", "test"), ("method", "auth.getSession"), ("api_key", "demo")]);
        assert_eq!(signature(&params, "secret"), "8f57fc68ac33227a18c24700b5a0fd32");
        assert!(session(&json!({"name":"demo","key":"truncated"})).is_err());
        assert!(session(&json!({"name":"demo","key":"a".repeat(32)})).is_ok());
        assert_eq!(response(403, json!({"error":9})).unwrap_err(), INVALID);
        assert!(response(200, json!({"error":13})).is_err());
        assert!(response(302, json!({})).is_err());
        assert!(accepted(&json!({"scrobbles":{"@attr":{"accepted":"0","ignored":"1"}}})).is_err());
        assert!(accepted(&json!({"scrobbles":{"@attr":{"accepted":1}}})).is_ok());
    }

    #[test]
    fn lastfm_thresholds_and_private_metadata() {
        let tags = ("Artist".into(), "Title".into());
        assert!(Listen::default().advance(30., 30., Some(&tags)).is_none());
        assert!(Listen::default().advance(60., 100., None).is_none());
        let unsafe_tags = ("Artist".into(), "https://example.org/song?key=private".into());
        assert!(Listen::default().advance(60., 100., Some(&unsafe_tags)).is_none());
        let mut play = Listen::default();
        assert!(play.advance(239., 900., Some(&tags)).is_none());
        assert!(play.advance(1., 900., Some(&tags)).is_some());
        play.clear_progress();
        assert!(play.advance(300., 900., Some(&tags)).is_none());
    }
}

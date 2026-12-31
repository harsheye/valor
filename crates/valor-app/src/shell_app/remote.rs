use egui::Context;
use ring::{digest, hmac, rand::{SecureRandom, SystemRandom}};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc},
    time::{Duration, Instant},
};
use valor_core::settings::WebRemote;
use valor_ui::skins::vlc::settings_pages::RemoteStatus;

#[derive(Default)]
pub(super) struct Remote {
    config: Option<WebRemote>,
    stop: Arc<AtomicBool>,
    status: Option<mpsc::Receiver<RemoteStatus>>,
    commands: Option<mpsc::Receiver<(Instant, i32)>>,
}

impl Drop for Remote {
    fn drop(&mut self) { self.stop.store(true, Ordering::Release); }
}

impl Remote {
    pub(super) fn poll(&mut self, config: WebRemote, ctx: &Context) -> Option<i32> {
        if self.config != Some(config) {
            *self = Self::default();
            self.config = Some(config);
            RemoteStatus::clear(ctx);
            if !config.enabled { return None; }
            let port = config.port;
            if port < 1024 {
                RemoteStatus::Error("Select a port from 1024 to 65535.").publish(ctx);
                return None;
            }
            let (tx, rx) = mpsc::sync_channel(8);
            let (notify, updates) = mpsc::channel();
            self.commands = Some(rx);
            self.status = Some(updates);
            let stop = self.stop.clone();
            let wake = ctx.clone();
            let result = std::thread::Builder::new().name("valor-remote".into()).spawn(move || {
                if let Err(error) = serve(port, wake.clone(), stop, notify.clone(), tx) {
                    tracing::warn!(port, %error, "Playback remote failed");
                    let message = match error.kind() {
                        io::ErrorKind::AddrInUse => "Port in use. Turn off and change the port.",
                        io::ErrorKind::AddrNotAvailable => "Join a private network and toggle to retry.",
                        _ => "Could not start HTTPS. Toggle to retry.",
                    };
                    let _ = notify.send(RemoteStatus::Error(message));
                    wake.request_repaint();
                }
            });
            if let Err(error) = result {
                tracing::warn!(port, %error, "Could not start remote worker");
                RemoteStatus::Error("Could not start remote. Toggle to retry.").publish(ctx);
            }
        }
        if let Some(status) = &self.status {
            for update in status.try_iter() { update.publish(ctx); }
        }
        for (when, key) in self.commands.as_ref()?.try_iter() {
            if when.elapsed() < Duration::from_secs(2) {
                ctx.request_repaint();
                return Some(key);
            }
        }
        None
    }
}

struct Session {
    host: String,
    key: hmac::Key,
    tag: hmac::Tag,
    commands: mpsc::SyncSender<(Instant, i32)>,
    ctx: Context,
}

// Bound the complete handshake and header read even for a trickling peer.
struct TimedSocket(TcpStream, Instant);

impl Read for TimedSocket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if Instant::now() >= self.1 { return Err(io::ErrorKind::TimedOut.into()); }
        self.0.read(bytes)
    }
}

impl Write for TimedSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if Instant::now() >= self.1 { return Err(io::ErrorKind::TimedOut.into()); }
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> { self.0.flush() }
}

impl Session {
    fn route(&self, req: &httparse::Request<'_, '_>) -> &'static str {
        let header = |name: &str| {
            let mut values = req.headers.iter().filter(|h| h.name.eq_ignore_ascii_case(name));
            let first = values.next()?.value;
            values.next().is_none().then_some(first)
        };
        if header("host") != Some(self.host.as_bytes()) || req.version != Some(1) {
            return "400 Bad Request";
        }
        if req.method == Some("GET") && req.path == Some("/") { return "200 OK"; }
        if req.method != Some("POST") || header("origin") != Some(format!("https://{}", self.host).as_bytes()) {
            return "403 Forbidden";
        }
        let Some(token) = header("authorization").and_then(|v| v.strip_prefix(b"Bearer ")) else {
            return "401 Unauthorized";
        };
        if hmac::verify(&self.key, token, self.tag.as_ref()).is_err() { return "401 Unauthorized"; }
        let key = match req.path {
            Some("/pair") => return "204 No Content",
            Some("/toggle") => 1,
            Some("/next") => 2,
            Some("/previous") => 3,
            _ => return "404 Not Found",
        };
        if self.commands.try_send((Instant::now(), key)).is_err() { return "503 Busy"; }
        self.ctx.request_repaint();
        "204 No Content"
    }

    fn handle(&self, socket: TcpStream, config: Arc<rustls::ServerConfig>) -> io::Result<()> {
        // A BSD accept can inherit the listener's nonblocking mode. The TLS
        // worker uses bounded blocking reads throughout the handshake.
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        socket.set_write_timeout(Some(Duration::from_secs(3)))?;
        let connection = rustls::ServerConnection::new(config).map_err(io::Error::other)?;
        let mut stream = rustls::StreamOwned::new(connection, TimedSocket(socket, Instant::now() + Duration::from_secs(5)));
        let mut buf = [0; 8192];
        let mut n = 0;
        let start = Instant::now();
        let status = loop {
            if n == buf.len() { break "431 Headers Too Large"; }
            if start.elapsed() > Duration::from_secs(5) { return Ok(()); }
            let size = stream.read(&mut buf[n..])?;
            if size == 0 { return Ok(()); }
            n += size;
            let mut headers = [httparse::EMPTY_HEADER; 48];
            let mut req = httparse::Request::new(&mut headers);
            match req.parse(&buf[..n]) {
                Ok(httparse::Status::Partial) => continue,
                Ok(httparse::Status::Complete(_)) => break self.route(&req),
                Err(_) => break "400 Bad Request",
            }
        };
        let page = if status == "200 OK" { include_str!("remote.html") } else { "" };
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'\r\nConnection: close\r\n")?;
        if !status.starts_with("204") { write!(stream, "Content-Length: {}\r\n", page.len())?; }
        write!(stream, "\r\n{page}")?;
        stream.conn.send_close_notify();
        stream.flush()
    }
}

fn same_lan(ip: Ipv4Addr, mask: Ipv4Addr, peer: Ipv4Addr) -> bool {
    let mask = u32::from(mask);
    ip.is_private() && peer.is_private() && mask.leading_ones() >= 8
        && mask.leading_ones() + mask.trailing_zeros() == 32
        && (u32::from(ip) & mask) == (u32::from(peer) & mask)
}

fn serve(port: u16, ctx: Context, stop: Arc<AtomicBool>, status: mpsc::Sender<RemoteStatus>,
         commands: mpsc::SyncSender<(Instant, i32)>) -> io::Result<()> {
    let (ip, mask) = valor_core::net::detect_all_local_lan_interfaces().into_iter()
        .find(|&(ip, mask)| same_lan(ip, mask, ip) && !mask.is_broadcast())
        .ok_or(io::ErrorKind::AddrNotAvailable)?;
    let listener = TcpListener::bind((ip, port))?;
    serve_on(listener, move |peer| same_lan(ip, mask, peer), ctx, stop, status, commands)
}

fn serve_on(listener: TcpListener, allowed: impl Fn(Ipv4Addr) -> bool, ctx: Context,
            stop: Arc<AtomicBool>, status: mpsc::Sender<RemoteStatus>,
            commands: mpsc::SyncSender<(Instant, i32)>) -> io::Result<()> {
    let SocketAddr::V4(addr) = listener.local_addr()? else { return Err(io::ErrorKind::InvalidInput.into()); };
    let ip = addr.ip();
    let port = addr.port();
    let host = listener.local_addr()?.to_string();
    let identity = rcgen::generate_simple_self_signed(vec![ip.to_string()]).map_err(io::Error::other)?;
    let der = identity.cert.der().clone();
    let fingerprint = hex::encode(digest::digest(&digest::SHA256, &der));
    let tls = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13]).map_err(io::Error::other)?
        .with_no_client_auth().with_single_cert(vec![der], rustls::pki_types::PrivatePkcs8KeyDer::from(
            identity.key_pair.serialize_der()).into()).map_err(io::Error::other)?;
    let rng = SystemRandom::new();
    let mut bytes = [0; 16];
    rng.fill(&mut bytes).map_err(|_| io::Error::other("Token generation failed"))?;
    let token = hex::encode(bytes);
    let key = hmac::Key::generate(hmac::HMAC_SHA256, &rng).map_err(|_| io::Error::other("Key generation failed"))?;
    let tag = hmac::sign(&key, token.as_bytes());
    let session = Arc::new(Session { host: host.clone(), key, tag, commands, ctx: ctx.clone() });
    let tls = Arc::new(tls);
    listener.set_nonblocking(true)?;
    if status.send(RemoteStatus::Ready { host, token, fingerprint }).is_err() { return Ok(()); }
    tracing::info!(port, "HTTPS playback remote started");
    ctx.request_repaint();
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((socket, SocketAddr::V4(addr))) if allowed(*addr.ip()) => {
                if Arc::strong_count(&session) > 4 { continue; }
                let (session, tls) = (session.clone(), tls.clone());
                std::thread::Builder::new().name("remote-request".into()).spawn(move || {
                    if let Err(error) = session.handle(socket, tls) {
                        tracing::debug!(cause = ?error.kind(), "Remote request ended");
                    }
                })?;
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(40)),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    tracing::info!(port, "HTTPS playback remote stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlc_remote_access() {
        let ip = Ipv4Addr::new(192, 168, 1, 20);
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        assert!(same_lan(ip, mask, Ipv4Addr::new(192, 168, 1, 33)));
        assert!(!same_lan(ip, mask, Ipv4Addr::new(192, 168, 2, 33)));
        assert!(!same_lan(ip, mask, Ipv4Addr::new(8, 8, 8, 8)));
        let (commands, rx) = mpsc::sync_channel(1);
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"fixture");
        let tag = hmac::sign(&key, b"test-only");
        let session = Session { host: "localhost:8080".into(), key, tag, commands, ctx: Context::default() };
        let request = |method: &str, path: &str, host: &str, origin: &str, token: &str| {
            let data = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nAuthorization: Bearer {token}\r\n\r\n");
            let mut headers = [httparse::EMPTY_HEADER; 16];
            let mut req = httparse::Request::new(&mut headers);
            assert!(req.parse(data.as_bytes()).unwrap().is_complete());
            session.route(&req)
        };
        let host = "localhost:8080";
        let origin = "https://localhost:8080";
        assert_eq!(request("POST", "/next", host, origin, "wrong"), "401 Unauthorized");
        assert_eq!(request("POST", "/next", host, "https://example.org", "test-only"), "403 Forbidden");
        assert_eq!(request("POST", "/next", "example.org", origin, "test-only"), "400 Bad Request");
        assert_eq!(request("GET", "/next", host, origin, "test-only"), "403 Forbidden");
        assert_eq!(request("POST", "/open", host, origin, "test-only"), "404 Not Found");
        assert!(rx.try_recv().is_err());
        assert_eq!(request("POST", "/next", host, origin, "test-only"), "204 No Content");
        assert_eq!(request("POST", "/toggle", host, origin, "test-only"), "503 Busy");
        assert_eq!(rx.try_recv().unwrap().1, 2);
    }

    #[test]
    fn vlc_remote_https() {
        let mut previous = String::new();
        for round in 0..2 {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let addr = listener.local_addr().unwrap();
            let (status, ready) = mpsc::channel();
            let (commands, rx) = mpsc::sync_channel(8);
            let stop = Arc::new(AtomicBool::new(false));
            let flag = stop.clone();
            let worker = std::thread::spawn(move || serve_on(listener, |ip| ip.is_loopback(),
                Context::default(), flag, status, commands));
            let RemoteStatus::Ready { host, token, fingerprint } =
                ready.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("No remote") };
            assert_eq!(host, addr.to_string());
            assert_eq!(fingerprint.len(), 64);
            assert!(previous != token);
            // Loopback only. Feed the ephemeral credential through stdin, never argv.
            let post = |credential: &str| {
                use std::process::{Command, Stdio};
                let mut child = Command::new("curl").args(["-q", "--silent", "--show-error", "--insecure", "--noproxy", "*",
                    "--max-time", "5", "-X", "POST", "-H", &format!("Origin: https://{host}"),
                    "-H", "@-", "-w", "%{http_code}", &format!("https://{host}/toggle")])
                    .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
                writeln!(child.stdin.take().unwrap(), "Authorization: Bearer {credential}").unwrap();
                let result = child.wait_with_output().unwrap();
                assert!(result.status.success(), "Loopback HTTPS client exited with {}", result.status);
                result.stdout
            };
            assert_eq!(post(&previous), b"401");
            assert!(rx.try_recv().is_err());
            assert_eq!(post(&token), b"204");
            assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap().1, 1);
            if round == 0 {
                if let Some(script) = std::env::var_os("VALOR_REMOTE_BROWSER_TEST") {
                    use std::process::{Command, Stdio};
                    let mut browser = Command::new("node").arg(script).arg(&host)
                        .stdin(Stdio::piped()).spawn().unwrap();
                    writeln!(browser.stdin.take().unwrap(), "{token}").unwrap();
                    assert!(browser.wait().unwrap().success());
                    assert_eq!(rx.try_iter().map(|v| v.1).collect::<Vec<_>>(), [1, 3, 2]);
                }
            }
            previous = token;
            stop.store(true, Ordering::Release);
            worker.join().unwrap().unwrap();
            assert!(TcpStream::connect_timeout(&addr, Duration::from_secs(1)).is_err());
        }
    }
}

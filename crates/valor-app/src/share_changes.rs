//! A single nonblocking fanout loop handles all subscribed peers. It
//! transmits no media names, credentials or library data. Clients retrieve
//! the encrypted delta using the ordinary, authorized catalog request.
use super::*;
use std::{sync::mpsc, time::Instant};

const MAX_WATCHERS: usize = 32;
const HEADER: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";

pub(super) struct Subscriber {
    socket: TcpStream,
    token: String,
    revision: String,
    viewer: Option<u128>,
    last: Instant,
}

pub(super) type Sender = mpsc::SyncSender<Subscriber>;

pub(super) fn start(snapshot: Arc<RwLock<ValorShareSnapshot>>, stop: Arc<AtomicBool>) -> Sender {
    let (tx, rx) = mpsc::sync_channel::<Subscriber>(MAX_WATCHERS);
    std::thread::spawn(move || {
        let mut peers = Vec::<Subscriber>::new();
        let mut tick = Instant::now();
        while !stop.load(Ordering::Acquire) {
            let wait = tick.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(mut next) => {
                    peers.retain(|p| p.token != next.token);
                    if peers.len() < MAX_WATCHERS
                        && next.socket.set_nonblocking(true).is_ok()
                        && next.socket.write_all(HEADER).is_ok()
                    {
                        peers.push(next);
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let now = Instant::now();
            if now < tick {
                continue;
            }
            tick = now + Duration::from_secs(1);
            if peers.is_empty() {
                continue;
            }
            let unix = chrono::Utc::now().timestamp();
            let snap = snapshot.read();
            let revision = catalog_revision(&snap, unix);
            peers.retain(|p| {
                snap.sessions
                    .get(&p.token)
                    .is_some_and(|s| s.expires_at > unix)
            });
        // A connected catalog subscriber may be idle between stream requests.
        {
            let mut clients = snap.recent_clients.lock();
            for peer in &peers {
                if let Ok(addr) = peer.socket.peer_addr() {
                    clients.insert(addr.ip().to_string(), unix);
                }
            }
        }
            let sessions = snap.hls_sessions.clone();
            drop(snap);
            let mut signals = Vec::new();
            for s in sessions.lock().values() {
                if s.pace.slow && !s.handle.is_throttled() && s.last_access.elapsed().as_secs() < 20
                {
                    let code = match s.height {
                        480 => b'1',
                        720 => b'2',
                        1080 => b'3',
                        _ => continue,
                    };
                    signals.extend(s.viewers.desktop.iter().map(|id| (*id, code)));
                }
            }
            peers.retain_mut(|p| {
                if !matches!(p.socket.peek(&mut [0]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock) {
                    return false;
                }
                let code = if p.revision != revision {
                    p.revision.clone_from(&revision);
                    b'!'
                } else if let Some((_, code)) = signals.iter().find(|(id, _)| Some(*id) == p.viewer) {
                    *code
                } else if now.duration_since(p.last) >= Duration::from_secs(12) {
                    b'.'
                } else { return true };
                p.last = now;
                p.socket.write_all(&[code]).is_ok()
            });
        }
    });
    tx
}

pub(super) fn subscribe(
    mut socket: TcpStream,
    snapshot: &RwLock<ValorShareSnapshot>,
    tx: &Sender,
    headers: &HashMap<String, String>,
    query: &HashMap<String, String>,
    now: i64,
) {
    let token = headers.get("x-valor-token").cloned().unwrap_or_default();
    if !snapshot
        .read()
        .sessions
        .get(&token)
        .is_some_and(|s| s.expires_at > now)
    {
        write_simple(
            &mut socket,
            "401 Unauthorized",
            "text/plain",
            b"Session expired",
        );
        return;
    }
    let viewer = headers
        .get("x-valor-viewer")
        .and_then(|id| u128::from_str_radix(id, 16).ok());
    let revision = query.get("since").cloned().unwrap_or_default();
    let _ = tx.try_send(Subscriber {
        socket,
        token,
        revision,
        viewer,
        last: Instant::now(),
    });
}

pub(crate) struct Feed {
    socket: TcpStream,
    last: Instant,
}

impl Feed {
    // Subscribe only to native LAN origins. Proxies, TLS and older
    // versions continue to use the existing timed catalog checks.
    pub fn connect(base: &str, token: &str, revision: &str, viewer: &str) -> Option<Self> {
        let addr: SocketAddr = base
            .trim_end_matches('/')
            .strip_prefix("http://")?
            .parse()
            .ok()?;
        if token.contains(['\r', '\n'])
            || !revision.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        {
            return None;
        }
        let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
        socket
            .set_write_timeout(Some(Duration::from_secs(2)))
            .ok()?;
        socket.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        write!(socket,"GET /api/valor/changes?since={revision} HTTP/1.1\r\nHost: {addr}\r\nX-Valor-Token: {token}\r\nX-Valor-Viewer: {viewer}\r\n\r\n").ok()?;
        let mut header = [0; HEADER.len()];
        socket.read_exact(&mut header).ok()?;
        if header != HEADER {
            return None;
        }
        socket.set_nonblocking(true).ok()?;
        Some(Self {
            socket,
            last: Instant::now(),
        })
    }

    pub fn drain(&mut self, now: Instant) -> Option<(bool, Option<u32>)> {
        let mut data = [0; 128];
        match self.socket.read(&mut data) {
            Ok(0) => None,
            Ok(n) => {
                self.last = now;
                let height = data[..n].iter().rev().find_map(|code| match code {
                    b'1' => Some(480),
                    b'2' => Some(720),
                    b'3' => Some(1080),
                    _ => None,
                });
                Some((data[..n].contains(&b'!'), height))
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && now.saturating_duration_since(self.last) < Duration::from_secs(30) =>
            {
                Some((false, None))
            }
            _ => None,
        }
    }
}

const PORT: u16 = 9474;
const NOTICE: &[u8] = b"VALOR_RESCAN_V1";

pub(crate) fn listener() -> Option<UdpSocket> {
    if cfg!(test) {
        return None;
    }
    let socket = UdpSocket::bind(("0.0.0.0", PORT)).ok()?;
    socket.set_nonblocking(true).ok()?;
    Some(socket)
}

pub(crate) fn pending(socket: &UdpSocket) -> bool {
    let mut changed = false;
    let mut buf = [0; 64];
    for _ in 0..32 {
        let Ok((n, _)) = socket.recv_from(&mut buf) else {
            break;
        };
        changed |= &buf[..n] == NOTICE;
    }
    changed
}

pub(super) fn announce(settings: &ValorShareSettings) {
    if cfg!(test) || settings.private_sharing || !settings.enabled {
        return;
    }
    std::thread::spawn(|| {
        for (ip, mask) in valor_core::net::detect_all_local_lan_interfaces() {
            let Some(addr) = valor_core::net::directed_broadcast(ip, mask) else {
                continue;
            };
            if let Ok(socket) = UdpSocket::bind((ip, 0)) {
                let _ = socket.set_broadcast(true);
                let _ = socket.send_to(NOTICE, (addr, PORT));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rescan_hints_ignore_unrelated_packets_and_coalesce() {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        socket.send_to(b"other", addr).unwrap();
        socket.peek_from(&mut [0; 64]).unwrap();
        socket.set_nonblocking(true).unwrap();
        assert!(!pending(&socket));
        for _ in 0..3 {
            socket.send_to(NOTICE, addr).unwrap();
        }
        let until = Instant::now() + Duration::from_secs(2);
        while !pending(&socket) {
            assert!(Instant::now() < until);
            std::thread::yield_now();
        }
    }
}

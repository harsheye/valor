use super::{ServerWorkerMsg, ValorShellApp};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use valor_core::settings::MediaServerConfig;
use valor_ui::shell_state::ServerMediaItem;

#[cfg(windows)]
mod addresses {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::{NetworkManagement::IpHelper::*, Networking::WinSock::AF_INET};

    static CHANGED: AtomicBool = AtomicBool::new(false);
    unsafe extern "system" fn notify(
        _: *const std::ffi::c_void,
        _: *const MIB_UNICASTIPADDRESS_ROW,
        _: MIB_NOTIFICATION_TYPE,
    ) {
        CHANGED.store(true, Ordering::Release);
    }

    pub struct Watch(usize);
    impl Watch {
        pub fn new() -> Self {
            let mut handle = std::ptr::null_mut();
            // The callback uses only a static flag. No UI data crosses the OS callback.
            let status = unsafe {
                NotifyUnicastIpAddressChange(
                    AF_INET,
                    Some(notify),
                    std::ptr::null(),
                    0,
                    &mut handle,
                )
            };
            Self(if status == 0 { handle as usize } else { 0 })
        }
        pub fn changed(&self) -> bool {
            CHANGED.swap(false, Ordering::AcqRel)
        }
    }
    impl Drop for Watch {
        fn drop(&mut self) {
            if self.0 != 0 {
                // The handle belongs to this registration for its entire lifetime.
                unsafe {
                    CancelMibChangeNotify2(self.0 as _);
                }
            }
        }
    }
}

pub(super) fn viewer() -> &'static str {
    static VIEWER: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VIEWER.get_or_init(|| crate::valor_share::generate_random_hex(16))
}

pub(super) struct Session {
    pub supports_feed: bool,
    pub feed: Option<crate::valor_share::changes::Feed>,
    pub key: [u8; 32],
    pub token: String,
    pub revision: String,
    pub created: Instant,
}

#[derive(Default)]
struct Peer {
    next: Option<Instant>,
    failures: usize,
    idle: u8,
    session: Option<Session>,
}

impl Peer {
    fn after_catalog(&mut self, now: Instant, unchanged: bool, subscribed: bool) {
        self.idle = if unchanged {
            self.idle.saturating_add(1)
        } else {
            0
        };
        let delay = if subscribed {
            240
        } else {
            [15, 30, 60, 90][usize::from(self.idle).min(3)]
        };
        self.next = Some(now + Duration::from_secs(delay));
    }

    fn finish(&mut self, now: Instant, success: bool, valor: bool) {
        self.failures = if success {
            0
        } else {
            self.failures.saturating_add(1)
        };
        let delay = match self.failures {
            0 if valor => 30,
            0 => 60,
            n => [2, 5, 10, 30, 60][(n - 1).min(4)],
        };
        self.next = Some(now + Duration::from_secs(delay));
    }
}

pub(super) struct Scheduler {
    peers: HashMap<String, Peer>,
    running: HashSet<String>,
    manual: HashSet<String>,
    next_poll: Instant,
    next_scan: Instant,
    scan_floor: Instant,
    notices: Option<std::net::UdpSocket>,
    next_purge: Instant,
    pub scan: u64,
    pub sync_play_pending: bool,
    #[cfg(windows)]
    watch: addresses::Watch,
    last_route: Option<std::net::IpAddr>,
    next_route_check: Instant,
    last_persist: Instant,
    cache_tx: mpsc::SyncSender<()>,
    pending_cache: Arc<Mutex<Option<Vec<ServerMediaItem>>>>,
}

/// Replace changed rows in place so a position update does not reorder
/// the catalog. A fingerprint can also exist on a different server.
pub(super) fn merge_delta(
    rows: &mut Vec<ServerMediaItem>,
    id: &str,
    items: Vec<ServerMediaItem>,
    removed: &HashSet<String>,
) {
    let mut patch = items.into_iter().map(Some).collect::<Vec<_>>();
    let mut indices: HashMap<_, _> = patch
        .iter()
        .enumerate()
        .filter_map(|(i, entry)| Some((entry.as_ref()?.fingerprint.clone(), i)))
        .collect();
    rows.retain_mut(|row| {
        if row.server_id != id {
            return true;
        }
        if removed.contains(&row.fingerprint) {
            return false;
        }
        if let Some(updated) = indices
            .remove(&row.fingerprint)
            .and_then(|i| patch[i].take())
        {
            *row = updated;
        }
        true
    });
    rows.extend(patch.into_iter().flatten());
}

fn local_route() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    // Select the outbound interface locally, without transmitting a packet.
    socket.connect("192.0.2.1:80").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

impl Scheduler {
    pub fn new(db: valor_core::Database) -> Self {
        let now = Instant::now();
        // Coalesce bursts of updates while SQLite is busy. At most one newer
        // snapshot waits behind the write in progress.
        let (cache_tx, rx) = mpsc::sync_channel::<()>(1);
        let pending_cache = Arc::new(Mutex::new(None::<Vec<ServerMediaItem>>));
        let pending = pending_cache.clone();
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                let snapshot = pending.lock().unwrap().take();
                let Some(snapshot) = snapshot else { continue };
                if let Ok(json) = serde_json::to_string(&snapshot) {
                    let _ = db.set_kv("cached_remote_items", &json);
                }
            }
        });
        Self {
            peers: HashMap::new(),
            running: HashSet::new(),
            manual: HashSet::new(),
            next_poll: now,
            next_scan: now,
            scan_floor: now,
            notices: crate::valor_share::changes::listener(),
            next_purge: now + Duration::from_secs(60),
            scan: 0,
            sync_play_pending: false,
            #[cfg(windows)]
            watch: addresses::Watch::new(),
            last_route: local_route(),
            next_route_check: now + Duration::from_secs(3),
            last_persist: now,
            cache_tx,
            pending_cache,
        }
    }

    pub fn cache(&self, items: &[ServerMediaItem]) {
        let snapshot = items.to_vec();
        let previous = self.pending_cache.lock().unwrap().replace(snapshot);
        drop(previous);
        let _ = self.cache_tx.try_send(());
    }

    pub fn invalidate(&mut self, id: &str) {
        self.peers.remove(id);
        self.next_poll = Instant::now();
    }

    pub fn force_all(&mut self, servers: &[MediaServerConfig]) {
        self.manual.extend(servers.iter().map(|s| s.id.clone()));
        self.next_poll = Instant::now();
    }

    fn network_changed(&mut self, now: Instant) -> bool {
        #[cfg(windows)]
        let signalled = self.watch.changed();
        #[cfg(not(windows))]
        let signalled = false;
        if !signalled && now < self.next_route_check {
            return false;
        }
        let route = local_route();
        let changed = signalled || route != self.last_route;
        self.last_route = route;
        self.next_route_check = now + Duration::from_secs(3);
        changed
    }
}

impl ValorShellApp {
    pub(super) fn scan_lan(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if self.state.network_scanning_lan {
            self.lan.next_scan = now + Duration::from_secs(2);
            return;
        }
        self.lan.scan = self.lan.scan.wrapping_add(1);
        let generation = self.lan.scan;
        self.lan.scan_floor = now + Duration::from_secs(10);
        self.lan.next_scan =
            now + Duration::from_secs(if self.lan.notices.is_some() { 300 } else { 120 });
        self.state.network_scanning_lan = true;
        self.state.network_lan_scan_done = false;
        self.state.network_lan_scan_started_at = Some(now);
        let port = self.state.settings.valor_share.port;
        let id = self.state.settings.valor_share.instance_id.clone();
        let tx = self.lan_scan_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let interfaces = valor_core::net::detect_all_local_lan_interfaces();
            let peers = crate::valor_share::discover_on_interfaces(
                Duration::from_millis(1200),
                &id,
                port,
                &interfaces,
            );
            let _ = tx.send((generation, peers, interfaces));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_lan_servers(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if now < self.lan.next_poll {
            return;
        }
        self.lan.next_poll = now + Duration::from_millis(500);
        // A quiet window still needs to drain notifications and notice a
        // route change. No peer requests are issued until their deadlines.
        ctx.request_repaint_after(
            if self
                .lan
                .peers
                .values()
                .any(|p| p.session.as_ref().is_some_and(|s| s.feed.is_some()))
            {
                Duration::from_millis(500)
            } else {
                Duration::from_secs(2)
            },
        );
        // Announcements are only hints. Never accept an address from a notice.
        if self
            .lan
            .notices
            .as_ref()
            .is_some_and(crate::valor_share::changes::pending)
        {
            self.lan.next_scan = self.lan.next_scan.min(self.lan.scan_floor.max(now));
        }
        if self.lan.network_changed(now) {
            self.lan.peers.clear();
            self.player.network_changed(None);
            self.scan_lan(ctx);
            if self.state.cast_modal_open || self.state.cast_snapshot.device.is_some() {
                self.cast.rescan();
            }
        } else if now >= self.lan.next_scan && !self.state.network_scanning_lan {
            self.scan_lan(ctx);
        }
        if now >= self.lan.next_purge {
            self.purge_stale_remote_cache();
            self.lan.next_purge = now + Duration::from_secs(3600);
        }
        let servers = &self.state.settings.media_servers;
        self.lan
            .peers
            .retain(|id, _| servers.iter().any(|s| s.id == *id));
        self.lan
            .manual
            .retain(|id| servers.iter().any(|s| s.id == *id));
        // Drain all feeds even when three slower peers are still connecting.
        for server in servers {
            if !server.auto_sync {
                if let Some(peer) = self.lan.peers.get_mut(&server.id) {
                    peer.session = None;
                }
                continue;
            }
            let Some(peer) = self.lan.peers.get_mut(&server.id) else {
                continue;
            };
            let Some(s) = peer.session.as_mut() else {
                continue;
            };
            let Some(feed) = &mut s.feed else { continue };
            match feed.drain(now) {
                Some((changed, height)) => {
                    if let Some(height) = height {
                        self.player.encoder_slow(&server.base_url, height);
                    }
                    if changed && peer.failures == 0 {
                        peer.next = Some(now);
                    }
                }
                None => {
                    s.feed = None;
                    if peer.failures == 0 {
                        peer.next = Some(now);
                    }
                }
            }
        }
        for server in servers {
            if self.lan.running.len() >= 3 {
                break;
            }
            if self.lan.running.contains(&server.id) {
                continue;
            }
            let forced = self.lan.manual.remove(&server.id);
            if !forced && !server.auto_sync {
                continue;
            }
            let peer = self.lan.peers.entry(server.id.clone()).or_default();
            if !forced && peer.next.is_some_and(|t| t > now) {
                continue;
            }
            let mut session = peer.session.take();
            if forced {
                if let Some(s) = &mut session {
                    s.revision.clear();
                }
            }
            self.lan.running.insert(server.id.clone());
            let mut srv = server.clone();
            let tx = self.server_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let id = srv.id.clone();
                let base = srv.base_url.clone();
                let pass = srv.password.clone();
                let result = if srv.kind == "valor" {
                    super::poll_valor_peer(&mut srv, &pass, &mut session)
                } else {
                    super::connect_and_browse_server(srv, &pass, true)
                };
                let _ = tx.send(ServerWorkerMsg::Polled {
                    id,
                    base,
                    session,
                    result: result.map(Box::new),
                });
                ctx.request_repaint();
            });
        }
        self.state.network_syncing_all =
            !self.lan.running.is_empty() || !self.lan.manual.is_empty();
    }

    pub(super) fn finish_poll(
        &mut self,
        id: String,
        base: String,
        session: Option<Session>,
        result: Result<Box<ServerWorkerMsg>, String>,
    ) -> Option<ServerWorkerMsg> {
        self.lan.running.remove(&id);
        self.lan.next_poll = Instant::now();
        self.state.network_syncing_all =
            !self.lan.running.is_empty() || !self.lan.manual.is_empty();
        let server = self
            .state
            .settings
            .media_servers
            .iter_mut()
            .find(|s| s.id == id && s.base_url == base)?;
        let peer = self.lan.peers.get_mut(&id)?;
        let now = Instant::now();
        peer.finish(now, result.is_ok(), server.kind == "valor");
        peer.session = session;
        if server.kind == "valor" && result.is_ok() {
            let unchanged = matches!(result.as_deref(), Ok(ServerWorkerMsg::Delta { items, removed, .. })
                if items.is_empty() && removed.is_empty());
            peer.after_catalog(
                now,
                unchanged,
                peer.session.as_ref().is_some_and(|s| s.feed.is_some()),
            );
        }
        if let Err(err) = &result {
            if server.kind == "valor" && peer.failures == 1 {
                self.lan.next_scan = self.lan.scan_floor.max(now);
            }
            self.state.server_status = Some(format!("{}: {err}", server.name));
            tracing::debug!(
                failures = peer.failures,
                "Server poll failed, retry scheduled"
            );
            return None;
        }
        server.last_seen_at = chrono::Utc::now().timestamp();
        if self.lan.last_persist.elapsed() >= Duration::from_secs(300) {
            self.lan.last_persist = now;
            let _ = self.state.settings.save();
        }
        if !self.state.network_syncing_all && self.lan.peers.values().all(|p| p.failures == 0) {
            self.state.server_status = Some("Connected!".into());
            self.state.network_connect_error = None;
        }
        result.ok().map(|msg| *msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_backoff_is_independent_and_resets() {
        let (mut slow, mut healthy) = (Peer::default(), Peer::default());
        let now = Instant::now();
        for expected in [2, 5, 10, 30, 60, 60] {
            slow.finish(now, false, true);
            assert_eq!(slow.next, Some(now + Duration::from_secs(expected)));
        }
        assert!(healthy.next.is_none());
        healthy.finish(now, true, false);
        assert_eq!(healthy.next, Some(now + Duration::from_secs(60)));
        slow.finish(now, true, true);
        assert_eq!(slow.next, Some(now + Duration::from_secs(30)));
        assert_eq!(slow.failures, 0);
        for delay in [30, 60, 90, 90] {
            slow.after_catalog(now, true, false);
            assert_eq!(slow.next, Some(now + Duration::from_secs(delay)));
        }
        slow.after_catalog(now, false, false);
        assert_eq!(slow.next, Some(now + Duration::from_secs(15)));
        slow.after_catalog(now, true, true);
        assert_eq!(slow.next, Some(now + Duration::from_secs(240)));
    }

    #[test]
    fn server_move_refreshes_urls_and_rejects_an_unrelated_peer() {
        use super::super::poll_valor_peer;
        use crate::valor_share::{
            tests::{mk_item, test_settings},
            ValorShareManager,
        };
        let mut settings = test_settings();
        settings.instance_id = "moving-peer".into();
        let mut share = ValorShareManager::new();
        let items = [mk_item("episode", "episode.mkv")];
        share.update_data(&settings, &items, &HashMap::new());
        let mut config = MediaServerConfig {
            id: "test".into(),
            kind: "valor".into(),
            base_url: format!("http://127.0.0.1:{}", settings.port),
            ..Default::default()
        };
        let mut session = None;
        poll_valor_peer(&mut config, "", &mut session).unwrap();
        assert_eq!(config.device_id, settings.instance_id);
        let old_token = config.token.clone();

        // A different peer takes the route during a network change.
        let mut other = ValorShareManager::new();
        let mut other_settings = test_settings();
        other_settings.instance_id = "other-peer".into();
        other.update_data(&other_settings, &items, &HashMap::new());
        config.base_url = format!("http://127.0.0.1:{}", other_settings.port);
        session = None;
        assert!(matches!(
            poll_valor_peer(&mut config, "", &mut session),
            Err(e) if e.contains("address changed")
        ));
        assert_eq!(config.token, old_token);

        // Discovery then returns the original device at a new port.
        settings.port = test_settings().port;
        share.update_data(&settings, &items, &HashMap::new());
        config.base_url = format!("http://127.0.0.1:{}", settings.port);
        let result = poll_valor_peer(&mut config, "", &mut session).unwrap();
        assert!(matches!(result, ServerWorkerMsg::Connected { items, .. }
            if items.len() == 1 && items[0].stream_url.starts_with(&config.base_url)));
        assert_ne!(config.token, old_token);
    }

    #[test]
    #[ignore = "encrypted catalog benchmark with 5,000 generated titles"]
    fn benchmark_catalog_polling() {
        use super::super::{fetch_catalog, open_peer_session};
        use crate::valor_share::{
            aead_open, gunzip_limited, peer_json_request,
            tests::{mk_item, test_settings},
            ValorShareManager,
        };
        let settings = test_settings();
        let mut manager = ValorShareManager::new();
        let mut items: Vec<_> = (0..5000)
            .map(|i| mk_item(&format!("{i:032x}"), &format!("folder/movie-{i}.mp4")))
            .collect();
        manager.update_data(&settings, &items, &HashMap::new());
        let mut server = MediaServerConfig {
            id: "bench".into(),
            kind: "valor".into(),
            base_url: format!("http://127.0.0.1:{}", settings.port),
            ..Default::default()
        };
        let mut session = open_peer_session(&mut server, "").unwrap();
        let now = Instant::now();
        let full: serde_json::Value = peer_json_request(
            &server.base_url,
            "GET",
            "/api/valor/items",
            None,
            &[
                ("X-Valor-Token", &session.token),
                ("X-Valor-Enc", "chacha20-poly1305"),
                ("X-Valor-Delta", "1"),
                ("X-Valor-Pack", "gzip"),
            ],
        )
        .unwrap();
        assert_eq!(full["packed"], true);
        let compressed = aead_open(
            &session.key,
            b"valor-items-gzip-v1",
            full["nonce"].as_str().unwrap(),
            full["ciphertext"].as_str().unwrap(),
        )
        .unwrap();
        let raw = gunzip_limited(&compressed, 128 * 1024 * 1024).unwrap();
        assert!(compressed.len() < raw.len());
        let first: super::super::PeerCatalogReply = serde_json::from_slice(&raw).unwrap();
        let initial = now.elapsed();
        assert_eq!(first.items.len(), items.len());
        session.revision = first.revision;
        let mut timings = Vec::new();
        for _ in 0..50 {
            let now = Instant::now();
            let response = fetch_catalog(&server, &session).unwrap();
            timings.push(now.elapsed());
            assert!(response.delta && response.items.is_empty() && response.removed.is_empty());
        }
        timings.sort_unstable();
        items[2500].title = "Changed".into();
        items.pop();
        manager.update_data(&settings, &items, &HashMap::new());
        let now = Instant::now();
        let delta = fetch_catalog(&server, &session).unwrap();
        let elapsed = now.elapsed();
        assert!(delta.delta && delta.items.len() == 1 && delta.removed.len() == 1);
        assert_eq!(delta.items[0].title, "Changed");
        eprintln!("Share bench catalog initial={initial:?} raw={} packed={} idle_p95={:?} changed={elapsed:?}",
            raw.len(), compressed.len(), timings[47]);
    }

    #[test]
    fn encrypted_poll_reuses_session_and_sends_only_changes() {
        use super::super::poll_valor_peer;
        use crate::valor_share::{
            tests::{mk_item, test_settings},
            ValorShareManager,
        };
        let mut settings = test_settings();
        let mut manager = ValorShareManager::new();
        let mut items = vec![
            mk_item("a", "a.mkv"),
            mk_item("b", "b.mkv"),
            mk_item("c", "c.mkv"),
        ];
        manager.update_data(&settings, &items, &HashMap::new());
        assert!(manager.last_error.is_none(), "{:?}", manager.last_error);
        let mut server = MediaServerConfig {
            id: "test".into(),
            kind: "valor".into(),
            base_url: format!("http://127.0.0.1:{}", settings.port),
            ..Default::default()
        };
        let mut session = None;
        let first = poll_valor_peer(&mut server, "", &mut session).unwrap();
        let ServerWorkerMsg::Connected {
            items: mut rows, ..
        } = first
        else {
            panic!("expected full catalog")
        };
        assert_eq!(rows.len(), 3);
        let mut other = rows[0].clone();
        other.server_id = "other".into();
        rows.push(other);
        let token = server.token.clone();
        let unchanged = poll_valor_peer(&mut server, "", &mut session).unwrap();
        assert!(
            matches!(unchanged, ServerWorkerMsg::Delta { items, removed, .. }
            if items.is_empty() && removed.is_empty())
        );
        items[0].title = "Renamed".into();
        items.pop();
        manager.update_data(&settings, &items, &HashMap::new());
        let deadline = Instant::now() + Duration::from_secs(5);
        let feed = session
            .as_mut()
            .unwrap()
            .feed
            .as_mut()
            .expect("watch registered");
        loop {
            if feed.drain(Instant::now()).expect("feed closed").0 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "catalog change was not announced"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let changed = poll_valor_peer(&mut server, "", &mut session).unwrap();
        let ServerWorkerMsg::Delta {
            items: patch,
            removed,
            ..
        } = changed
        else {
            panic!("expected delta")
        };
        assert_eq!(patch.len(), 1);
        assert_eq!(removed, ["c"]);
        merge_delta(&mut rows, &server.id, patch, &removed.into_iter().collect());
        assert_eq!(
            rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
            ["Renamed", "b", "a"]
        );
        assert_eq!(server.token, token);
        settings.rules[0].label = "Updated".into();
        manager.update_data(&settings, &items, &HashMap::new());
        let renewed = poll_valor_peer(&mut server, "", &mut session).unwrap();
        assert!(matches!(renewed, ServerWorkerMsg::Connected { items, .. } if items.len() == 2));
        assert_ne!(server.token, token);
        manager.stop();
        let feed = session.as_mut().unwrap().feed.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while feed.drain(Instant::now()).is_some() {
            assert!(
                Instant::now() < deadline,
                "notification stream survived shutdown"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

use super::{ServerWorkerMsg, ValorShellApp};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use valor_core::settings::MediaServerConfig;
use valor_ui::shell_state::ServerMediaItem;
use valor_ui::shell_state::{DiscoveredValorPeer, ShellState, NavItem};

#[derive(Default)]
pub(super) struct PeerPrompts {
    auth: std::collections::VecDeque<String>,
    seen: HashSet<String>,
    pending: std::collections::VecDeque<DiscoveredValorPeer>,
}

fn saved_peer(p: &DiscoveredValorPeer, saved: &[MediaServerConfig]) -> bool {
    saved.iter().any(|s| s.kind == "valor" && ((!p.device_id.is_empty() && s.device_id == p.device_id)
        || s.base_url.trim_end_matches('/') == p.base_url.trim_end_matches('/')))
}

impl PeerPrompts {
    pub fn update(&mut self, peers: &[DiscoveredValorPeer], saved: &[MediaServerConfig], automatic: bool) {
        let key = |p: &DiscoveredValorPeer| if p.device_id.is_empty() {
            p.base_url.clone()
        } else { format!("id:{}",p.device_id) };
        self.pending.retain_mut(|p| {
            if let Some(current) = peers.iter().find(|other| key(other)==key(p)) {
                p.clone_from(current);
                return !saved_peer(p,saved);
            }
            // An unshown peer may reappear after a missed packet.
            self.seen.remove(&key(p));
            false
        });
        for p in peers {
            if self.seen.insert(key(p)) && automatic && !saved_peer(p,saved) {
                self.pending.push_back(p.clone());
            }
        }
    }

    pub fn show(&mut self, ctx:&egui::Context, state:&mut ShellState, tokens:&valor_ui::shell_tokens::ShellTokens) -> bool {
        use egui::{Button, Frame, Id, Modal, RichText, Stroke, vec2};
        self.auth.retain(|id|state.settings.media_servers.iter().any(|s| &s.id==id));
        if let Some(server) = self.auth.front().and_then(|id|
            state.settings.media_servers.iter().find(|s| &s.id==id)).cloned() {
            let mut update = false;
            let mut later = false;
            let modal = Modal::new(Id::unique(("peer_access_changed",&server.id)))
                .frame(Frame::new().fill(tokens.card_fill).inner_margin(22).corner_radius(18)
                    .stroke(Stroke::new(1.,tokens.divider_strong)))
                .show(ctx, |ui| {
                    ui.set_width((ctx.content_rect().width()-80.).clamp(200.,410.));
                    ui.spacing_mut().item_spacing=vec2(10.,12.);
                    ui.heading("Peer access changed");
                    ui.strong(&server.name);
                    ui.label(&server.base_url);
                    ui.label("Your previous access was rejected. Sync is paused until you reconnect. Use the credentials for the folder you want to unlock.");
                    ui.horizontal_wrapped(|ui|{
                        update=ui.button("Update access").clicked();
                        later=ui.button("Later").clicked();
                    });
                });
            if update {
                state.selected_nav=NavItem::Servers;
                state.selected_folder=None;
                state.selected_series=None;
                ctx.data_mut(|d|d.insert_temp(Id::unique("valor_this_pc_main_view"),false));
                state.edit_peer_access(&server);
            }
            if update || later || modal.should_close() {self.auth.pop_front();ctx.request_repaint();}
            return false;
        }
        self.pending.retain(|p| !saved_peer(p,&state.settings.media_servers));
        let Some(peer) = self.pending.front() else {return false};
        let mut connect = false;
        let mut dismiss = false;
        let modal = Modal::new(Id::unique(("nearby_valor",&peer.base_url)))
            .frame(Frame::new().fill(tokens.card_fill).inner_margin(22).corner_radius(18)
                .stroke(Stroke::new(1.,tokens.divider_strong)))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width()-80.).clamp(200.,410.));
                ui.spacing_mut().item_spacing=vec2(10.,12.);
                ui.label(RichText::new("NEARBY VALOR SERVER").size(12.).strong().color(tokens.accent));
                let name: String = peer.name.chars().filter(|c| !c.is_control()).take(80).collect();
                ui.add(egui::Label::new(RichText::new(name).size(22.).strong().color(tokens.text_primary)).truncate());
                ui.label(RichText::new(&peer.base_url).monospace().color(tokens.text_secondary));
                ui.label(format!("{} shared · {} password protected",peer.open_count,peer.protected_count));
                ui.label("Connect and save this server? Only connect to a device you recognize.");
                ui.horizontal_wrapped(|ui|{
                    connect = ui.add(Button::new(RichText::new("Connect").strong().color(
                        valor_ui::ui_kit::contrast_on_accent(tokens.accent))).fill(tokens.accent)
                        .corner_radius(9).min_size(vec2(112.,36.))).clicked();
                    dismiss = ui.add(Button::new("Not now").corner_radius(9).min_size(vec2(100.,36.))).clicked();
                });
            });
        if connect {
            state.selected_nav=NavItem::Servers;
            state.selected_folder=None;
            state.selected_series=None;
            state.network_active_section=0;
            state.network_browsing_server_id=None;
            ctx.data_mut(|d| d.insert_temp(Id::unique("valor_this_pc_main_view"),false));
            state.server_edit_id = None;
            state.server_form_kind="valor".into();
            state.server_form_name=peer.name.clone();
            state.server_form_url=peer.base_url.clone();
            state.server_form_user.clear();
            state.server_form_pass.clear();
            state.server_form_token.clear();
            state.network_connect_error=None;
            state.network_connecting_server=true;
        }
        if connect || dismiss || modal.should_close() {self.pending.pop_front();ctx.request_repaint();}
        connect
    }
}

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
    auth_blocked: bool,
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
    pub automatic_scan: bool,
    pub prompts: PeerPrompts,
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
                    if let Err(error) = db.set_kv("cached_remote_items", &json) {
                        tracing::warn!(%error, "Could not persist lan data");
                    }
                }
            }
        });
        Self {
            automatic_scan: false,
            prompts: PeerPrompts::default(),
            peers: HashMap::new(),
            running: HashSet::new(),
            manual: HashSet::new(),
            next_poll: now,
            next_scan: now,
            scan_floor: now,
            notices: None,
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
        let snapshot = items.iter().filter(|r|r.server_kind!="network-zip").cloned().collect();
        let previous = self.pending_cache.lock().unwrap().replace(snapshot);
        drop(previous);
        let _ = self.cache_tx.try_send(());
    }

    pub fn invalidate(&mut self, id: &str) {
        self.peers.remove(id);
        self.prompts.auth.retain(|pending|pending!=id);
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
    pub(super) fn scan_lan(&mut self, ctx: &egui::Context, automatic: bool) {
        let now = Instant::now();
        if self.state.network_scanning_lan {
            if !automatic { self.lan.automatic_scan = false; }
            self.lan.next_scan = now + Duration::from_secs(2);
            return;
        }
        self.lan.automatic_scan = automatic;
        self.lan.scan = self.lan.scan.wrapping_add(1);
        let generation = self.lan.scan;
        self.lan.scan_floor = now + Duration::from_secs(10);
        self.lan.next_scan =
            now + Duration::from_secs(if self.state.discovered_valor_peers.is_empty() { 15 } else { 45 });
        self.state.network_scanning_lan = true;
        self.state.network_lan_scan_done = false;
        self.state.network_lan_scan_started_at = Some(now);
        let port = self.state.settings.valor_share.port;
        let id = self.state.settings.valor_share.instance_id.clone();
        let tx = self.lan_scan_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let interfaces = valor_core::net::detect_all_local_lan_interfaces();
            let (peers,error) = crate::valor_share::discover_on_interfaces(
                Duration::from_millis(1200),
                &id,
                port,
                &interfaces,
            );
            let _ = tx.send((generation, peers, interfaces,error));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_lan_servers(&mut self, ctx: &egui::Context) {
        let needed=self.state.selected_nav==NavItem::Servers || self.state.settings.valor_share.enabled
            || !self.state.settings.media_servers.is_empty() || self.state.active_sync_room.is_some();
        if !needed {
            self.lan.notices=None;
            return;
        }
        let now = Instant::now();
        if now < self.lan.next_poll {
            ctx.request_repaint_after(self.lan.next_poll.saturating_duration_since(now));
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
        if self.lan.notices.is_none() && now>=self.lan.next_scan {
            self.lan.notices=crate::valor_share::changes::listener();
        }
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
            self.scan_lan(ctx, true);
            if self.state.settings.discover_cast() && (self.state.cast_modal_open || self.state.cast_snapshot.device.is_some()) {
                self.cast.rescan();
            }
        } else if now >= self.lan.next_scan && !self.state.network_scanning_lan {
            self.scan_lan(ctx, true);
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
        for (id,result) in &mut self.state.sync_batch {
            if result.is_none() && !servers.iter().any(|s| s.id == *id) { *result = Some(false); }
        }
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
            if peer.auth_blocked {
                if forced { self.state.sync_batch.insert(server.id.clone(),Some(false)); }
                continue;
            }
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
        // A queued manual refresh can follow a poll that was already running.
        if !self.lan.manual.contains(&id) {
            if let Some(slot @ None) = self.state.sync_batch.get_mut(&id) {
                let current = self.state.settings.media_servers.iter().any(|s|s.id==id && s.base_url==base);
                *slot = Some(current && self.lan.peers.contains_key(&id) && result.is_ok());
            }
        }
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
            if server.kind == "valor" && matches!(err.as_str(), super::PEER_PASSWORD_REQUIRED | super::PEER_PASSWORD_INVALID) {
                peer.auth_blocked = true;
                peer.session = None;
                server.token.clear();
                server.password.clear();
                if !self.lan.prompts.auth.contains(&id) {self.lan.prompts.auth.push_back(id.clone());}
                self.state.all_remote_items.retain(|item|item.server_id!=id);
                self.lan.cache(&self.state.all_remote_items);
                if self.state.active_server_id.as_ref()==Some(&id) {
                    self.state.server_items.clear();
                    self.state.server_libraries.clear();
                    self.state.active_server_lib_id=None;
                }
                self.state.server_status = Some(format!("{}: {err}",server.name));
                self.state.set_server_connected(&id, false);
                self.state.bump_data_revision();
                self.state.persist_settings();
                return None;
            }
            if server.kind == "valor" && peer.failures == 1 {
                self.lan.next_scan = self.lan.scan_floor.max(now);
            }
            self.state.server_status = Some(format!("{}: {err}", server.name));
            self.state.set_server_connected(&id, false);
            tracing::debug!(
                failures = peer.failures,
                "Server poll failed, retry scheduled"
            );
            return None;
        }
        server.last_seen_at = chrono::Utc::now().timestamp();
        if self.lan.last_persist.elapsed() >= Duration::from_secs(300) {
            self.lan.last_persist = now;
            self.state.persist_settings();
        }
        if !self.state.network_syncing_all && self.lan.peers.values().all(|p| p.failures == 0) {
            self.state.server_status = Some("Connected!".into());
        }
        result.ok().map(|msg| *msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_connect_requires_a_click_and_clears_previous_credentials() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.media_servers.clear();
        state.server_form_pass = "old".into();
        state.server_form_token = "old".into();
        let mut prompts = PeerPrompts::default();
        let peer = DiscoveredValorPeer {device_id:"mac".into(),name:"Mac".into(),
            base_url:"http://192.168.1.38:9472".into(),open_count:0,protected_count:0};
        prompts.update(&[peer], &[], true);
        let mut pos = egui::Pos2::ZERO;
        for frame in 0..6 {
            let mut input = egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(960.,600.))),
                time:Some(frame as f64*0.3), ..Default::default()
            };
            if frame>=3 {
                input.events.push(egui::Event::PointerMoved(pos));
                if frame>=4 {
                    input.events.push(egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,
                        pressed:frame==4, modifiers:Default::default()});
                }
            }
            let mut connect=false;
            let mut out=ctx.run_ui(input,|ui|{
                connect |= prompts.show(ui.ctx(),&mut state,&Default::default());
            });
            out.textures_delta.clear();
            for shape in out.shapes {
                if let egui::Shape::Text(t)=shape.shape {
                    if t.galley.text()=="Connect" {pos=t.pos+t.galley.size()*0.5;}
                }
            }
            assert_eq!(connect,frame==5);
        }
        assert_eq!(state.server_form_url,"http://192.168.1.38:9472");
        assert!(state.server_form_pass.is_empty() && state.server_form_token.is_empty());
        assert!(prompts.pending.is_empty());
    }

    #[test]
    fn peer_prompts_track_identity_and_skip_saved_or_manual_results() {
        let mut prompts = PeerPrompts::default();
        let mut peer = DiscoveredValorPeer {device_id:"mac".into(),name:"Mac".into(),
            base_url:"http://192.168.1.38:9472".into(),open_count:0,protected_count:0};
        prompts.update(&[peer.clone()], &[], true);
        peer.base_url = "http://192.168.1.39:9472".into();
        prompts.update(&[peer.clone()], &[], true);
        assert_eq!(prompts.pending.len(),1);
        assert_eq!(prompts.pending.pop_front(),Some(peer.clone()));
        prompts.update(&[], &[],true);
        prompts.update(&[peer.clone()], &[],true);
        assert!(prompts.pending.is_empty());
        peer.device_id="manual".into();
        prompts.update(&[peer.clone()], &[],false);
        prompts.update(&[peer.clone()], &[],true);
        assert!(prompts.pending.is_empty());
        peer.device_id="saved".into();
        let saved=MediaServerConfig {kind:"valor".into(),device_id:"saved".into(),..Default::default()};
        prompts.update(&[peer], &[saved],true);
        assert!(prompts.pending.is_empty());
    }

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
    fn peer_catalog_preserves_host_categories_and_tmdb_changes() {
        use super::super::{library_match, poll_valor_peer};
        use crate::valor_share::{tests::{mk_item, test_settings}, ValorShareManager};
        use valor_core::models::{MediaCategory, MediaTelemetry, MetadataOverride};
        use valor_ui::shell_state::ShellState;

        let settings = test_settings();
        let mut share = ValorShareManager::new();
        let mut host = ShellState::new();
        let mut clip = mk_item("clip", "VID_1234.mp4");
        clip.duration = 5400.;
        clip.title = "Holiday footage".into();
        let movie = mk_item("film", "VID_2345.mp4");
        let episode = mk_item("ep", "VID_3456.mp4");
        let music = mk_item("audio", "Track.flac");
        let unscanned = mk_item("legacy", "Other.Show.S03E09.mkv");
        let items = [clip, movie, episode, music, unscanned];
        for (fp, title, tv, id) in [("film", "Short film", false, 123), ("ep", "Series A", true, 456)] {
            host.tmdb_overrides.insert(fp.into(), MetadataOverride {
                fingerprint: fp.into(), title: Some(title.into()), year: Some(2024),
                series_title: tv.then(|| title.into()), season_number: tv.then_some(2),
                episode_number: tv.then_some(3), updated_at: chrono::Utc::now(),
            });
            host.media_telemetry.insert(fp.into(), MediaTelemetry {
                fingerprint: fp.into(), tmdb_id: Some(id), ..Default::default()
            });
        }
        let sync = |share: &mut ValorShareManager, host: &ShellState| {
            let matches = items.iter().filter_map(|it| library_match(it, host)
                .map(|m| (it.fingerprint.clone(), m))).collect();
            share.update_catalog(&settings, &items, &HashMap::new(), &host.media_telemetry, matches);
        };
        sync(&mut share, &host);
        let mut config = MediaServerConfig {
            id: "test".into(), kind: "valor".into(),
            base_url: format!("http://127.0.0.1:{}", settings.port), ..Default::default()
        };
        let mut session = None;
        let mut client = ShellState::new();
        let ServerWorkerMsg::Connected { items, .. } = poll_valor_peer(&mut config, "", &mut session).unwrap()
            else { panic!("missing full catalog") };
        let mut old = items.iter().find(|it| it.fingerprint == "legacy").unwrap().clone();
        assert_eq!((old.season_number, old.episode_number), (Some(3),Some(9)));
        assert_eq!(old.media_kind.as_deref(),Some("Series"));
        old.kind = "Movie".into();
        old.media_kind = None;
        old.season_number = None;
        old.episode_number = None;
        old.series_name = None;
        old.file_name = Some("Other.Show.S03E09.mkv".into());
        super::super::normalize_peer_kind(&mut old);
        assert_eq!(old.kind,"Episode");
        super::super::apply_detail_to_remote_item(&mut old,&serde_json::json!({"media_kind":"series"}));
        assert_eq!((old.season_number,old.episode_number),(Some(3),Some(9)));
        assert!(items.iter().any(|it| it.fingerprint=="audio" && it.kind=="music"));
        client.all_remote_items = items;
        client.ensure_library_models(&[], &HashMap::new());
        assert!(client.library_cache.active_items.is_empty());
        client.set_server_connected(&config.id, true);
        client.ensure_library_models(&[], &HashMap::new());
        assert!(!client.library_cache.active_items.is_empty());
        client.set_server_connected(&config.id, false);
        client.set_server_connected("unrelated", true);
        client.ensure_library_models(&[], &HashMap::new());
        assert!(client.library_cache.active_items.is_empty());
        client.set_server_connected(&config.id, true);
        client.ensure_library_models(&[], &HashMap::new());
        let cache = &client.library_cache;
        assert_eq!((cache.movies.len(), cache.series.len(), cache.other_videos.len()), (1, 2, 1));
        let movie = cache.active_items.iter().find(|it| it.fingerprint == "film").unwrap();
        let meta = movie.peer_metadata.unwrap();
        assert_eq!((meta.category, meta.tmdb_id, meta.year), (MediaCategory::Movie, Some(123), Some(2024)));
        let ep = cache.active_items.iter().find(|it| it.fingerprint == "ep").unwrap();
        assert_eq!(ep.peer_metadata.unwrap().tmdb_id, Some(456));
        assert_eq!((ep.season_number, ep.episode_number), (Some(2), Some(3)));
        host.tmdb_overrides.get_mut("film").unwrap().year = Some(2025);
        sync(&mut share, &host);
        let ServerWorkerMsg::Delta { items, .. } = poll_valor_peer(&mut config, "", &mut session).unwrap()
            else { panic!("missing metadata delta") };
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].year, items[0].tmdb_id), (Some(2025), Some(123)));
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
    fn open_session_can_reauthenticate_after_policy_change() {
        use super::super::{poll_valor_peer, PEER_PASSWORD_REQUIRED, PEER_PASSWORD_INVALID};
        use crate::valor_share::{tests::{mk_item,test_settings},ValorShareManager};
        let mut settings = test_settings();
        let mut manager = ValorShareManager::new();
        let items = [mk_item("film", "film.mp4")];
        manager.update_data(&settings,&items,&HashMap::new());
        let mut server = MediaServerConfig {
            id:"same".into(),kind:"valor".into(),base_url:format!("http://127.0.0.1:{}",settings.port),
            ..Default::default()
        };
        let mut session = None;
        assert!(poll_valor_peer(&mut server,"",&mut session).is_ok());
        settings.rules[0].access_mode="password".into();
        settings.rules[0].password=valor_core::settings::ValorShareRule::hash_password("test-pass");
        manager.update_data(&settings,&items,&HashMap::new());
        assert_eq!(poll_valor_peer(&mut server,"",&mut session).err().as_deref(),Some(PEER_PASSWORD_REQUIRED));
        assert_eq!(poll_valor_peer(&mut server,"incorrect",&mut session).err().as_deref(),Some(PEER_PASSWORD_INVALID));
        assert!(matches!(poll_valor_peer(&mut server,"test-pass",&mut session),
            Ok(ServerWorkerMsg::Connected {items,..}) if items.len()==1));
        manager.stop();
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

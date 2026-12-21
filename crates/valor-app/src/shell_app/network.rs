use super::*;
use valor_player::remote_zip::{self, Source, Stream};
type Outcome = Result<Source, &'static str>;
const LINK_STATS_KV: &str = "link_stats_v1";

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct SavedLinkStat {
    pub(super) url: String,
    pub(super) canonical_key: String,
    pub(super) fingerprint: String,
    pub(super) display_title: String,
    pub(super) quality: String,
    pub(super) height: u32,
    pub(super) size_bytes: u64,
    pub(super) is_hdr: bool,
    pub(super) codec: Option<String>,
    pub(super) speed_kbps: u32,
    pub(super) latency_ms: u32,
    pub(super) last_ok: bool,
    pub(super) last_played_unix: i64,
}

struct SourcePicker {
    canonical_key: String,
    title: String,
    resume_secs: f64,
    audio_only: bool,
    options: Vec<valor_ui::media_stats::MediaSourceOption>,
    probe_rx: Option<mpsc::Receiver<(usize, Result<(u32, u32), &'static str>)>>,
}

#[derive(Default)]
pub(super) struct Network {
    pending: Option<mpsc::Receiver<Outcome>>,
    result: Option<Outcome>,
    pub(super) stream: Option<Stream>,
    pub(super) stream_idle_since: Option<std::time::Instant>,
    input: String,
    remember: bool,
    entries: Vec<remote_zip::Entry>,
    pub(super) saved: HashMap<String, Arc<String>>,
    remembered: std::collections::HashSet<String>,
    opening: bool,
    resume: Option<(String, f64)>,
    bg_check: Option<(String, mpsc::Receiver<Outcome>)>,
    source_picker: Option<SourcePicker>,
    pub(super) link_stats: HashMap<String, SavedLinkStat>,
    last_stat_saved_at: Option<std::time::Instant>,
}
impl Network {
    fn run(&mut self, f: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.result = None;
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
    }
    pub(super) fn open(&mut self, input: String) {
        self.resume = None;
        self.submit(input);
    }
    pub(super) fn submit(&mut self, input: String) {
        // Persist ZIP links across restarts by default so Resume works immediately
        // after closing Valor; users can still explicitly uncheck the box.
        self.remember = true;
        self.input = input.clone();
        self.entries.clear();
        self.opening = false;
        self.run(move || remote_zip::detect(input))
    }
    pub(super) fn cancel_resume(&mut self) {
        self.resume = None;
    }
    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.result.is_some() || self.source_picker.is_some()
    }
}

fn proxy_name(name: &str) -> String {
    name.rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}
type Item = valor_ui::shell_state::ServerMediaItem;
const CATALOG: &str = "zip_library_v1";
fn identify(name: &str) -> valor_library::parser::ParsedFilename {
    valor_library::parser::parse_media_filename(name.rsplit(['/', '\\']).next().unwrap_or(name))
}
fn item(name: &str, size: u64, url: String) -> Item {
    let parsed = identify(name);
    let mut r = Item::default();
    let series = parsed.episode.is_some();
    r.title = parsed.title.trim_matches(['.', ' ', '·']).to_owned();
    r.series_name = series.then(|| r.title.clone());
    r.season_number = parsed.season;
    r.episode_number = parsed.episode;
    r.year = parsed.year;
    r.kind = if series { "episode" } else { "movie" }.into();
    r.server_kind = "network-zip".into();
    r.server_name = "Network streams".into();
    let hash = |value: &str| {
        hex::encode(ring::digest::digest(
            &ring::digest::SHA256,
            value.as_bytes(),
        ))
    };
    r.server_id = format!("zip-{}", hash(&r.title.to_lowercase()));
    r.fingerprint = format!("zip-{}", hash(&format!("{}|{}", name, size)));
    r.id = r.fingerprint.clone();
    r.file_name = Some(name.rsplit(['/', '\\']).next().unwrap_or(name).to_owned());
    r.stream_url = url;
    r.size_bytes = size;
    r
}
impl ValorShellApp {
    pub(super) fn restore_archives(&mut self) {
        let Ok(Some(json)) = self.db.get_kv(CATALOG) else {
            return;
        };
        let Ok((rows, links)) = serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&json)
        else {
            return;
        };
        self.network.remembered = links.values().cloned().collect();
        self.network.saved = links.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
        self.state
            .all_remote_items
            .retain(|r| r.server_kind != "network-zip");
        for mut r in rows {
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            self.state.set_server_connected(&r.server_id, true);
            self.state.all_remote_items.push(r);
        }
        self.state.bump_data_revision();
    }
    fn register_archives(&mut self) {
        let net = &mut self.network;
        let Some(stream) = net.stream.as_ref() else {
            return;
        };
        let input = Arc::new(net.input.clone());
        let mut persistent = vec![];
        for (e, url) in net.entries.iter().filter(|e| e.supported).zip(&stream.urls) {
            let mut r = item(&e.name, e.size, url.clone());
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            self.state.set_server_connected(&r.server_id, true);
            self.state
                .all_remote_items
                .retain(|old| old.fingerprint != r.fingerprint);
            net.saved.insert(r.fingerprint.clone(), input.clone());
            persistent.push(r.fingerprint.clone());
            self.state.all_remote_items.push(r);
        }
        let rows: Vec<_> = self
            .state
            .all_remote_items
            .iter()
            .filter(|r| r.server_kind == "network-zip")
            .cloned()
            .map(|mut r| {
                r.stream_url = format!("http://127.0.0.1:0/valor-zip/{}", r.id);
                r
            })
            .collect();
        let mut remembered = self
            .db
            .get_kv(CATALOG)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&s).ok())
            .map(|x| x.1)
            .unwrap_or_default();
        for id in persistent {
            if net.remember {
                remembered.insert(id, net.input.clone());
            } else {
                remembered.remove(&id);
            }
        }
        net.remembered = remembered.values().cloned().collect();
        if let Ok(json) = serde_json::to_string(&(rows, remembered)) {
            let _ = self.db.set_kv(CATALOG, &json);
        }
        self.state.bump_data_revision();
    }
    pub(super) fn resume_archive(&mut self, path: &std::path::Path, secs: f64) -> bool {
        let Some(url) = path
            .to_str()
            .filter(|s| s.starts_with("http://127.0.0.1:") && s.contains("/valor-zip/"))
        else {
            return false;
        };
        let basename = url.rsplit('/').next().unwrap_or_default();
        let mut candidates = self.state.all_remote_items.iter().filter(|r| {
            r.server_kind == "network-zip"
                && (r.matches_stream(url)
                    || r.file_name
                        .as_deref()
                        .is_some_and(|name| proxy_name(name) == basename))
        });
        let first = candidates.next();
        let matched = self
            .state
            .all_remote_items
            .iter()
            .find(|r| r.server_kind == "network-zip" && r.matches_stream(url))
            .or_else(|| first.filter(|_| candidates.next().is_none()));
        let target = matched
            .map_or(basename, |r| r.fingerprint.as_str())
            .to_owned();
        let display_title = matched
            .map(|r| r.playback_title())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                valor_player::clean_remote_media_title(&valor_player::display_name_from_url(url))
            });
        let seconds = if secs > 0. {
            secs
        } else {
            self.positions
                .get(&target)
                .filter(|p| !p.completed)
                .map_or(0., |p| p.position_secs)
        };
        // Fast path: if the local ZIP proxy is already alive for this episode,
        // start playback immediately and verify the saved link in the background.
        if let Some(stream) = self.network.stream.as_ref() {
            if let Some(start_index) = stream.urls.iter().position(|u| u == url) {
                self.network.stream_idle_since = None;
                let paths: Vec<PathBuf> = stream.urls.iter().map(PathBuf::from).collect();
                self.player_error = None;
                self.playback_started_at = chrono::Utc::now();
                self.begin_opening(display_title);
                let _ = self.player.send(PlayerCommand::Open {
                    paths,
                    start_index,
                    start_position_secs: seconds,
                    origin: valor_player::OpenOrigin::default(),
                    server_started: false,
                });
                if let Some(input) = self.network.saved.get(&target).cloned() {
                    let (tx, rx) = mpsc::channel();
                    let link = input.as_ref().clone();
                    self.network.bg_check = Some((target, rx));
                    std::thread::spawn(move || {
                        let _ = tx.send(remote_zip::detect(link));
                    });
                }
                return true;
            }
        }
        if let Some(input) = self.network.saved.get(&target).cloned() {
            // Reopen the saved link in the background while showing the normal
            // playback opening state — only show a dialog if validation fails.
            self.network.resume = Some((target, seconds));
            self.begin_opening(display_title);
            self.network.submit(input.as_ref().clone());
        } else {
            self.opening_media = None;
            self.network.resume = Some((target, seconds));
            self.stream_bar = Some(clipboard::StreamBar::for_resume());
        }
        true
    }

}
impl ValorShellApp {
    pub(super) fn restore_link_stats(&mut self) {
        let Ok(Some(json)) = self.db.get_kv(LINK_STATS_KV) else {
            return;
        };
        if let Ok(stats) = serde_json::from_str::<HashMap<String, SavedLinkStat>>(&json) {
            self.network.link_stats = stats;
        }
    }

    fn persist_link_stats(&self) {
        if let Ok(json) = serde_json::to_string(&self.network.link_stats) {
            let _ = self.db.set_kv(LINK_STATS_KV, &json);
        }
    }

    /// Maps each played URL onto its canonical media key without removing earlier
    /// URLs so users can compare saved speed & quality across all links played.
    pub(super) fn record_link_stat(
        &mut self,
        url: &str,
        peer_index: Option<usize>,
        snapshot: &valor_player::PlayerSnapshot,
        last_ok: bool,
        force: bool,
    ) {
        if url.is_empty() || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return;
        }
        if !force
            && self
                .network
                .last_stat_saved_at
                .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(15))
        {
            return;
        }
        let resolved = peer_index.and_then(|i| self.state.all_remote_items.get(i))
            .map(|peer| peer.fingerprint.clone())
            .or_else(|| self.fingerprint_for_path(std::path::Path::new(url)))
            .unwrap_or_default();
        let fingerprint = resolved.as_str();
        // For ephemeral local ZIP/torrent proxy routes, key by the saved source URL if available.
        let stable_url = if url.contains("/valor-zip/") {
            self.network
                .saved
                .get(fingerprint)
                .map(|s| s.as_ref().split_whitespace().next().unwrap_or(url).to_owned())
                .unwrap_or_else(|| url.to_owned())
        } else if url.contains("/valor-torrent/") {
            self.torrent_ui
                .saved_sources
                .get(fingerprint)
                .cloned()
                .unwrap_or_else(|| url.to_owned())
        } else {
            url.to_owned()
        };
        let canonical_key = self
            .state
            .library_cache
            .source_key_by_path
            .get(url)
            .or_else(|| self.state.library_cache.source_key_by_fp.get(fingerprint))
            .cloned()
            .unwrap_or_else(|| {
                if let Some(m) = self
                    .state
                    .library_cache
                    .active_items
                    .iter()
                    .find(|i| i.fingerprint == fingerprint || i.file_path == url)
                {
                    let tmdb_id = m
                        .peer_metadata
                        .and_then(|p| p.tmdb_id)
                        .or_else(|| self.state.tmdb_library_details.get(&m.fingerprint).map(|d| d.tmdb_id));
                    valor_ui::media_stats::canonical_media_key(m, tmdb_id)
                } else {
                    fingerprint.to_owned()
                }
            });
        let display_title = snapshot
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| valor_player::display_name_from_url(&stable_url));
        let entry = self
            .network
            .link_stats
            .entry(stable_url.clone())
            .or_insert_with(|| SavedLinkStat {
                url: stable_url.clone(),
                canonical_key: canonical_key.clone(),
                fingerprint: fingerprint.to_owned(),
                display_title: display_title.clone(),
                ..Default::default()
            });
        entry.canonical_key = canonical_key;
        entry.fingerprint = fingerprint.to_owned();
        if !display_title.trim().is_empty() {
            entry.display_title = display_title;
        }
        if snapshot.video_height > 0 {
            entry.height = snapshot.video_height as u32;
            entry.quality = format!("{}p", snapshot.video_height);
        } else if entry.quality.is_empty() {
            entry.quality = if !snapshot.active_quality.is_empty() {
                snapshot.active_quality.clone()
            } else {
                "Auto".into()
            };
        }
        if snapshot.file_size_bytes > 0 {
            entry.size_bytes = snapshot.file_size_bytes;
        }
        entry.is_hdr |= snapshot.is_hdr;
        if let Some(c) = snapshot.video_codec.as_deref().filter(|s| !s.is_empty()) {
            entry.codec = Some(c.to_owned());
        }
        if snapshot.measured_bw_kbps > 0 {
            entry.speed_kbps = snapshot.measured_bw_kbps;
        }
        entry.last_ok = last_ok;
        entry.last_played_unix = chrono::Utc::now().timestamp();
        self.network.last_stat_saved_at = Some(std::time::Instant::now());
        self.persist_link_stats();
    }

    pub(super) fn archive_part_label(&self, url: &str) -> Option<String> {
        let stream = self.network.stream.as_ref()?;
        let idx = stream.urls.iter().position(|u| u == url)?;
        let total = stream.urls.len();
        Some(format!("Item {} of {} in active ZIP stream", idx + 1, total))
    }

    /// Probes remote source options in the background (TTFB latency + throughput)
    /// and opens a clean Source Picker modal when 2+ links exist for the same media
    /// (combining live library sources with all previously played saved link stats).
    pub(super) fn maybe_open_source_picker(
        &mut self,
        path: &std::path::Path,
        start_secs: f64,
        audio_only: bool,
    ) -> bool {
        let path_str = path.to_string_lossy();
        let canonical_key = self
            .state
            .library_cache
            .source_key_by_path
            .get(path_str.as_ref())
            .or_else(|| self.state.library_cache.source_key_by_fp.get(path_str.as_ref()))
            .cloned()
            .unwrap_or_default();
        let mut options = self.state.sources_for_path(&path_str);
        // Merge in any previously played alternate URLs mapped to the same canonical media key.
        let mut seen_urls: std::collections::HashSet<String> = options
            .iter()
            .map(|o| o.url_or_path.clone())
            .collect();
        for stat in self.network.link_stats.values() {
            if !canonical_key.is_empty() && stat.canonical_key == canonical_key {
                // Hydrate live options with previously observed speed/latency stats.
                if let Some(existing) = options.iter_mut().find(|o| o.url_or_path == stat.url || o.fingerprint == stat.fingerprint) {
                    if existing.speed_kbps.is_none() && stat.speed_kbps > 0 {
                        existing.speed_kbps = Some(stat.speed_kbps);
                        existing.latency_ms = (stat.latency_ms > 0).then_some(stat.latency_ms);
                        existing.probe_state = if stat.last_ok {
                            valor_ui::media_stats::SourceProbeState::Ready
                        } else {
                            valor_ui::media_stats::SourceProbeState::Failed("Last failed".into())
                        };
                    }
                    if existing.height == 0 && stat.height > 0 {
                        existing.height = stat.height;
                        existing.quality = stat.quality.clone();
                    }
                    if existing.size_bytes == 0 && stat.size_bytes > 0 {
                        existing.size_bytes = stat.size_bytes;
                    }
                    continue;
                }
                if seen_urls.insert(stat.url.clone()) {
                    let meta = valor_ui::media_stats::inspect_url(&stat.url);
                    let mut parts = vec![if stat.quality.is_empty() { "Auto".into() } else { stat.quality.clone() }];
                    if stat.is_hdr {
                        parts.push("HDR".into());
                    }
                    if let Some(c) = stat.codec.as_deref().filter(|s| !s.is_empty()) {
                        parts.push(c.to_ascii_uppercase());
                    }
                    if stat.size_bytes > 0 {
                        parts.push(valor_ui::media_stats::fmt_bytes(stat.size_bytes));
                    }
                    options.push(valor_ui::media_stats::MediaSourceOption {
                        url_or_path: stat.url.clone(),
                        fingerprint: stat.fingerprint.clone(),
                        label: parts.join(" · "),
                        host: meta.host,
                        quality: stat.quality.clone(),
                        height: stat.height,
                        size_bytes: stat.size_bytes,
                        is_local: false,
                        is_hdr: stat.is_hdr,
                        is_tokenized: meta.is_tokenized,
                        expires_at_unix: meta.expires_at_unix,
                        codec: stat.codec.clone(),
                        speed_kbps: (stat.speed_kbps > 0).then_some(stat.speed_kbps),
                        latency_ms: (stat.latency_ms > 0).then_some(stat.latency_ms),
                        probe_state: if stat.last_ok {
                            valor_ui::media_stats::SourceProbeState::Ready
                        } else {
                            valor_ui::media_stats::SourceProbeState::Failed("Last failed".into())
                        },
                    });
                }
            }
        }
        if options.len() < 2 {
            return false;
        }
        let title = self
            .state
            .library_cache
            .path_index
            .get(path_str.as_ref())
            .and_then(|&i| self.state.library_cache.active_items.get(i))
            .map(|m| match (m.season_number, m.episode_number) {
                (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", m.title),
                _ => m.title.clone(),
            })
            .unwrap_or_else(|| {
                valor_player::clean_remote_media_title(&valor_player::display_name_from_url(
                    &path_str,
                ))
            });
        let resume_secs = if start_secs > 0.0 {
            start_secs
        } else {
            self.resume_secs_for(path)
        };
        let (tx, rx) = mpsc::channel();
        for (idx, opt) in options.iter_mut().enumerate() {
            if opt.is_local {
                continue;
            }
            let probe_url = if opt.url_or_path.contains("/valor-zip/") {
                self.network
                    .saved
                    .get(&opt.fingerprint)
                    .map(|s| s.as_ref().split_whitespace().next().unwrap_or_default().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| opt.url_or_path.clone())
            } else {
                opt.url_or_path.clone()
            };
            if !probe_url.starts_with("http://") && !probe_url.starts_with("https://") {
                continue;
            }
            opt.probe_state = valor_ui::media_stats::SourceProbeState::Checking;
            let tx = tx.clone();
            std::thread::spawn(move || {
                let res = probe_source_speed(&probe_url);
                let _ = tx.send((idx, res));
            });
        }
        drop(tx);
        self.network.source_picker = Some(SourcePicker {
            canonical_key,
            title,
            resume_secs,
            audio_only,
            options,
            probe_rx: Some(rx),
        });
        true
    }

    pub(super) fn poll_source_picker(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.network.source_picker.take() else {
            return;
        };
        if let Some(rx) = picker.probe_rx.take() {
            let mut open = true;
            loop {
                match rx.try_recv() {
                    Ok((idx, Ok((kbps, latency_ms)))) => {
                        if let Some(opt) = picker.options.get_mut(idx) {
                            opt.speed_kbps = Some(kbps);
                            opt.latency_ms = Some(latency_ms);
                            opt.probe_state = valor_ui::media_stats::SourceProbeState::Ready;
                            let entry = self
                                .network
                                .link_stats
                                .entry(opt.url_or_path.clone())
                                .or_insert_with(|| SavedLinkStat {
                                    url: opt.url_or_path.clone(),
                                    canonical_key: picker.canonical_key.clone(),
                                    fingerprint: opt.fingerprint.clone(),
                                    display_title: picker.title.clone(),
                                    quality: opt.quality.clone(),
                                    height: opt.height,
                                    size_bytes: opt.size_bytes,
                                    is_hdr: opt.is_hdr,
                                    codec: opt.codec.clone(),
                                    ..Default::default()
                                });
                            entry.speed_kbps = kbps;
                            entry.latency_ms = latency_ms;
                            entry.last_ok = true;
                            self.persist_link_stats();
                        }
                    }
                    Ok((idx, Err(err))) => {
                        if let Some(opt) = picker.options.get_mut(idx) {
                            opt.probe_state =
                                valor_ui::media_stats::SourceProbeState::Failed(err.into());
                            if let Some(entry) = self.network.link_stats.get_mut(&opt.url_or_path) {
                                entry.last_ok = false;
                                self.persist_link_stats();
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(80));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        open = false;
                        break;
                    }
                }
            }
            if open {
                picker.probe_rx = Some(rx);
            }
        }

        let mut chosen: Option<valor_ui::media_stats::MediaSourceOption> = None;
        let mut cancel = false;
        let accent = egui::Color32::from_rgb(229, 9, 20);
        let best_speed_idx = picker
            .options
            .iter()
            .enumerate()
            .filter_map(|(i, o)| o.speed_kbps.map(|s| (i, s)))
            .max_by_key(|&(_, s)| s)
            .map(|(i, _)| i);
        let modal = egui::Modal::new(egui::Id::unique("source_picker_modal"))
            .backdrop_color(egui::Color32::from_black_alpha(170))
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(20, 20, 20))
                    .stroke(egui::Stroke::new(1., egui::Color32::from_rgb(48, 48, 48)))
                    .inner_margin(egui::Margin::same(24))
                    .corner_radius(egui::CornerRadius::same(4)),
            )
            .show(ctx, |ui| {
                let w = (ctx.content_rect().width() - 72.).clamp(300., 580.);
                ui.set_width(w);
                ui.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.label(
                            egui::RichText::new("CHOOSE SOURCE")
                                .size(10.5)
                                .strong()
                                .color(accent),
                        );
                        ui.label(egui::RichText::new(&picker.title).size(19.).strong());
                        let sub = if picker.resume_secs > 0. {
                            format!(
                                "{} sources · Resume at {}:{:02}",
                                picker.options.len(),
                                picker.resume_secs as u64 / 60,
                                picker.resume_secs as u64 % 60
                            )
                        } else {
                            format!("{} sources available", picker.options.len())
                        };
                        ui.label(
                            egui::RichText::new(sub)
                                .size(12.5)
                                .color(egui::Color32::from_gray(168)),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        if ui
                            .add(egui::Button::new("Close").corner_radius(12))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
                ui.add_space(12.);
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() * 0.55).max(200.))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        let now = chrono::Utc::now().timestamp();
                        for (i, opt) in picker.options.iter().enumerate() {
                            let is_best = best_speed_idx == Some(i) && !opt.is_local;
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 64.),
                                egui::Sense::click(),
                            );
                            let p = ui.painter_at(rect);
                            let fill = if resp.hovered() {
                                egui::Color32::from_rgb(42, 42, 42)
                            } else if is_best {
                                egui::Color32::from_rgb(24, 34, 28)
                            } else {
                                egui::Color32::from_rgb(28, 28, 28)
                            };
                            let stroke = if is_best {
                                egui::Stroke::new(1., egui::Color32::from_rgb(98, 200, 134))
                            } else {
                                egui::Stroke::new(1., egui::Color32::from_rgb(44, 44, 44))
                            };
                            p.rect_filled(rect, 4, fill);
                            p.rect_stroke(rect, 4, stroke, egui::StrokeKind::Inside);

                            let left_x = rect.left() + 14.;
                            // Top line: Quality + HDR + codec + size
                            p.text(
                                egui::pos2(left_x, rect.center().y - 10.),
                                egui::Align2::LEFT_CENTER,
                                &opt.label,
                                egui::FontId::proportional(14.5),
                                egui::Color32::WHITE,
                            );
                            // Bottom line: host + auth/expiry
                            let mut sub_parts = vec![opt.host.clone()];
                            if opt.is_tokenized {
                                sub_parts.push("Tokenized".into());
                            }
                            if let Some(exp) = opt.expires_at_unix {
                                let delta = exp - now;
                                if delta <= 0 {
                                    sub_parts.push("Expired".into());
                                } else if delta < 3600 {
                                    sub_parts.push(format!("{}m left", delta / 60));
                                } else {
                                    sub_parts.push(format!("{}h left", delta / 3600));
                                }
                            }
                            p.text(
                                egui::pos2(left_x, rect.center().y + 11.),
                                egui::Align2::LEFT_CENTER,
                                sub_parts.join(" · "),
                                egui::FontId::proportional(11.5),
                                egui::Color32::from_gray(168),
                            );

                            // Right side: live speed / latency probe result
                            let right_x = rect.right() - 14.;
                            match &opt.probe_state {
                                valor_ui::media_stats::SourceProbeState::Checking => {
                                    let sr = egui::Rect::from_center_size(
                                        egui::pos2(right_x - 80., rect.center().y),
                                        egui::Vec2::splat(14.),
                                    );
                                    egui::Spinner::new().color(accent).paint_at(ui, sr);
                                    p.text(
                                        egui::pos2(right_x, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        "Testing…",
                                        egui::FontId::proportional(11.5),
                                        egui::Color32::from_gray(180),
                                    );
                                }
                                valor_ui::media_stats::SourceProbeState::Ready => {
                                    if opt.is_local {
                                        p.text(
                                            egui::pos2(right_x, rect.center().y),
                                            egui::Align2::RIGHT_CENTER,
                                            "Instant · Local",
                                            egui::FontId::proportional(12.5),
                                            egui::Color32::from_rgb(138, 224, 162),
                                        );
                                    } else {
                                        let spd = opt
                                            .speed_kbps
                                            .map(valor_ui::media_stats::fmt_speed_kbps)
                                            .unwrap_or_else(|| "Ready".into());
                                        let lat = opt
                                            .latency_ms
                                            .map(|ms| format!("{ms} ms"))
                                            .unwrap_or_default();
                                        p.text(
                                            egui::pos2(right_x, rect.center().y - 9.),
                                            egui::Align2::RIGHT_CENTER,
                                            if is_best { format!("Fastest · {spd}") } else { spd },
                                            egui::FontId::proportional(12.5),
                                            if is_best {
                                                egui::Color32::from_rgb(138, 224, 162)
                                            } else {
                                                egui::Color32::WHITE
                                            },
                                        );
                                        if !lat.is_empty() {
                                            p.text(
                                                egui::pos2(right_x, rect.center().y + 10.),
                                                egui::Align2::RIGHT_CENTER,
                                                lat,
                                                egui::FontId::proportional(11.),
                                                egui::Color32::from_gray(165),
                                            );
                                        }
                                    }
                                }
                                valor_ui::media_stats::SourceProbeState::Failed(msg) => {
                                    p.text(
                                        egui::pos2(right_x, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        msg,
                                        egui::FontId::proportional(11.5),
                                        egui::Color32::from_rgb(255, 130, 120),
                                    );
                                }
                                valor_ui::media_stats::SourceProbeState::Idle => {}
                            }

                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                chosen = Some(opt.clone());
                            }
                        }
                    });
            });
        if let Some(opt) = chosen {
            let url = opt.url_or_path;
            let secs = picker.resume_secs;
            let audio_only = picker.audio_only;
            if url.starts_with("http://") || url.starts_with("https://") {
                let matched = self
                    .state
                    .all_remote_items
                    .iter()
                    .find(|r| r.matches_stream(&url))
                    .cloned();
                let title = matched.as_ref().map(|r| r.playback_title()).unwrap_or_default();
                self.begin_opening(if title.is_empty() {
                    "Connecting to server…".into()
                } else {
                    title
                });
                self.open_remote_media(url, secs, matched);
            } else {
                self.player_ui.audio_only = audio_only;
                self.start_playback(PathBuf::from(url));
            }
        } else if !cancel && !modal.should_close() {
            self.network.source_picker = Some(picker);
        }
    }

    pub(super) fn poll_network(&mut self, ctx: &egui::Context) {
        if let Some(since) = self.network.stream_idle_since {
            let mins = self.state.settings.network_cache.retention_minutes;
            if should_expire_zip_stream(mins, since.elapsed()) {
                if let Some(stream) = self.network.stream.take() {
                    stream.discard_disk_cache();
                }
                self.network.stream_idle_since = None;
            }
        }
        self.poll_source_picker(ctx);
        if let Some((target, rx)) = self.network.bg_check.take() {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    self.network.bg_check = Some((target, rx));
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                }
                Ok(Ok(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                    // Saved link is still valid (or worker ended); keep playing uninterrupted.
                }
                Ok(Err(err)) => {
                    let snap = self.player.snapshot().read().clone();
                    let playing = matches!(
                        snap.state,
                        PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Buffering
                    );
                    if !playing && self.network.pending.is_none() && self.network.result.is_none() {
                        tracing::warn!("Background link validation failed for {target}: {err}");
                        self.opening_media = None;
                        self.network.result = Some(Err(err));
                    } else {
                        tracing::warn!("Background link validation failed while playing {target}: {err}");
                    }
                }
            }
        }
        let net = &mut self.network;
        if let Some(rx) = &net.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(60))
                }
                r => {
                    net.pending = None;
                    net.result = Some(r.unwrap_or(Err("Unable to inspect this stream.")));
                }
            }
        }
        if net.resume.is_some()
            && matches!(net.result, Some(Ok(Source::List(_) | Source::Direct(_))))
        {
            let target = &net.resume.as_ref().unwrap().0;
            if let Some(Ok(Source::List(a))) = net.result.take() {
                let mut matches = a.entries.iter().enumerate().filter(|(_, e)| {
                    e.supported
                        && (item(&e.name, e.size, String::new()).fingerprint == *target
                            || proxy_name(&e.name) == *target)
                });
                if let Some((i, _)) = matches.next().filter(|_| matches.next().is_none()) {
                    net.entries = a.entries.clone();
                    net.opening = true;
                    let cache = self.state.settings.network_cache;
                    net.run(move || a.select_with_cache(i, cache));
                    ctx.request_repaint();
                } else {
                    net.resume = None;
                    net.result = Some(Ok(Source::List(a)));
                    self.opening_media = None;
                }
            } else {
                net.result = Some(Err("Paste the original ZIP links to resume this episode."));
                self.opening_media = None;
            }
        }
        if net.pending.is_none() && net.result.is_none() {
            return;
        }
        if matches!(net.result, Some(Ok(Source::Direct(_) | Source::Play(_)))) {
            let url = match net.result.take().unwrap().unwrap() {
                Source::Direct(url) => {
                    net.stream = None;
                    net.stream_idle_since = None;
                    url
                }
                Source::Play(stream) => {
                    let url = stream.url.clone();
                    net.stream = Some(stream);
                    net.stream_idle_since = None;
                    url
                }
                _ => unreachable!(),
            };
            self.register_archives();
            self.player_error = None;
            self.playback_started_at = chrono::Utc::now();
            self.begin_opening(valor_player::clean_remote_media_title(
                &valor_player::display_name_from_url(&url),
            ));
            if self.network.stream.is_none() {
                self.maybe_resolve_remote_name(&url);
            }
            let _ = self.player.send(PlayerCommand::Open {
                start_position_secs: self
                    .network
                    .resume
                    .take()
                    .map(|(_, secs)| secs)
                    .unwrap_or_else(|| self.resume_secs_for(std::path::Path::new(&url))),
                paths: self.network.stream.as_ref().map_or_else(
                    || vec![PathBuf::from(url)],
                    |s| s.urls.iter().map(PathBuf::from).collect(),
                ),
                start_index: self.network.stream.as_ref().map_or(0, |s| s.index),
                origin: valor_player::OpenOrigin::default(),
                server_started: false,
            });
            return;
        }
        // Keep background resume checks off the modal — the opening overlay is already active.
        if net.resume.is_some() && net.result.is_none() {
            return;
        }
        if matches!(net.result, Some(Err(_))) {
            self.opening_media = None;
        }
        let mut cancel = false;
        let mut pick = None;
        let mut edit = false;
        let accent = egui::Color32::from_rgb(244, 48, 64);
        let modal = egui::Modal::new(egui::Id::unique("network_contents"))
            .frame(
                egui::Frame::new()
                    .fill(self.tokens.chrome_bg)
                    .stroke(egui::Stroke::new(1., self.tokens.divider))
                    .inner_margin(20)
                    .corner_radius(14),
            )
            .show(ctx, |ui| {
                let listing = matches!(net.result, Some(Ok(Source::List(_))));
                ui.set_width(if listing { 550. } else { 360. });
                let text = egui::RichText::new;
                ui.horizontal(|ui| {
                    ui.label(text("NETWORK STREAM").size(11.).strong().color(accent));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui
                            .add(
                                egui::Button::new("Close")
                                    .corner_radius(14)
                                    .min_size(egui::vec2(64., 28.)),
                            )
                            .clicked();
                    });
                });
                ui.add_space(12.);
                match &net.result {
                    None => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(29.).color(accent));
                            ui.add_space(8.);
                            ui.vertical(|ui| {
                                ui.label(
                                    text(if net.opening {
                                        "Preparing playback"
                                    } else {
                                        "Checking links"
                                    })
                                    .size(19.)
                                    .strong(),
                                );
                                ui.weak(if net.opening {
                                    "Reading the selected video…"
                                } else {
                                    "Looking for playable videos…"
                                });
                            });
                        });
                        ui.add_space(14.);
                    }
                    Some(Err(e)) => {
                        ui.heading("Stream unavailable");
                        ui.label(*e);
                        ui.add_space(12.);
                        edit = ui.button("Edit links").clicked();
                    }
                    Some(Ok(Source::List(a))) => {
                        let parts = a.entries.iter().map(|e| e.part).max().unwrap_or(0) + 1;
                        let first = identify(&a.entries[0].name);
                        ui.label(text(&first.title).strong().size(24.));
                        ui.horizontal(|ui| {
                            ui.weak(format!(
                                "{} videos   ·   {} ZIP {} ",
                                a.entries.len(),
                                parts,
                                if parts == 1 { "part" } else { "parts" }
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    edit = ui
                                        .add(
                                            egui::Button::new("+ Add part")
                                                .corner_radius(15)
                                                .min_size(egui::vec2(108., 32.)),
                                        )
                                        .clicked();
                                },
                            );
                        });
                        ui.add_space(10.);
                        egui::ScrollArea::vertical()
                            .max_height(ctx.viewport_rect().height() * 0.52)
                            .show_rows(ui, 56., a.entries.len(), |ui, range| {
                                for i in range {
                                    let e = &a.entries[i];
                                    let info = identify(&e.name);
                                    let mut label = if let Some(n) = info.episode {
                                        format!(
                                            "Season {}    ·    Episode {n:02}",
                                            info.season.unwrap_or(1)
                                        )
                                    } else {
                                        info.title
                                    };
                                    if let Some(progress) = self
                                        .positions
                                        .get(&item(&e.name, e.size, String::new()).fingerprint)
                                    {
                                        if progress.completed {
                                            label.push_str("     •     Watched")
                                        } else if progress.position_secs > 0. {
                                            label.push_str(&format!(
                                                "     •     Resume at {}:{:02}",
                                                progress.position_secs as u64 / 60,
                                                progress.position_secs as u64 % 60
                                            ));
                                        }
                                    }
                                    let (rect, response) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 54.),
                                        if e.supported {
                                            egui::Sense::click()
                                        } else {
                                            egui::Sense::hover()
                                        },
                                    );
                                    let paint = ui.painter_at(rect);
                                    paint.rect_filled(
                                        rect,
                                        9,
                                        egui::Color32::from_gray(if response.hovered() {
                                            48
                                        } else {
                                            30
                                        }),
                                    );
                                    let center = rect.left_center() + egui::vec2(26., 0.);
                                    paint.circle_filled(
                                        center,
                                        15.,
                                        if e.supported {
                                            accent
                                        } else {
                                            egui::Color32::GRAY
                                        },
                                    );
                                    paint.add(egui::Shape::convex_polygon(
                                        vec![
                                            center + egui::vec2(-3., -6.),
                                            center + egui::vec2(-3., 6.),
                                            center + egui::vec2(6., 0.),
                                        ],
                                        egui::Color32::WHITE,
                                        egui::Stroke::NONE,
                                    ));
                                    let line = |y, txt: String, font, color| {
                                        paint.text(
                                            rect.left_center() + egui::vec2(54., y),
                                            egui::Align2::LEFT_CENTER,
                                            txt,
                                            egui::FontId::proportional(font),
                                            color,
                                        )
                                    };
                                    line(-9., label, 16., egui::Color32::WHITE);
                                    line(
                                        10.,
                                        if e.supported {
                                            format!(
                                                "Part {}    ·    {:.2} GB    ·    {}",
                                                e.part + 1,
                                                e.size as f64 / 1e9,
                                                info.resolution.unwrap_or_default()
                                            )
                                        } else {
                                            "Unsupported compression or encryption".into()
                                        },
                                        12.,
                                        egui::Color32::from_gray(177),
                                    );
                                    if response.on_hover_text(&e.name).clicked() {
                                        pick = Some(i)
                                    }
                                }
                            });
                        ui.add_space(12.);
                        ui.checkbox(&mut net.remember, "Remember links on this device");
                        if net.remember {
                            ui.weak("Links and access tokens are saved in the local database.");
                        }
                    }
                    _ => {}
                }
            });
        if edit {
            self.stream_bar = Some(clipboard::StreamBar::with_parts(&net.input));
            cancel = true;
        }
        if cancel || modal.should_close() {
            if !edit {
                net.resume = None;
            }
            net.pending = None;
            net.result = None;
        } else if let Some(i) = pick {
            if let Some(Ok(Source::List(a))) = net.result.take() {
                net.entries = a.entries.clone();
                net.opening = true;
                let cache = self.state.settings.network_cache;
                net.run(move || a.select_with_cache(i, cache));
            }
        }
    }
}

fn probe_source_speed(url: &str) -> Result<(u32, u32), &'static str> {
    remote_zip::probe_speed(url)
}

fn should_expire_zip_stream(retention_minutes: i32, elapsed: std::time::Duration) -> bool {
    retention_minutes <= 0
        || elapsed >= std::time::Duration::from_secs(retention_minutes as u64 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zip_stream_retention_respects_configured_minutes() {
        assert!(should_expire_zip_stream(0, std::time::Duration::from_secs(0)));
        assert!(!should_expire_zip_stream(10, std::time::Duration::from_secs(599)));
        assert!(should_expire_zip_stream(10, std::time::Duration::from_secs(600)));
    }
    #[test]
    fn zip_catalog_drives_library_and_player() {
        let mut state = valor_ui::shell_state::ShellState::default();
        for n in 1..=12 {
            let name=format!("Our.Sticky.Love.S01E{n:02}.Episode.{n}.2160p.NF.WEB-DL.MULTi.DDP5.1.Atmos.DV.HDR.H.265-4kHdHub.Com.mkv");
            let r = item(
                &name,
                123,
                format!("http://127.0.0.1:1234/valor-zip/secret/{n}/{name}"),
            );
            assert_eq!(r.title, "Our Sticky Love");
            assert_eq!(r.episode_number, Some(n));
            assert_eq!(
                r.fingerprint,
                item(&name, 123, "http://another".into()).fingerprint
            );
            state.set_server_connected(&r.server_id, true);
            state.all_remote_items.push(r);
        }
        state.ensure_library_models(&[], &Default::default());
        assert_eq!(state.library_cache.series.len(), 1);
        assert_eq!(state.library_cache.series[0].episodes.len(), 12);
        let path = std::path::Path::new(&state.all_remote_items[4].stream_url);
        let data = valor_ui::series_provider::build_series_data(
            Some(path),
            &[],
            &state.all_remote_items,
            &Default::default(),
            &[],
            &Default::default(),
        )
        .unwrap();
        assert!(data.has_episodes());
        assert_eq!(data.seasons[0].episodes.len(), 12);
    }
}

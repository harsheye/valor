//! Multi-file torrent & magnet-ZIP collection picker, persistence, sidecar
//! subtitle auto-attachment, and queue integration for `ValorShellApp`.

use super::*;
use valor_cast::{TorrentCollection, TorrentEntry, TorrentEntryKind, TorrentProgress};

const TORRENT_CATALOG_KV: &str = "torrent_library_v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PickerView {
    #[default]
    Episodes,
    Folders,
}

#[derive(Default)]
pub(super) struct TorrentUi {
    pub(super) pending: Option<mpsc::Receiver<Result<TorrentCollection, String>>>,
    pub(super) collection: Option<TorrentCollection>,
    pub(super) picker_open: bool,
    view: PickerView,
    search: String,
    pub(super) remember: bool,
    pub(super) saved_sources: HashMap<String, String>,
    live_progress: Option<(TorrentProgress, Vec<u64>)>,
    last_stats_poll: Option<std::time::Instant>,
    stats_rx: Option<mpsc::Receiver<Option<TorrentStats>>>,
    /// Pending resume `(fingerprint, position_secs)` when reopening a saved torrent item.
    pub(super) pending_resume: Option<(String, f64)>,
    /// Sidecar subtitle URLs queued to attach via `sub-add` once `active_media_url` starts playing.
    pending_subs: Option<(String, Vec<String>)>,
    notice: Option<(String, std::time::Instant)>,
}

type TorrentStats = (TorrentProgress, Vec<u64>);
type Item = valor_ui::shell_state::ServerMediaItem;

fn torrent_item(col: &TorrentCollection, e: &TorrentEntry, url: String) -> Item {
    let parsed = valor_library::parser::parse_media_filename(&e.file_name);
    let mut r = Item::default();
    let is_series = e.kind == TorrentEntryKind::Video && parsed.episode.is_some();
    let base_title = parsed.title.trim_matches(['.', ' ', '·']).to_owned();
    r.title = if base_title.is_empty() {
        e.file_name.clone()
    } else {
        base_title
    };
    r.series_name = is_series.then(|| r.title.clone());
    r.season_number = parsed.season;
    r.episode_number = parsed.episode;
    r.year = parsed.year;
    r.tmdb_id = parsed.tmdb_id.map(u64::from);
    r.kind = if e.kind == TorrentEntryKind::Audio {
        "music"
    } else if is_series {
        "episode"
    } else {
        "movie"
    }
    .into();
    r.server_kind = "network-torrent".into();
    r.server_name = "Torrent streams".into();
    r.server_id = format!("torrent-{}", col.info_hash);
    r.fingerprint = format!("torrent-{}-{}", col.info_hash, e.file_id);
    r.id = r.fingerprint.clone();
    r.file_name = Some(e.file_name.clone());
    r.stream_url = url;
    r.size_bytes = e.length;
    r
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.0} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}

impl ValorShellApp {
    pub(super) fn restore_torrents(&mut self) {
        let Ok(Some(json)) = self.db.get_kv(TORRENT_CATALOG_KV) else {
            return;
        };
        let Ok((rows, sources)) =
            serde_json::from_str::<(Vec<Item>, HashMap<String, String>)>(&json)
        else {
            return;
        };
        self.torrent_ui.saved_sources = sources.clone();
        self.state.saved_torrent_links = sources;
        self.state
            .all_remote_items
            .retain(|r| r.server_kind != "network-torrent");
        for mut r in rows {
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            self.state.set_server_connected(&r.server_id, true);
            self.state.all_remote_items.push(r);
        }
        self.state.bump_data_revision();
    }

    fn persist_torrent_catalog(&mut self, col: &TorrentCollection) {
        let playable = col.playable_entries();
        if playable.is_empty() {
            return;
        }
        for e in &playable {
            let mut r = torrent_item(col, e, e.stream_url.clone());
            if let Some(pos) = self.positions.get(&r.fingerprint) {
                r.duration_secs = pos.duration_secs;
            }
            self.state.set_server_connected(&r.server_id, true);
            self.state
                .all_remote_items
                .retain(|old| old.fingerprint != r.fingerprint);
            self.torrent_ui
                .saved_sources
                .insert(r.fingerprint.clone(), col.source.clone());
            if self.torrent_ui.remember {
                self.state.saved_torrent_links.insert(r.fingerprint.clone(), col.source.clone());
            } else {
                self.state.saved_torrent_links.remove(&r.fingerprint);
            }
            self.state.all_remote_items.push(r);
        }
        let rows: Vec<Item> = self
            .state
            .all_remote_items
            .iter()
            .filter(|r| r.server_kind == "network-torrent")
            .cloned()
            .map(|mut r| {
                // Keep a stable placeholder route on disk (ephemeral loopback port changes on restart).
                let file_id = r
                    .fingerprint
                    .rsplit('-')
                    .next()
                    .unwrap_or("0");
                let hash = r
                    .server_id
                    .strip_prefix("torrent-")
                    .unwrap_or("unknown");
                r.stream_url = format!("http://127.0.0.1:0/valor-torrent/{hash}/{file_id}/{}", r.file_name.as_deref().unwrap_or("stream"));
                r
            })
            .collect();
        if let Ok(json) = serde_json::to_string(&(rows, &self.state.saved_torrent_links)) {
            if let Err(error) = self.db.set_kv(TORRENT_CATALOG_KV, &json) {
                self.persistence_error("Could not save torrent links", error);
            }
        }
        self.state.bump_data_revision();
    }

    pub(super) fn open_torrent_source(&mut self, source: &str) {
        let trimmed = source.trim().trim_matches('"').trim();
        let title = valor_cast::extract_magnet_display_name(trimmed)
            .or_else(|| {
                std::path::Path::new(trimmed)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(String::from)
            })
            .unwrap_or_else(|| "Torrent stream".to_string());
        self.player_error = None;
        self.resolving_magnet = Some(title.clone());
        self.torrent_ui.pending_resume = None;
        self.torrent_ui.remember = true;
        self.torrent_ui.picker_open = false;
        self.torrent_ui.search.clear();
        self.begin_opening(title);

        let streamer = Arc::clone(&self.torrent);
        let owned = trimmed.to_owned();
        let (tx, rx) = mpsc::channel();
        self.torrent_ui.pending = Some(rx);
        std::thread::Builder::new()
            .name("valor-torrent-resolve".into())
            .spawn(move || {
                let _ = tx.send(streamer.resolve_torrent(&owned));
            })
            .ok();
    }

    pub(super) fn torrent_part_label(&self, url: &str) -> Option<String> {
        let (hash, file_id, _) = valor_cast::torrent::parse_stream_url(url)?;
        let col = self.torrent_ui.collection.as_ref()?;
        if col.info_hash != hash {
            return None;
        }
        let playable = col.playable_entries();
        let idx = playable.iter().position(|e| e.file_id == file_id)?;
        let mut label = format!("Item {} of {} in torrent", idx + 1, playable.len());
        if let Some((p, _)) = &self.torrent_ui.live_progress {
            if !p.status_text.is_empty() {
                label.push_str(&format!(" · {}", p.status_text));
            }
        }
        Some(label)
    }

    pub(super) fn resume_torrent(&mut self, path: &std::path::Path, secs: f64) -> bool {
        let Some(url) = path
            .to_str()
            .filter(|s| s.starts_with("http://127.0.0.1:") && s.contains("/valor-torrent/"))
        else {
            return false;
        };
        let Some((hash, file_id, _)) = valor_cast::torrent::parse_stream_url(url) else {
            return false;
        };
        let fp = format!("torrent-{hash}-{file_id}");
        let seconds = if secs > 0. {
            secs
        } else {
            self.positions
                .get(&fp)
                .filter(|p| !p.completed)
                .map_or(0., |p| p.position_secs)
        };
        // Fast path: torrent is already loaded in the live engine.
        if let Some(col) = self
            .torrent_ui
            .collection
            .clone()
            .filter(|c| c.info_hash == hash)
        {
            self.torrent_ui.remember = self.state.saved_torrent_links.contains_key(&fp);
            self.start_torrent_entry(&col, file_id, seconds);
            return true;
        }
        // Slow path: re-resolve saved magnet/.torrent source in the background and auto-resume.
        if let Some(saved_src) = self.torrent_ui.saved_sources.get(&fp).cloned() {
            self.open_torrent_source(&saved_src);
            self.torrent_ui.remember = self.state.saved_torrent_links.contains_key(&fp);
            self.torrent_ui.pending_resume = Some((fp, seconds));
            return true;
        }
        self.opening_media = None;
        self.stream_bar = Some(clipboard::StreamBar::for_resume());
        true
    }

    // ItemChanged also fires for queue advances and retries that bypass the picker.
    pub(super) fn focus_torrent_item(&mut self, path: &std::path::Path) {
        self.torrent_ui.pending_subs = None;
        let Some(url) = path.to_str() else { return };
        let Some(col) = self.torrent_ui.collection.as_ref() else { return };
        let Some(selected) = col.entries.iter().find(|e| e.stream_url == url && e.kind.is_playable())
            else { return };
        let focus_ids = col.focus_ids_for(selected.file_id);
        let streamer = Arc::clone(&self.torrent);
        let hash = col.info_hash.clone();
        std::thread::spawn(move || {
            let _ = streamer.focus_files(&hash, &focus_ids);
        });

        let sub_urls: Vec<String> = col
            .matching_subtitles(selected)
            .into_iter()
            .map(|s| s.stream_url.clone())
            .collect();
        self.torrent_ui.pending_subs = if sub_urls.is_empty() {
            None
        } else {
            Some((selected.stream_url.clone(), sub_urls))
        };

    }

    fn start_torrent_entry(&mut self, col: &TorrentCollection, file_id: usize, start_secs: f64) {
        let playable: Vec<&TorrentEntry> = col.playable_entries();
        let Some(start_index) = playable.iter().position(|e| e.file_id == file_id) else {
            return;
        };
        let selected = playable[start_index];
        let paths: Vec<PathBuf> = playable.iter().map(|e| PathBuf::from(&e.stream_url)).collect();
        let title = valor_player::clean_remote_media_title(&selected.file_name);
        let fp = format!("torrent-{}-{}", col.info_hash, selected.file_id);
        let resume = if start_secs > 0. {
            start_secs
        } else {
            self.positions
                .get(&fp)
                .filter(|p| !p.completed)
                .map_or(0., |p| p.position_secs)
        };

        self.persist_torrent_catalog(col);
        if selected.kind == TorrentEntryKind::Video && !self.tmdb_token.trim().is_empty() {
            self.refresh_matches(vec![torrent_item(col, selected, selected.stream_url.clone()).media_item()]);
        }
        self.torrent_ui.picker_open = false;
        self.resolving_magnet = None;
        self.player_error = None;
        self.playback_started_at = chrono::Utc::now();
        self.begin_opening(title);
        let _ = self.player.send(PlayerCommand::Open {
            paths,
            start_index,
            start_position_secs: resume,
            origin: valor_player::OpenOrigin::default(),
            server_started: false,
        });
    }

    pub(super) fn poll_torrent_ui(&mut self, ctx: &egui::Context) {
        // 1) Drain torrent resolve completion.
        if let Some(rx) = self.torrent_ui.pending.take() {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    self.torrent_ui.pending = Some(rx);
                }
                Ok(Ok(col)) => {
                    self.resolving_magnet = None;
                    let resume = self.torrent_ui.pending_resume.take();
                    self.torrent_ui.collection = Some(col.clone());
                    let quota_gb = self.state.settings.network_cache.torrent_cache_gb;
                    if quota_gb > 0 {
                        let streamer = Arc::clone(&self.torrent);
                        std::thread::spawn(move || {
                            streamer.enforce_cache_limit(quota_gb as u64 * 1_000_000_000);
                        });
                    }
                    self.state.torrent_cache_bytes = self.torrent.cache_size_bytes();

                    if let Some((fp, secs)) = resume {
                        if let Some(entry) = col.playable_entries().into_iter()
                            .find(|e| format!("torrent-{}-{}", col.info_hash, e.file_id) == fp)
                        {
                            self.start_torrent_entry(&col, entry.file_id, secs);
                            return;
                        }
                        self.opening_media = None;
                        self.player_error = Some("The saved file was not found in this torrent.".into());
                        return;
                    }

                    let playable = col.playable_entries();
                    if playable.len() == 1 && col.archives.is_empty() {
                        let only_id = playable[0].file_id;
                        self.start_torrent_entry(&col, only_id, 0.0);
                    } else if playable.is_empty() && col.archives.len() == 1
                        && col.archives[0].kind == TorrentEntryKind::ZipArchive {
                        // Single nested ZIP inside torrent: open straight through remote_zip!
                        let zip_url = col.archives[0].stream_url.clone();
                        let fid = col.archives[0].file_id;
                        let hash = col.info_hash.clone();
                        let streamer = Arc::clone(&self.torrent);
                        std::thread::spawn(move || {
                            let _ = streamer.focus_files(&hash, &[fid]);
                        });
                        self.opening_media = None;
                        self.network.open(zip_url);
                    } else if playable.is_empty() && col.archives.is_empty() {
                        self.opening_media = None;
                        self.player_error = Some(
                            "No playable videos, audio tracks, or ZIP archives were found in this torrent."
                                .to_string(),
                        );
                    } else {
                        self.opening_media = None;
                        self.torrent_ui.picker_open = true;
                    }
                    ctx.request_repaint();
                }
                Ok(Err(reason)) => {
                    self.resolving_magnet = None;
                    self.opening_media = None;
                    self.torrent_ui.pending_resume = None;
                    self.player_error = Some(reason);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.resolving_magnet = None;
                    self.opening_media = None;
                    self.torrent_ui.pending_resume = None;
                    self.player_error = Some("Torrent resolver stopped unexpectedly.".to_string());
                }
            }
        }

        // 2) Auto-attach matched sidecar subtitles once mpv begins playing the torrent file.
        if let Some((expected_url, subs)) = self.torrent_ui.pending_subs.clone() {
            let snap = self.player.snapshot().read().clone();
            let matches_active = snap
                .path
                .as_deref()
                .and_then(|p| p.to_str())
                .is_some_and(|p| p == expected_url);
            if matches_active && matches!(snap.state, PlaybackState::Playing | PlaybackState::Paused)
            {
                for sub_url in subs {
                    let _ = self.player.send(PlayerCommand::LoadSubtitle {
                        token: snap.token,
                        path: PathBuf::from(sub_url),
                    });
                }
                self.torrent_ui.pending_subs = None;
            }
        }

        // 3) Poll live per-file progress while picker modal is open.
        if let Some(rx) = self.torrent_ui.stats_rx.take() {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => self.torrent_ui.stats_rx = Some(rx),
                Ok(stats) => self.torrent_ui.live_progress = stats,
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if self.torrent_ui.picker_open {
            let poll_due = self
                .torrent_ui
                .last_stats_poll
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(600));
            if poll_due && self.torrent_ui.stats_rx.is_none() {
                if let Some(hash) = self
                    .torrent_ui
                    .collection
                    .as_ref()
                    .map(|c| c.info_hash.clone())
                {
                    let streamer = Arc::clone(&self.torrent);
                    let (tx, rx) = mpsc::channel();
                    self.torrent_ui.last_stats_poll = Some(std::time::Instant::now());
                    self.torrent_ui.stats_rx = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(streamer.collection_progress(&hash));
                    });
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            self.render_torrent_picker(ctx);
        }
    }

    fn render_torrent_picker(&mut self, ctx: &egui::Context) {
        let Some(col) = self.torrent_ui.collection.clone() else {
            self.torrent_ui.picker_open = false;
            return;
        };

        let mut close = false;
        let mut pick_file: Option<usize> = None;
        let mut open_zip: Option<(usize, String)> = None;
        let mut download_archive: Option<usize> = None;
        let mut copy_tar = false;
        let accent = egui::Color32::from_rgb(244, 48, 64);

        let modal = egui::Modal::new(egui::Id::unique("torrent_contents_picker"))
            .frame(
                egui::Frame::new()
                    .fill(self.tokens.chrome_bg)
                    .stroke(egui::Stroke::new(1., self.tokens.divider))
                    .inner_margin(20)
                    .corner_radius(14),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.viewport_rect().width() - 80.).clamp(420., 680.));
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("TORRENT CONTENTS")
                            .size(11.)
                            .strong()
                            .color(accent),
                    );
                    if let Some((p, _)) = &self.torrent_ui.live_progress {
                        if !p.status_text.is_empty() {
                            ui.weak(format!("  ·  {}", p.status_text));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui
                            .add(
                                egui::Button::new("Close")
                                    .corner_radius(14)
                                    .min_size(egui::vec2(64., 28.)),
                            )
                            .clicked();
                        ui.add_space(6.);
                        copy_tar = ui
                            .add(
                                egui::Button::new("Copy TAR link")
                                    .corner_radius(14)
                                    .min_size(egui::vec2(98., 28.)),
                            )
                            .on_hover_text("Copies a resumable on-the-fly TAR archive URL for all files")
                            .clicked();
                    });
                });

                ui.add_space(6.);
                ui.label(egui::RichText::new(&col.title).strong().size(22.));
                let playable_all = col.playable_entries();
                let mut meta_parts = vec![
                    format!(
                        "{} {}",
                        playable_all.len(),
                        if playable_all.len() == 1 {
                            "media file"
                        } else {
                            "media files"
                        }
                    ),
                    format_bytes(col.total_bytes),
                ];
                if !col.subtitles.is_empty() {
                    meta_parts.push(format!("{} subs", col.subtitles.len()));
                }
                if !col.archives.is_empty() {
                    meta_parts.push(format!("{} ZIP", col.archives.len()));
                }
                ui.weak(meta_parts.join("   ·   "));

                ui.add_space(10.);
                ui.horizontal(|ui| {
                    let ep_btn = ui.selectable_label(
                        self.torrent_ui.view == PickerView::Episodes,
                        "Episodes",
                    );
                    if ep_btn.clicked() {
                        self.torrent_ui.view = PickerView::Episodes;
                    }
                    let fold_btn = ui.selectable_label(
                        self.torrent_ui.view == PickerView::Folders,
                        "Folders",
                    );
                    if fold_btn.clicked() {
                        self.torrent_ui.view = PickerView::Folders;
                    }
                    ui.add_space(10.);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.torrent_ui.search)
                            .hint_text("Filter files…")
                            .desired_width(ui.available_width()),
                    );
                });

                if let Some((msg, at)) = &self.torrent_ui.notice {
                    if at.elapsed() < std::time::Duration::from_secs(4) {
                        ui.label(
                            egui::RichText::new(msg)
                                .size(12.)
                                .color(egui::Color32::from_rgb(52, 211, 153)),
                        );
                    }
                }
                ui.add_space(8.);
                let q = self.torrent_ui.search.trim().to_ascii_lowercase();
                let file_prog = self
                    .torrent_ui
                    .live_progress
                    .as_ref()
                    .map(|(_, fp)| fp.as_slice());

                egui::ScrollArea::vertical()
                    .max_height(ctx.viewport_rect().height() * 0.52)
                    .show(ui, |ui| {
                        // Nested ZIP archives ("Magnet ZIPs") section
                        let matching_zips: Vec<&TorrentEntry> = col
                            .archives
                            .iter()
                            .filter(|z| {
                                q.is_empty() || z.relative_path.to_ascii_lowercase().contains(&q)
                            })
                            .collect();
                        if !matching_zips.is_empty() {
                            ui.label(
                                egui::RichText::new("ARCHIVES INSIDE TORRENT")
                                    .size(10.5)
                                    .strong()
                                    .color(egui::Color32::from_rgb(235, 190, 110)),
                            );
                            ui.add_space(4.);
                            for z in matching_zips {
                                let is_zip = z.kind == TorrentEntryKind::ZipArchive;
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 50.),
                                    egui::Sense::click(),
                                );
                                let p = ui.painter_at(rect);
                                p.rect_filled(
                                    rect,
                                    8,
                                    egui::Color32::from_gray(if resp.hovered() { 48 } else { 32 }),
                                );
                                p.text(
                                    rect.left_center() + egui::vec2(14., -8.),
                                    egui::Align2::LEFT_CENTER,
                                    &z.file_name,
                                    egui::FontId::proportional(14.5),
                                    egui::Color32::WHITE,
                                );
                                p.text(
                                    rect.left_center() + egui::vec2(14., 10.),
                                    egui::Align2::LEFT_CENTER,
                                    format!(
                                        "{}   ·   {}",
                                        format_bytes(z.length),
                                        if is_zip {
                                            "Stream nested ZIP without extracting"
                                        } else {
                                            "Requires extraction · Click to download to cache folder"
                                        }
                                    ),
                                    egui::FontId::proportional(11.5),
                                    if is_zip {
                                        egui::Color32::from_rgb(220, 195, 130)
                                    } else {
                                        egui::Color32::from_gray(180)
                                    },
                                );
                                if resp.on_hover_text(&z.relative_path).clicked() {
                                    if is_zip {
                                        open_zip = Some((z.file_id, z.stream_url.clone()));
                                    } else {
                                        download_archive = Some(z.file_id);
                                    }
                                }
                                ui.add_space(4.);
                            }
                            ui.add_space(8.);
                        }

                        // Playable media items
                        let matching_media: Vec<&TorrentEntry> = playable_all
                            .iter()
                            .copied()
                            .filter(|e| {
                                q.is_empty() || e.relative_path.to_ascii_lowercase().contains(&q)
                            })
                            .collect();
                        for e in matching_media {
                            let info = valor_library::parser::parse_media_filename(&e.file_name);
                            let mut title_line = if self.torrent_ui.view == PickerView::Folders {
                                e.relative_path.clone()
                            } else if let Some(ep) = info.episode {
                                format!("Season {}  ·  Episode {ep:02}", info.season.unwrap_or(1))
                            } else {
                                e.file_name.clone()
                            };
                            let fp = format!("torrent-{}-{}", col.info_hash, e.file_id);
                            if let Some(progress) = self.positions.get(&fp) {
                                if progress.completed {
                                    title_line.push_str("  ·  Watched");
                                } else if progress.position_secs > 0. {
                                    title_line.push_str(&format!(
                                        "  ·  Resume {}:{:02}",
                                        progress.position_secs as u64 / 60,
                                        progress.position_secs as u64 % 60
                                    ));
                                }
                            }
                            let done_bytes = file_prog
                                .and_then(|arr| arr.get(e.file_id).copied())
                                .unwrap_or(e.downloaded_bytes);
                            let pct = if e.length > 0 {
                                (done_bytes as f32 / e.length as f32 * 100.0).min(100.0)
                            } else {
                                0.0
                            };
                            let subs_count = col.matching_subtitles(e).len();
                            let mut sub_line = format_bytes(e.length);
                            if let Some(res) = info.resolution {
                                sub_line.push_str(&format!("  ·  {res}"));
                            }
                            if self.torrent_ui.view == PickerView::Episodes {
                                let folder = e.parent_folder();
                                if !folder.is_empty() {
                                    sub_line.push_str(&format!("  ·  {folder}"));
                                }
                            }
                            if subs_count > 0 {
                                sub_line.push_str(&format!("  ·  {subs_count} CC"));
                            }
                            if pct >= 1.0 {
                                sub_line.push_str(&format!("  ·  {pct:.0}% cached"));
                            }

                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 54.),
                                egui::Sense::click(),
                            );
                            let p = ui.painter_at(rect);
                            p.rect_filled(
                                rect,
                                9,
                                egui::Color32::from_gray(if resp.hovered() { 48 } else { 30 }),
                            );
                            if pct > 0.5 {
                                let bar_w = rect.width() * (pct / 100.0);
                                let bar = egui::Rect::from_min_size(
                                    egui::pos2(rect.left(), rect.bottom() - 3.),
                                    egui::vec2(bar_w, 3.),
                                );
                                p.rect_filled(bar, 2, accent.gamma_multiply(0.75));
                            }
                            let center = rect.left_center() + egui::vec2(26., 0.);
                            p.circle_filled(center, 14., accent);
                            p.add(egui::Shape::convex_polygon(
                                vec![
                                    center + egui::vec2(-3., -5.5),
                                    center + egui::vec2(-3., 5.5),
                                    center + egui::vec2(5.5, 0.),
                                ],
                                egui::Color32::WHITE,
                                egui::Stroke::NONE,
                            ));
                            p.text(
                                rect.left_center() + egui::vec2(52., -9.),
                                egui::Align2::LEFT_CENTER,
                                title_line,
                                egui::FontId::proportional(15.),
                                egui::Color32::WHITE,
                            );
                            p.text(
                                rect.left_center() + egui::vec2(52., 10.),
                                egui::Align2::LEFT_CENTER,
                                sub_line,
                                egui::FontId::proportional(11.5),
                                egui::Color32::from_gray(177),
                            );
                            if resp.on_hover_text(&e.relative_path).clicked() {
                                pick_file = Some(e.file_id);
                            }
                            ui.add_space(3.);
                        }
                    });

                ui.add_space(10.);
                ui.checkbox(
                    &mut self.torrent_ui.remember,
                    "Remember torrent in library for resume",
                );
            });

        if let Some(fid) = pick_file {
            self.start_torrent_entry(&col, fid, 0.0);
        } else if let Some((fid, zip_url)) = open_zip {
            let streamer = Arc::clone(&self.torrent);
            let hash = col.info_hash.clone();
            std::thread::spawn(move || {
                let _ = streamer.focus_files(&hash, &[fid]);
            });
            self.torrent_ui.picker_open = false;
            self.network.open(zip_url);
        } else if let Some(fid) = download_archive {
            let streamer = Arc::clone(&self.torrent);
            let hash = col.info_hash.clone();
            let dir = self.torrent.download_dir().to_path_buf();
            std::thread::spawn(move || {
                let _ = streamer.focus_files(&hash, &[fid]);
                let _ = std::fs::create_dir_all(&dir);
                #[cfg(target_os = "macos")]
                let _ = std::process::Command::new("open").arg(&dir).spawn();
                #[cfg(target_os = "windows")]
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                #[cfg(target_os = "linux")]
                let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
            });
            self.torrent_ui.notice = Some((
                "Downloading archive to torrent cache folder…".into(),
                std::time::Instant::now(),
            ));
        } else if copy_tar {
            if let Some(url) = self.torrent.archive_url_for(&col.info_hash, &col.title, None) {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(url);
                }
                self.torrent_ui.notice = Some((
                    "Resumable TAR archive URL copied to clipboard".into(),
                    std::time::Instant::now(),
                ));
            }
        } else if close || modal.should_close() {
            self.torrent_ui.picker_open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torrent_item_maps_series_movie_and_audio() {
        let col = TorrentCollection {
            info_hash: "deadbeef".into(),
            title: "Show".into(),
            source: "magnet:?xt=urn:btih:deadbeef".into(),
            total_bytes: 1_500_000_000,
            entries: vec![],
            subtitles: vec![],
            archives: vec![],
        };
        let ep = TorrentEntry {
            file_id: 2,
            relative_path: "Season 1/Our.Show.S01E03.1080p.WEB-DL.mkv".into(),
            file_name: "Our.Show.S01E03.1080p.WEB-DL.mkv".into(),
            length: 1_500_000_000,
            kind: TorrentEntryKind::Video,
            stream_url: "http://127.0.0.1:9999/valor-torrent/deadbeef/2/ep.mkv".into(),
            downloaded_bytes: 0,
        };
        let item = torrent_item(&col, &ep, ep.stream_url.clone());
        assert_eq!(item.kind, "episode");
        assert_eq!(item.server_kind, "network-torrent");
        assert_eq!(item.season_number, Some(1));
        assert_eq!(item.episode_number, Some(3));
        assert_eq!(item.fingerprint, "torrent-deadbeef-2");

        let audio = TorrentEntry {
            file_id: 5,
            relative_path: "Album/01 - Intro.flac".into(),
            file_name: "01 - Intro.flac".into(),
            length: 30_000_000,
            kind: TorrentEntryKind::Audio,
            stream_url: "http://127.0.0.1:9999/valor-torrent/deadbeef/5/01.flac".into(),
            downloaded_bytes: 0,
        };
        let aitem = torrent_item(&col, &audio, audio.stream_url.clone());
        assert_eq!(aitem.kind, "music");
        assert_eq!(aitem.fingerprint, "torrent-deadbeef-5");
    }

    #[test]
    fn signed_torrent_url_stays_on_the_torrent_path() {
        let link = clipboard::pasted_link("https://example.org/show.torrent?ticket=abc").unwrap();
        assert_eq!(valor_cast::classify_source(&link), valor_cast::PlaySourceKind::TorrentFile);
    }

    #[test]
    fn formats_sizes_cleanly() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(42_000), "42 KB");
        assert_eq!(format_bytes(12_500_000), "12.5 MB");
        assert_eq!(format_bytes(2_340_000_000), "2.34 GB");
    }
}

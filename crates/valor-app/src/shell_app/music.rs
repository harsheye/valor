use super::{egui, silent_curl, url_encode_query, MediaItem, PathBuf};
use super::{Database, IconRegistry, ShellTokens};
use egui::Color32;
use libmpv2::Mpv;
use std::path::Path;
use valor_core::settings::MusicEq;
const PLAYLISTS: &str = "audio.playlists.v1";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Listening {
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    favourite: bool,
    plays: u64,
    seconds: f64,
}

const AUDIO_STATS: &str = "audio.listening.v1";

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use valor_core::path_utils::audio_mime;
use valor_ui::shell_state::ServerMediaItem;

#[derive(Clone)]
struct Song {
    key: String,
    path: String,
    label: String,
    source: String,
}
impl Song {
    fn local(path: &std::path::Path) -> Self {
        Self {
            key: format!("file:{}", path.to_string_lossy()),
            label: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
            source: "Local".into(),
        }
    }
    fn remote(r: &ServerMediaItem) -> Self {
        Self {
            key: format!("server:{}:{}", r.server_id, r.id),
            path: r.stream_url.clone(),
            label: r.title.clone(),
            source: r.server_name.clone(),
        }
    }
}

#[derive(Default, Clone)]
struct Info {
    artist: String,
    title: String,
    album: String,
    lyrics: String,
    cover: Option<egui::TextureHandle>,
}

#[derive(Default)]
pub(super) struct Music {
    lists: std::collections::BTreeMap<String, Vec<String>>,
    selected: String,
    picker: bool,
    draft: String,
    notice: String,
    toast: Option<(Instant, String)>,
    target: Option<Song>,
    pub(super) eq: MusicEq,
    eq_open: bool,
    show_details: bool,
    repeats_left: u8,
    save_eq: bool,
    mpv: Option<Mpv>,
    queue: Vec<Song>,
    index: usize,
    db: Option<Database>,
    stats: std::collections::HashMap<String, Listening>,
    dirty: bool,
    saved: Option<Instant>,
    counted: bool,
    last_sample: Option<(Instant, f64)>,
    paused: bool,
    interrupted: bool,
    elapsed: f64,
    duration: f64,
    volume: f64,
    poll: Option<Instant>,
    loaded: bool,
    error: String,
    info: Info,
    pending: Option<mpsc::Receiver<Info>>,
    aac: bool,
    cover_rx: Option<mpsc::Receiver<Option<egui::TextureHandle>>>,
}

impl Drop for Music {
    fn drop(&mut self) {
        self.flush()
    }
}
impl Music {
    pub(super) fn new(db: Database) -> Self {
        let mut player = Self::default();
        player.stats = db
            .get_kv(AUDIO_STATS)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        player.lists = db
            .get_kv(PLAYLISTS)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default();
        player.selected = player.lists.keys().next().cloned().unwrap_or_default();
        player.db = Some(db);
        player
    }
    fn apply_eq(&self) {
        let Some(m) = &self.mpv else { return };
        let mut filters =
            valor_player::audio_graph::equalizer_filters(self.eq.bands.map(|v| v as f32));
        if self.eq.boost > 0 {
            filters.push(format!("volume={}dB", self.eq.boost.min(12)));
        }
        let chain = if filters.is_empty() {
            String::new()
        } else {
            filters.push("alimiter=limit=0.98:level=disabled".into());
            format!("lavfi=[{}]", filters.join(","))
        };
        if let Err(err) = m.set_property("af", chain.as_str()) {
            tracing::warn!(%err, "Music equalizer failed");
        }
    }

    fn save_lists(&mut self) {
        if let Some(db) = &self.db {
            if db
                .set_kv(PLAYLISTS, &serde_json::to_string(&self.lists).unwrap())
                .is_err()
            {
                self.notice = "Could not save music playlists".into();
            }
        }
    }

    fn add_to_list(&mut self, name: String) {
        let keys = self.lists.entry(name.clone()).or_default();
        self.notice = if let Some(song) = self.target.take() {
            if keys.contains(&song.key) {
                format!("Already in {name}")
            } else {
                keys.push(song.key);
                format!("Added to {name}")
            }
        } else {
            format!("Created {name}")
        };
        self.selected = name;
        self.save_lists();
        self.picker = false;
        self.draft.clear();
    }

    fn enqueue(&mut self, song: Song) {
        self.queue.push(song);
        if self.queue.len() == 1 {
            self.load(0);
        }
        self.notice = "Added to queue".into();
    }

    pub(super) fn dismiss_dialog(&mut self) -> bool {
        if !self.eq_open && !self.picker {
            return false;
        }
        self.eq_open = false;
        self.picker = false;
        self.target = None;
        self.draft.clear();
        true
    }

    pub(super) fn dialogs(
        &mut self,
        ctx: &egui::Context,
        settings: &mut valor_core::settings::Settings,
        icons: &IconRegistry,
        tokens: &ShellTokens,
    ) {
        use egui::{vec2, Align2, FontId, Rect, Sense, Stroke};
        let before = settings.music_eq;
        if self.eq_open || self.picker {
            let t = valor_ui::music_eq::palette(
                tokens,
                settings.skin_id.eq_ignore_ascii_case("netflix"),
            );
            let equalizer = self.eq_open;
            let adding = self.target.is_some();
            let title = if equalizer {
                "Equalizer"
            } else if adding {
                "Add to playlist"
            } else {
                "New playlist"
            };
            let frame = egui::Frame::new()
                .fill(t.chrome_bg)
                .stroke(Stroke::new(1., t.divider))
                .inner_margin(if equalizer { 18 } else { 22 })
                .corner_radius(20);
            let mut close = false;
            let modal = egui::Modal::new(egui::Id::new(("audio_dialog", equalizer)))
                .frame(frame)
                .backdrop_color(Color32::from_black_alpha(165))
                .show(ctx, |ui| {
                    let width =
                        (ctx.content_rect().width() - 80.).min(if equalizer { 466. } else { 390. });
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 6.;
                    let icon_size = if equalizer { 32. } else { 42. };
                    let (header, _) =
                        ui.allocate_exact_size(vec2(width, icon_size), Sense::hover());
                    let badge = Rect::from_min_size(header.min, vec2(icon_size, icon_size));
                    ui.painter().rect_filled(
                        badge,
                        10,
                        if equalizer { t.soft_accent } else { t.accent },
                    );
                    icons.paint_icon(
                        ui,
                        if equalizer { "sliders" } else { "folder-plus" },
                        badge.shrink(if equalizer { 7. } else { 10. }),
                        if equalizer {
                            t.accent
                        } else {
                            t.text_on_accent
                        },
                    );
                    ui.painter().text(
                        header.left_center() + vec2(icon_size + 11., 0.),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(if equalizer { 18. } else { 21. }),
                        t.text_primary,
                    );
                    close = icon(
                        ui,
                        icons,
                        "action.close",
                        header.right_center() - vec2(15., 0.),
                        t.text_secondary,
                    );
                    ui.add_space(10.);
                    if equalizer {
                        valor_ui::music_eq::controls(ui, &mut settings.music_eq, &t);
                        return;
                    }
                    let mut choice = None;
                    if let Some(song) = &self.target {
                        let title = self
                            .stats
                            .get(&song.key)
                            .map(|s| &s.title)
                            .filter(|title| !title.is_empty())
                            .unwrap_or(&song.label);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title).size(14.).color(t.text_secondary),
                            )
                            .truncate(),
                        );
                        ui.add_space(5.);
                        if !self.lists.is_empty() {
                            egui::ScrollArea::vertical()
                                .max_height((ctx.content_rect().height() - 292.).clamp(60., 315.))
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (name, keys) in &self.lists {
                                        let exists = keys.contains(&song.key);
                                        let (row, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 58.),
                                            if exists {
                                                Sense::hover()
                                            } else {
                                                Sense::click()
                                            },
                                        );
                                        ui.painter().rect_filled(row, 12, t.field_fill);
                                        let badge = Rect::from_center_size(
                                            row.left_center() + vec2(29., 0.),
                                            vec2(38., 38.),
                                        );
                                        ui.painter().rect_filled(badge, 10, t.soft_accent);
                                        icons.paint_icon(
                                            ui,
                                            "transport.playlist",
                                            badge.shrink(9.),
                                            t.accent,
                                        );
                                        let text = row.left_center() + vec2(60., -9.);
                                        let painter = ui.painter().with_clip_rect(
                                            Rect::from_min_max(row.min, row.max - vec2(46., 0.)),
                                        );
                                        painter.text(
                                            text,
                                            Align2::LEFT_CENTER,
                                            name,
                                            FontId::proportional(15.),
                                            t.text_primary,
                                        );
                                        let n = keys.len();
                                        painter.text(
                                            text + vec2(0., 20.),
                                            Align2::LEFT_CENTER,
                                            format!(
                                                "{n} track{}{}",
                                                if n == 1 { "" } else { "s" },
                                                if exists { "   ·   Added" } else { "" }
                                            ),
                                            FontId::proportional(12.),
                                            t.text_secondary,
                                        );
                                        icons.paint_icon(
                                            ui,
                                            if exists {
                                                "action.check"
                                            } else {
                                                "action.plus"
                                            },
                                            Rect::from_center_size(
                                                row.right_center() - vec2(24., 0.),
                                                vec2(19., 19.),
                                            ),
                                            if exists { t.accent } else { t.text_primary },
                                        );
                                        if !exists
                                            && resp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                        {
                                            choice = Some(name.clone());
                                        }
                                    }
                                });
                            ui.add_space(8.);
                        }
                    }
                    let edit = egui::Frame::new()
                        .inner_margin(12)
                        .fill(t.field_fill)
                        .corner_radius(11)
                        .stroke(Stroke::new(1., t.divider))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.draft)
                                    .hint_text("Playlist name")
                                    .char_limit(64)
                                    .desired_width(width - 26.)
                                    .text_color(t.text_primary)
                                    .frame(egui::Frame::NONE),
                            )
                        })
                        .inner;
                    let name = self.draft.trim().to_owned();
                    let exists = self
                        .lists
                        .keys()
                        .any(|n| n.to_lowercase() == name.to_lowercase());
                    if exists {
                        ui.colored_label(t.text_secondary, "That playlist already exists.");
                    }
                    let valid = !name.is_empty() && !exists;
                    ui.add_space(2.);
                    let (button, resp) = ui.allocate_exact_size(
                        vec2(width, 42.),
                        if valid {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    ui.painter().rect_filled(
                        button,
                        11,
                        if valid { t.accent } else { t.soft_accent },
                    );
                    ui.painter().text(
                        button.center(),
                        Align2::CENTER_CENTER,
                        if adding {
                            "Create and add"
                        } else {
                            "Create playlist"
                        },
                        FontId::proportional(15.),
                        if valid {
                            t.text_on_accent
                        } else {
                            t.text_secondary
                        },
                    );
                    if valid
                        && (resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                    {
                        choice = Some(name);
                    }
                    if let Some(name) = choice {
                        self.add_to_list(name);
                    }
                });
            if close || modal.should_close() {
                self.dismiss_dialog();
            }
        }
        if before != settings.music_eq {
            self.save_eq = true;
        }
        if self.save_eq && !ctx.input(|i| i.pointer.any_down()) {
            self.save_eq = false;
            if settings.save().is_err() {
                self.notice = "Could not save equalizer".into();
            }
        }
        if self.eq != settings.music_eq {
            self.eq = settings.music_eq;
            self.apply_eq();
        }
        if !self.notice.is_empty() {
            let message = std::mem::take(&mut self.notice);
            self.toast = Some((Instant::now(), message));
        }
        if let Some((start, msg)) = &self.toast {
            if start.elapsed() < Duration::from_secs(2) {
                egui::Area::new(egui::Id::new("music_notice"))
                    .order(egui::Order::Tooltip)
                    .anchor(egui::Align2::CENTER_BOTTOM, [0., -94.])
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(msg);
                        });
                    });
                ctx.request_repaint_after(
                    Duration::from_secs(2) - start.elapsed().min(Duration::from_secs(2)),
                );
            }
        }
    }
    fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        if let (Some(db), Ok(json)) = (&self.db, serde_json::to_string(&self.stats)) {
            if db.set_kv(AUDIO_STATS, &json).is_ok() {
                self.dirty = false;
                self.saved = Some(Instant::now());
            }
        }
    }
    fn observe(&mut self, now: Instant, pos: f64) {
        let Some((before, old)) = self.last_sample.replace((now, pos)) else {
            return;
        };
        let delta = pos - old;
        let real = now.duration_since(before).as_secs_f64();
        // A jump is a seek, and a stationary timeline is a pause or stall.
        if delta <= 0.0 || delta > real + 0.35 {
            return;
        }
        let stat = self
            .stats
            .entry(self.queue[self.index].key.clone())
            .or_default();
        if !self.counted {
            stat.plays += 1;
            stat.title.clone_from(&self.info.title);
            stat.artist.clone_from(&self.info.artist);
            self.counted = true;
        }
        stat.seconds += delta.min(real + 0.04);
        self.dirty = true;
        if self.saved.is_none_or(|at| at.elapsed().as_secs() >= 5) {
            self.flush();
        }
    }

    // A mixed selection keeps video in the main player and reserves audio for its own queue.
    pub(super) fn separate(&mut self, paths: &mut Vec<PathBuf>, append: bool) {
        let mut songs = Vec::new();
        paths.retain(|p| {
            if audio_mime(p).is_some() {
                songs.push(Song::local(p));
                false
            } else {
                true
            }
        });
        if songs.is_empty() {
            return;
        }
        if append && !self.queue.is_empty() {
            self.queue.extend(songs);
            return;
        }
        if !paths.is_empty() {
            self.interrupted = true;
        }
        self.queue = songs;
        self.load(0);
    }

    pub(super) fn play_search(
        &mut self,
        path: &Path,
        items: &[MediaItem],
        state: &valor_ui::shell_state::ShellState,
    ) -> bool {
        let songs = self.catalog(items, state);
        let Some(index) = songs.iter().position(|song| Path::new(&song.path) == path) else {
            return false;
        };
        self.queue = songs;
        self.load(index);
        true
    }

    pub(super) fn open_files(&mut self, paths: &[PathBuf]) -> bool {
        if paths.is_empty() || !paths.iter().all(|p| audio_mime(p).is_some()) {
            return false;
        }
        self.queue = paths.iter().map(|p| Song::local(p)).collect();
        self.load(0);
        true
    }
    pub(super) fn open_remote(&mut self, r: &ServerMediaItem) {
        self.queue = vec![Song::remote(r)];
        self.load(0)
    }
    fn load(&mut self, i: usize) {
        self.repeats_left = 0;
        self.start_track(i);
    }
    fn start_track(&mut self, i: usize) {
        let Some(song) = self.queue.get(i) else {
            return;
        };
        self.counted = false;
        self.last_sample = None;
        self.index = i;
        self.elapsed = 0.;
        self.duration = 0.;
        self.paused = false;
        self.loaded = false;
        self.poll = Some(Instant::now());
        self.error.clear();
        self.pending = None;
        self.cover_rx = None;
        self.info = Info::default();
        let (artist, title) = song.label.split_once(" - ").unwrap_or(("", &song.label));
        self.info.artist = artist.into();
        self.info.title = title.into();
        if self.mpv.is_none() {
            self.volume = 80.;
            self.mpv = Mpv::with_initializer(|m| {
                #[cfg(test)]
                m.set_option("ao", "null")?;
                m.set_option("vid", "no")?;
                m.set_option("audio-display", "no")?;
                m.set_option("keep-open", "yes")?;
                m.set_option("terminal", false)?;
                m.set_option("volume", 80.0_f64)
            })
            .ok();
        }
        self.apply_eq();
        let mut path = song.path.clone();
        if self.aac && path.contains("/api/valor/stream/") && path.starts_with("http") {
            path.push_str(if path.contains('?') {
                "&quality=aac"
            } else {
                "?quality=aac"
            });
        }
        if let Some(m) = &self.mpv {
            let _ = m.set_property("pause", self.interrupted);
            if m.command("loadfile", &[&path, "replace"]).is_ok() {
                return;
            }
        }
        self.error = "Could not start audio playback".into();
    }
    pub(super) fn playing(&self) -> bool {
        !self.queue.is_empty() && !self.paused && !self.interrupted && self.error.is_empty()
    }
    pub(super) fn stop(&mut self) {
        self.last_sample = None;
        self.flush();
        self.paused = true;
        self.loaded = false;
        self.repeats_left = 0;
        self.error.clear();
        self.pending = None;
        self.cover_rx = None;
        self.queue.clear();
        self.index = 0;
        self.elapsed = 0.;
        self.duration = 0.;
        self.info = Info::default();
        if let Some(m) = self.mpv.take() {
            let _ = m.command("stop", &[]);
        }
    }
    fn sync_pause(&self) {
        if let Some(m) = &self.mpv {
            let _ = m.set_property("pause", self.paused || self.interrupted);
        }
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context, video: bool) {
        if self.interrupted != video {
            self.last_sample = None;
            self.flush();
            self.interrupted = video;
            self.sync_pause();
        }
        let Some(m) = &self.mpv else { return };
        if !self.error.is_empty() {
            return;
        }
        if let Some(rx) = &self.cover_rx {
            if let Ok(cover) = rx.try_recv() {
                if cover.is_some() {
                    self.info.cover = cover
                }
                self.cover_rx = None;
            }
        }
        if self.playing() || !self.loaded {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if self
            .poll
            .is_some_and(|p| p.elapsed() < Duration::from_millis(180))
        {
            return;
        }
        self.poll = Some(Instant::now());
        if m.get_property::<bool>("idle-active").unwrap_or(false) {
            self.error = "Track unavailable. Check the file or server.".into();
            return;
        }
        if let Ok(pos) = m.get_property::<f64>("time-pos") {
            self.elapsed = pos;
            self.duration = m.get_property("duration").unwrap_or_default();
            if !self.loaded {
                self.loaded = true;
                let path = PathBuf::from(&self.queue[self.index].path);
                if path.is_absolute() {
                    let (tx, rx) = mpsc::channel();
                    self.cover_rx = Some(rx);
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(local_cover(path, &ctx));
                        ctx.request_repaint();
                    });
                }
                for (key, field) in [
                    ("artist", &mut self.info.artist),
                    ("title", &mut self.info.title),
                    ("album", &mut self.info.album),
                    ("lyrics", &mut self.info.lyrics),
                ] {
                    if let Ok(v) = m.get_property::<String>(&format!("metadata/by-key/{key}")) {
                        if !v.is_empty() {
                            *field = v
                        }
                    }
                }
            }
        }
        let ended = m.get_property::<bool>("eof-reached").unwrap_or(false);
        if self.playing() && self.loaded {
            self.observe(Instant::now(), self.elapsed);
        } else {
            self.last_sample = None;
            self.flush();
        }
        if self.playing() && self.loaded && ended {
            if self.repeats_left > 0 {
                self.repeats_left -= 1;
                self.start_track(self.index);
            } else if self.index + 1 < self.queue.len() {
                self.load(self.index + 1)
            } else {
                self.paused = true;
                self.sync_pause();
            }
        }
    }
    fn step(&mut self, forward: bool) {
        let n = self.queue.len();
        self.load((self.index + if forward { 1 } else { n - 1 }) % n)
    }
    pub(super) fn transport(
        &mut self,
        ui: &mut egui::Ui,
        icons: &IconRegistry,
        t: &ShellTokens,
        netflix: bool,
    ) -> bool {
        if self.queue.is_empty() {
            return false;
        }
        let mut open = false;
        let accent = if netflix {
            Color32::from_rgb(229, 9, 20)
        } else {
            t.accent
        };
        let bg = if netflix {
            Color32::from_rgb(22, 21, 24)
        } else {
            t.chrome_bg
        };
        egui::Panel::bottom("audio_bar")
            .resizable(false)
            .exact_size(76.)
            .frame(egui::Frame::NONE.fill(bg))
            .show(ui, |ui| {
                let r = ui.max_rect();
                let compact = r.width() < 790.;
                let c = r.center() + egui::vec2(0., 2.);
                let step = if compact { 40. } else { 47. };
                let at = |n: f32| c + egui::vec2(n * step, 0.);
                let song = self.queue[self.index].clone();
                let repeat = at(-4.);
                let hit = egui::Rect::from_center_size(repeat, egui::vec2(36., 36.));
                let response = ui
                    .interact(hit, ui.id().with("music_repeat"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(match self.repeats_left {
                        0 => "Repeat once",
                        1 => "One replay left · Click for three",
                        3 => "Three replays left · Click to cancel",
                        _ => "Two replays left · Click to cancel",
                    });
                if response.clicked() {
                    self.repeats_left = match self.repeats_left {
                        0 => 1,
                        1 => 3,
                        _ => 0,
                    };
                }
                icons.paint_icon(
                    ui,
                    "repeat",
                    hit.shrink(7.),
                    if self.repeats_left > 0 {
                        accent
                    } else {
                        t.text_secondary
                    },
                );
                if self.repeats_left > 0 {
                    let badge = repeat + egui::vec2(9., -9.);
                    ui.painter().circle_filled(badge, 7., accent);
                    ui.painter().text(
                        badge,
                        egui::Align2::CENTER_CENTER,
                        self.repeats_left.to_string(),
                        egui::FontId::proportional(10.),
                        if netflix {
                            Color32::WHITE
                        } else {
                            t.text_on_accent
                        },
                    );
                }
                self.heart(ui, icons, &song.key, at(-3.), t.text_primary);
                if icon(ui, icons, "queue", at(-2.), t.text_primary) {
                    self.enqueue(song.clone());
                }
                if icon(ui, icons, "folder-plus", at(2.), t.text_primary) {
                    self.target = Some(song);
                    self.picker = true;
                }
                if icon(ui, icons, "sliders", at(3.), t.text_primary) {
                    self.eq_open = true;
                }
                let left = r.left() + 16.;
                if !compact {
                    cover(
                        ui,
                        icons,
                        &self.info,
                        egui::Rect::from_min_size(
                            egui::pos2(left, c.y - 28.),
                            egui::vec2(56., 56.),
                        ),
                        accent,
                    );
                }
                let name_x = left + if compact { 0. } else { 68. };
                let title = if self.error.is_empty() {
                    &self.info.title
                } else {
                    &self.error
                };
                let hit = egui::Rect::from_min_max(
                    r.min + egui::vec2(0., 12.),
                    egui::pos2(at(-4.).x - 22., r.bottom()),
                );
                let paint = ui.painter().with_clip_rect(hit);
                paint.text(
                    egui::pos2(name_x, r.center().y - 10.),
                    egui::Align2::LEFT_CENTER,
                    title,
                    egui::FontId::proportional(16.),
                    t.text_primary,
                );
                let subtitle = if self.info.artist.is_empty() {
                    &self.queue[self.index].source
                } else {
                    &self.info.artist
                };
                paint.text(
                    egui::pos2(name_x, r.center().y + 12.),
                    egui::Align2::LEFT_CENTER,
                    subtitle,
                    egui::FontId::proportional(13.),
                    t.text_secondary,
                );
                open = ui
                    .interact(hit, ui.id().with("song"), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked();
                if icon(ui, icons, "skip-back", at(-1.), t.text_primary) {
                    self.step(false)
                }
                ui.painter().circle_filled(c, 20., accent);
                if icon(
                    ui,
                    icons,
                    if self.paused {
                        "transport.play"
                    } else {
                        "transport.pause"
                    },
                    c,
                    if netflix {
                        Color32::WHITE
                    } else {
                        t.text_on_accent
                    },
                ) {
                    self.toggle()
                }
                if icon(ui, icons, "skip-forward", at(1.), t.text_primary) {
                    self.step(true)
                }
                let end = r.right() - 24.;
                let y = c.y;
                let edge = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 4.));
                let response = ui
                    .interact(
                        edge.expand2(egui::vec2(0., 8.)),
                        ui.id().with("song_edge"),
                        egui::Sense::click_and_drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if self.duration > 0. && (response.clicked() || response.dragged()) {
                    if let (Some(m), Some(pos)) = (&self.mpv, response.interact_pointer_pos()) {
                        self.last_sample = None;
                        self.elapsed =
                            self.duration * ((pos.x - r.left()) / r.width()).clamp(0., 1.) as f64;
                        let _ = m.command("seek", &[&self.elapsed.to_string(), "absolute"]);
                    }
                }
                let frac = (self.elapsed / self.duration.max(0.01)).clamp(0., 1.) as f32;
                let x = edge.left() + edge.width() * frac;
                ui.painter().rect_filled(edge, 0, t.divider_strong);
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(edge.min, egui::pos2(x, edge.bottom())),
                    0,
                    accent,
                );
                if response.dragged() || response.hovered() {
                    ui.painter()
                        .circle_filled(egui::pos2(x, edge.center().y), 5., accent);
                }
                let time_right = end - if compact { 30. } else { 172. };
                if time_right - at(3.).x > 126. {
                    ui.painter().text(
                        egui::pos2(time_right, y),
                        egui::Align2::RIGHT_CENTER,
                        format!("{}  /  {}", clock(self.elapsed), clock(self.duration)),
                        egui::FontId::proportional(12.),
                        t.text_secondary,
                    );
                }
                if !compact {
                    if icon(
                        ui,
                        icons,
                        "transport.volume",
                        egui::pos2(end - 142., y),
                        t.text_secondary,
                    ) {
                        if let Some(m) = &self.mpv {
                            let _ = m.command("cycle", &["mute"]);
                        }
                    }
                    if let Some(v) = bar(
                        ui,
                        "volume",
                        egui::pos2(end - 76., y),
                        86.,
                        self.volume / 100.,
                        t.text_primary,
                        t.divider_strong,
                    ) {
                        self.volume = v * 100.;
                        if let Some(m) = &self.mpv {
                            let _ = m.set_property("volume", self.volume);
                            let _ = m.set_property("mute", false);
                        }
                    }
                }
                if icon(
                    ui,
                    icons,
                    "action.close",
                    egui::pos2(end, y),
                    t.text_secondary,
                ) {
                    self.flush();
                    self.mpv = None;
                    self.queue.clear();
                    self.pending = None;
                    self.info = Info::default();
                }
            });
        open
    }

    fn heart(
        &mut self,
        ui: &mut egui::Ui,
        icons: &IconRegistry,
        key: &str,
        center: egui::Pos2,
        color: Color32,
    ) {
        let saved = self.stats.get(key).is_some_and(|s| s.favourite);
        if icon(
            ui,
            icons,
            if saved { "heart-fill" } else { "heart" },
            center,
            if saved {
                Color32::from_rgb(244, 55, 81)
            } else {
                color
            },
        ) {
            self.stats.entry(key.into()).or_default().favourite = !saved;
            self.dirty = true;
            self.flush()
        }
    }

    fn catalog(&self, items: &[MediaItem], state: &valor_ui::shell_state::ShellState) -> Vec<Song> {
        let mut songs: Vec<_> = items
            .iter()
            .filter(|it| !it.is_missing && audio_mime(it.file_path.as_ref()).is_some())
            .map(|it| Song::local(it.file_path.as_ref()))
            .chain(
                state.connected_items()
                    .filter(|r| r.kind == "music")
                    .map(Song::remote),
            )
            .collect();
        let mut seen: std::collections::HashSet<_> = songs.iter().map(|s| s.key.clone()).collect();
        for song in &self.queue {
            if !song.key.starts_with("server:") && seen.insert(song.key.clone()) {
                songs.push(song.clone())
            }
        }
        for (k, s) in &self.stats {
            if s.favourite && k.starts_with("file:") && seen.insert(k.clone()) {
                songs.push(Song::local(k[5..].as_ref()))
            }
        }
        for song in &mut songs {
            if let Some(stat) = self.stats.get(&song.key).filter(|s| !s.title.is_empty()) {
                song.label.clone_from(&stat.title);
            }
        }
        songs.sort_by_cached_key(|s| s.label.to_lowercase());
        songs
    }
    pub(super) fn search_entries(
        &self,
        items: &[MediaItem],
        state: &valor_ui::shell_state::ShellState,
    ) -> Vec<(String, String)> {
        self.catalog(items, state)
            .into_iter()
            .map(|song| {
                let artist = self
                    .stats
                    .get(&song.key)
                    .map(|s| s.artist.as_str())
                    .unwrap_or_default();
                let title = if artist.is_empty() {
                    song.label
                } else {
                    format!("{}   ·   {}", song.label, artist)
                };
                (title, song.path)
            })
            .collect()
    }

    fn toggle(&mut self) {
        if self.paused
            && self
                .mpv
                .as_ref()
                .is_some_and(|m| m.get_property::<bool>("eof-reached").unwrap_or(false))
        {
            self.load(0)
        } else {
            self.paused = !self.paused;
            self.last_sample = None;
            self.sync_pause();
            if self.paused {
                self.flush()
            }
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.queue.is_empty() || self.interrupted || self.eq_open || self.picker {
            return;
        }
        let key = ctx.input_mut(|i| {
            [
                egui::Key::Space,
                egui::Key::ArrowLeft,
                egui::Key::ArrowRight,
            ]
            .into_iter()
            .find(|key| !i.modifiers.any() && i.consume_key(egui::Modifiers::NONE, *key))
        });
        match key {
            Some(egui::Key::Space) => self.toggle(),
            Some(egui::Key::ArrowLeft) => self.step(false),
            Some(egui::Key::ArrowRight) => self.step(true),
            _ => return,
        }
        ctx.request_repaint();
    }

    pub(super) fn library(
        &mut self,
        ui: &mut egui::Ui,
        items: &[MediaItem],
        state: &mut valor_ui::shell_state::ShellState,
        icons: &IconRegistry,
        t: &ShellTokens,
        netflix: bool,
    ) {
        use egui::{pos2, vec2, Align2, FontId, Rect, Sense};
        let accent = if netflix {
            Color32::from_rgb(236, 24, 41)
        } else {
            t.accent
        };
        let panel = if netflix {
            Color32::from_rgb(31, 29, 34)
        } else {
            t.card_fill
        };
        let mut songs = self.catalog(items, state);
        let playlists = state.music_tab == 3 && !state.music_inside_list;
        let mut missing = 0;
        if state.music_tab == 3 && state.music_inside_list {
            let by_key: std::collections::HashMap<_, _> =
                songs.into_iter().map(|s| (s.key.clone(), s)).collect();
            let keys = self
                .lists
                .get(&self.selected)
                .map(Vec::as_slice)
                .unwrap_or_default();
            songs = keys
                .iter()
                .filter_map(|key| {
                    by_key
                        .get(key)
                        .cloned()
                        .or_else(|| key.strip_prefix("file:").map(|p| Song::local(p.as_ref())))
                })
                .collect();
            missing = keys.len() - songs.len();
        } else if state.music_tab == 2 {
            songs = self.queue.clone()
        } else if state.music_tab == 1 {
            songs.retain(|s| self.stats.get(&s.key).is_some_and(|p| p.favourite))
        }
        let count = if playlists {
            self.lists.len()
        } else {
            songs.len()
        };
        let noun = if playlists { "playlist" } else { "track" };
        let summary = format!("{count} {noun}{}", if count == 1 { "" } else { "s" });
        if state.music_summary != summary {
            state.music_summary = summary.clone();
            ui.ctx().request_repaint()
        }
        let mut bounds = ui.max_rect().shrink2(vec2(24., 16.));
        if netflix || !state.music_toolbar {
            let bar = Rect::from_min_size(bounds.min, vec2(bounds.width(), 44.));
            let mut start = bar.left();
            if netflix {
                let heading = ui.painter().text(
                    bar.left_center(),
                    Align2::LEFT_CENTER,
                    "Music",
                    FontId::proportional(if bar.width() < 700. { 24. } else { 28. }),
                    t.text_primary,
                );
                let count = ui.painter().text(
                    heading.right_center() + vec2(12., 2.),
                    Align2::LEFT_CENTER,
                    &summary,
                    FontId::proportional(13.),
                    t.text_secondary,
                );
                start = count.right() + 12.;
            }
            let slot = ((bar.right() - 125. - start) / 4.).clamp(64., 106.);
            let first = (bar.center().x - 2. * slot).max(start);
            ui.painter().hline(
                bar.x_range(),
                bar.bottom(),
                egui::Stroke::new(1., t.divider),
            );
            let mut active = None;
            for (i, name) in ["Tracks", "Favourites", "Queue", "Playlists"]
                .iter()
                .enumerate()
            {
                let r =
                    Rect::from_min_size(pos2(first + i as f32 * slot, bar.top()), vec2(slot, 44.));
                let sel = i == state.music_tab;
                let label = ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    *name,
                    FontId::proportional(if slot < 81. { 12. } else { 14. }),
                    if sel {
                        t.text_primary
                    } else {
                        t.text_secondary
                    },
                );
                if sel {
                    active = Some(Rect::from_center_size(
                        pos2(r.center().x, r.bottom() - 1.),
                        vec2(label.width() + 14., 3.),
                    ))
                }
                if ui
                    .interact(r, ui.id().with(("music_tab", i)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.music_tab = i;
                    state.music_inside_list = false;
                    ui.ctx().request_repaint();
                }
            }
            if let Some(r) = valor_ui::ui_helpers::arke_glide_rect(
                ui,
                egui::Id::unique("audio_tab"),
                Some(state.music_tab),
                active,
                state.settings_reduce_motion,
            ) {
                ui.painter().rect_filled(r, 2, accent);
            }
            for (grid, name, offset) in [(true, "view-grid", 59.), (false, "view-list", 19.)] {
                let c = bar.right_center() - vec2(offset, 0.);
                if state.music_grid == grid {
                    ui.painter().rect_filled(
                        Rect::from_center_size(c, vec2(34., 32.)),
                        8,
                        t.selected_fill,
                    );
                }
                if icon(
                    ui,
                    icons,
                    name,
                    c,
                    if state.music_grid == grid {
                        accent
                    } else {
                        t.text_secondary
                    },
                ) {
                    state.music_grid = grid;
                }
            }
            if !playlists
                && !songs.is_empty()
                && icon(
                    ui,
                    icons,
                    "transport.play",
                    bar.right_center() - vec2(104., 0.),
                    t.text_primary,
                )
            {
                self.queue = songs.clone();
                self.load(0)
            }
            bounds.min.y = bar.bottom() + 18.;
        } else if std::mem::take(&mut state.music_play_all) && !playlists && !songs.is_empty() {
            self.queue = songs.clone();
            self.load(0);
        }
        if playlists {
            self.playlist_browser(ui, icons, bounds, t, panel, accent, state);
            return;
        }
        if state.music_tab == 3 && state.music_inside_list {
            if icon(
                ui,
                icons,
                "action.back",
                bounds.min + vec2(18., 18.),
                t.text_primary,
            ) {
                state.music_inside_list = false;
            }
            ui.painter().text(
                bounds.min + vec2(44., 18.),
                Align2::LEFT_CENTER,
                &self.selected,
                FontId::proportional(18.),
                t.text_primary,
            );
            bounds.min.y += 46.;
        }
        if missing > 0 {
            ui.painter().text(
                bounds.min,
                Align2::LEFT_TOP,
                format!("{missing} server tracks unavailable"),
                FontId::proportional(13.),
                t.text_secondary,
            );
            bounds.min.y += 24.;
        }
        let mut left = bounds;
        if let Some(song) = self.queue.get(self.index).cloned() {
            let card = Rect::from_min_size(bounds.min, vec2(bounds.width(), 104.));
            let paint = ui.painter().clone();
            paint.rect_filled(card, 16, panel);
            let art = Rect::from_min_size(card.min + vec2(12., 12.), vec2(80., 80.));
            cover(ui, icons, &self.info, art, accent);
            let x = art.right() + 16.;
            let cy = card.center().y;
            let wide = card.width() > 760.;
            let button = Rect::from_center_size(pos2(card.right() - 80., cy), vec2(126., 36.));
            let limit = if wide {
                card.left() + card.width() * 0.51
            } else {
                button.left() - 20.
            };
            let meta = paint.with_clip_rect(Rect::from_min_max(
                pos2(x, card.top()),
                pos2(limit, card.bottom()),
            ));
            let status = if self.paused { "Paused" } else { "Now playing" };
            for (n, h) in [5., 12., 8., 14., 6.].iter().enumerate() {
                let h = if self.paused { 4. } else { *h };
                meta.rect_filled(
                    Rect::from_center_size(pos2(x + 1.5 + n as f32 * 4., cy - 26.), vec2(2.5, h)),
                    1,
                    accent,
                );
            }
            meta.text(
                pos2(x + 26., cy - 26.),
                Align2::LEFT_CENTER,
                status,
                FontId::proportional(12.),
                t.text_secondary,
            );
            let fit = |label: &str, width: f32, size: f32| {
                valor_ui::ui_helpers::truncate_text_exact(
                    &paint,
                    label,
                    FontId::proportional(size),
                    width,
                )
            };
            meta.text(
                pos2(x, cy),
                Align2::LEFT_CENTER,
                fit(&self.info.title, limit - x, 20.),
                FontId::proportional(20.),
                t.text_primary,
            );
            let artist = if self.info.artist.is_empty() {
                &song.source
            } else {
                &self.info.artist
            };
            let byline = if self.info.album.is_empty() {
                artist.clone()
            } else {
                format!("{artist}  ·  {}", self.info.album)
            };
            meta.text(
                pos2(x, cy + 25.),
                Align2::LEFT_CENTER,
                fit(&byline, limit - x, 13.),
                FontId::proportional(13.),
                t.text_secondary,
            );
            if wide {
                let stat = self.stats.get(&song.key).cloned().unwrap_or_default();
                let step = (button.left() - limit - 20.) / 2.;
                for (i, (name, value)) in [
                    ("Plays", stat.plays.to_string()),
                    ("Listening time", clock(stat.seconds)),
                ]
                .into_iter()
                .enumerate()
                {
                    let sx = limit + step * i as f32;
                    paint.vline(sx, cy - 20. ..=cy + 20., egui::Stroke::new(1., t.divider));
                    paint.text(
                        pos2(sx + 18., cy - 12.),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(12.),
                        t.text_secondary,
                    );
                    paint.text(
                        pos2(sx + 18., cy + 10.),
                        Align2::LEFT_CENTER,
                        value,
                        FontId::proportional(16.),
                        t.text_primary,
                    );
                }
            }
            paint.rect_filled(
                button,
                18,
                if self.show_details {
                    accent
                } else {
                    t.field_fill
                },
            );
            let tint = if self.show_details {
                if netflix {
                    Color32::WHITE
                } else {
                    t.text_on_accent
                }
            } else {
                t.text_primary
            };
            paint.text(
                button.center() - vec2(10., 0.),
                Align2::CENTER_CENTER,
                "Track info",
                FontId::proportional(13.),
                tint,
            );
            icons.paint_icon(
                ui,
                if self.show_details {
                    "caret-up"
                } else {
                    "caret-down"
                },
                Rect::from_center_size(button.right_center() - vec2(22., 0.), vec2(15., 15.)),
                tint,
            );
            if ui
                .interact(button, ui.id().with("track_info"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.show_details = !self.show_details;
            }
            left.min.y = card.bottom() + 16.;
            if self.show_details {
                let h = (left.height() * 0.48).clamp(110., 268.);
                let region = Rect::from_min_size(left.min, vec2(left.width(), h));
                let mut info_ui = ui.new_child(egui::UiBuilder::new().max_rect(region));
                info_ui.shrink_clip_rect(region);
                egui::ScrollArea::vertical()
                    .id_salt(("track_details", &song.key))
                    .auto_shrink([false, true])
                    .show(&mut info_ui, |ui| {
                        egui::Frame::new()
                            .fill(panel)
                            .inner_margin(16)
                            .corner_radius(14)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                self.details(
                                    ui,
                                    state.settings.audio_lyrics,
                                    state.settings.audio_credits,
                                    t,
                                    accent,
                                    netflix,
                                );
                            });
                    });
                left.min.y = info_ui.min_rect().bottom().min(region.bottom()) + 14.;
            }
        }
        if songs.is_empty() {
            let (glyph, title, caption) = match state.music_tab {
                1 => (
                    "heart",
                    "No favourites yet",
                    "Select the heart on a track to save it here.",
                ),
                2 => (
                    "queue",
                    "Your queue is empty",
                    "Add a track using the queue icon.",
                ),
                3 => (
                    "folder-plus",
                    "This playlist is empty",
                    "Use the playlist icon on a track to add it here.",
                ),
                _ => (
                    "transport.audio",
                    "No tracks yet",
                    "Drop audio files here or add a folder in Scans.",
                ),
            };
            let c = left.center();
            icons.paint_icon(
                ui,
                glyph,
                Rect::from_center_size(c - vec2(0., 50.), egui::Vec2::splat(42.)),
                accent,
            );
            ui.painter().text(
                c,
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(21.),
                t.text_primary,
            );
            ui.painter().text(
                c + vec2(0., 30.),
                Align2::CENTER_CENTER,
                caption,
                FontId::proportional(13.),
                t.text_secondary,
            );
            return;
        }
        let mut list = ui.new_child(egui::UiBuilder::new().max_rect(left));
        list.shrink_clip_rect(left);
        if songs.iter().any(|s| s.path.contains("/api/valor/stream/")) {
            list.checkbox(&mut self.aac, "Stream AAC");
        }
        let columns = if state.music_grid {
            ((left.width() + 12.) / 195.).floor().max(1.) as usize
        } else {
            1
        };
        let h = if state.music_grid { 214. } else { 60. };
        list.spacing_mut().item_spacing.y = 8.;
        egui::ScrollArea::vertical()
            .id_salt((
                "audio_tracks",
                state.music_tab,
                state.music_grid,
                &self.selected,
            ))
            .show_rows(&mut list, h, songs.len().div_ceil(columns), |ui, range| {
                for row in range {
                    let (line, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                    let width = (line.width() + 12.) / columns as f32 - 12.;
                    for col in 0..columns {
                        let i = row * columns + col;
                        let Some(s) = songs.get(i) else { break };
                        let r = Rect::from_min_size(
                            line.min + vec2(col as f32 * (width + 12.), 0.),
                            vec2(width, h),
                        );
                        let current = self
                            .queue
                            .get(self.index)
                            .is_some_and(|song| song.key == s.key)
                            && (state.music_tab != 2 || self.index == i);
                        if state.music_grid || current {
                            ui.painter().rect_filled(
                                r,
                                10,
                                if current { t.selected_fill } else { panel },
                            );
                        }
                        let mut hit = r;
                        let text = if state.music_grid {
                            hit.max.y -= 42.;
                            let art = Rect::from_center_size(
                                pos2(r.center().x, r.top() + 58.),
                                vec2(94., 94.),
                            );
                            if current {
                                cover(ui, icons, &self.info, art, accent)
                            } else {
                                cover(ui, icons, &Info::default(), art, t.text_secondary)
                            }
                            pos2(r.left() + 12., r.top() + 122.)
                        } else {
                            hit.max.x -= if state.music_tab == 3 { 150. } else { 114. };
                            let c = pos2(r.left() + 22., r.center().y);
                            if current {
                                icons.paint_icon(
                                    ui,
                                    "transport.audio",
                                    Rect::from_center_size(c, vec2(22., 22.)),
                                    accent,
                                )
                            } else {
                                ui.painter().text(
                                    c,
                                    Align2::CENTER_CENTER,
                                    format!("{:02}", i + 1),
                                    FontId::proportional(13.),
                                    t.text_secondary,
                                );
                            }
                            pos2(r.left() + 46., r.center().y - 11.)
                        };
                        let stat = self.stats.get(&s.key).cloned().unwrap_or_default();
                        let title = if current && !self.info.title.is_empty() {
                            &self.info.title
                        } else if !stat.title.is_empty() {
                            &stat.title
                        } else {
                            &s.label
                        };
                        let p = ui.painter().with_clip_rect(hit.shrink(5.));
                        let max_text_w = (hit.max.x - text.x - 12.).max(20.);
                        let title_fit = valor_ui::ui_helpers::truncate_text_exact(
                            &p,
                            title,
                            FontId::proportional(16.),
                            max_text_w,
                        );
                        p.text(
                            text,
                            Align2::LEFT_CENTER,
                            title_fit,
                            FontId::proportional(16.),
                            t.text_primary,
                        );
                        let meta = if hit.width() < 330. {
                            format!("{}   ·   {}", plays(stat.plays), clock(stat.seconds))
                        } else {
                            format!(
                                "{}   ·   {}   ·   {} listened",
                                if stat.artist.is_empty() {
                                    &s.source
                                } else {
                                    &stat.artist
                                },
                                plays(stat.plays),
                                clock(stat.seconds)
                            )
                        };
                        let meta_fit = valor_ui::ui_helpers::truncate_text_exact(
                            &p,
                            &meta,
                            FontId::proportional(12.),
                            max_text_w,
                        );
                        p.text(
                            text + vec2(0., 23.),
                            Align2::LEFT_CENTER,
                            meta_fit,
                            FontId::proportional(12.),
                            t.text_secondary,
                        );
                        if ui
                            .interact(hit, ui.id().with(("audio_song", i)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            if state.music_tab != 2 {
                                self.queue = songs.clone()
                            }
                            self.load(i)
                        }
                        let end = if state.music_grid {
                            r.right_bottom() - vec2(24., 22.)
                        } else {
                            r.right_center() - vec2(20., 0.)
                        };
                        self.heart(ui, icons, &s.key, end - vec2(76., 0.), t.text_secondary);
                        if icon(
                            ui,
                            icons,
                            "folder-plus",
                            end - vec2(38., 0.),
                            t.text_secondary,
                        ) {
                            self.target = Some(s.clone());
                            self.picker = true
                        }
                        if icon(ui, icons, "queue", end, t.text_secondary) {
                            self.enqueue(s.clone())
                        }
                        if state.music_tab == 3
                            && icon(ui, icons, "minus", end - vec2(114., 0.), t.text_secondary)
                        {
                            if let Some(keys) = self.lists.get_mut(&self.selected) {
                                keys.retain(|key| key != &s.key)
                            }
                            self.save_lists();
                        }
                    }
                }
            });
    }

    fn playlist_browser(
        &mut self,
        ui: &mut egui::Ui,
        icons: &IconRegistry,
        area: egui::Rect,
        t: &ShellTokens,
        panel: Color32,
        accent: Color32,
        state: &mut valor_ui::shell_state::ShellState,
    ) {
        use egui::{pos2, vec2, Align2, FontId, Rect, Sense};
        let names: Vec<_> = self.lists.keys().cloned().collect();
        let empty = names.is_empty();
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(area));
        body.shrink_clip_rect(area);
        egui::ScrollArea::vertical()
            .id_salt(("audio_lists", state.music_grid))
            .show(&mut body, |ui| {
                let grid = state.music_grid || empty;
                let cols = if grid {
                    (ui.available_width() / 210.).floor().max(1.) as usize
                } else {
                    1
                };
                let w = if grid {
                    ((ui.available_width() + 14.) / cols as f32 - 14.).min(240.)
                } else {
                    ui.available_width()
                };
                let h = if grid { 176. } else { 64. };
                for i in 0..=names.len() {
                    let origin = if empty {
                        area.center() - vec2(w, h) * 0.5
                    } else {
                        ui.max_rect().min
                            + vec2((i % cols) as f32 * (w + 14.), (i / cols) as f32 * (h + 14.))
                    };
                    let r = Rect::from_min_size(origin, vec2(w, h));
                    let new = i == 0;
                    let title = if new {
                        "Create playlist"
                    } else {
                        &names[i - 1]
                    };
                    ui.painter()
                        .rect_filled(r, 14, if new { t.selected_fill } else { panel });
                    let c = if grid {
                        r.center() - vec2(0., 26.)
                    } else {
                        r.left_center() + vec2(34., 0.)
                    };
                    ui.painter().circle_filled(
                        c,
                        if grid { 31. } else { 21. },
                        if new { accent } else { t.field_fill },
                    );
                    icons.paint_icon(
                        ui,
                        if new {
                            "action.plus"
                        } else {
                            "transport.audio"
                        },
                        Rect::from_center_size(c, vec2(26., 26.)),
                        if new { t.text_on_accent } else { accent },
                    );
                    let p = ui.painter().with_clip_rect(r.shrink(8.));
                    let y = if new { 0. } else { -10. };
                    let at = if grid {
                        r.center() + vec2(0., 48. + y)
                    } else {
                        pos2(r.left() + 72., r.center().y + y)
                    };
                    let align = if grid {
                        Align2::CENTER_CENTER
                    } else {
                        Align2::LEFT_CENTER
                    };
                    p.text(at, align, title, FontId::proportional(16.), t.text_primary);
                    if !new {
                        let n = self.lists[title].len();
                        p.text(
                            at + vec2(0., 22.),
                            align,
                            format!("{} {}", n, if n == 1 { "track" } else { "tracks" }),
                            FontId::proportional(13.),
                            t.text_secondary,
                        );
                    }
                    if ui
                        .allocate_rect(r, Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        if new {
                            self.target = None;
                            self.picker = true;
                        } else {
                            self.selected = title.into();
                            state.music_inside_list = true;
                        }
                    }
                }
            });
    }
    fn details(
        &mut self,
        ui: &mut egui::Ui,
        lyrics: bool,
        credits: bool,
        t: &ShellTokens,
        accent: Color32,
        netflix: bool,
    ) {
        if self.queue.is_empty() {
            ui.heading("Nothing playing");
            ui.weak("Choose a track to see credits and lyrics.");
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(mut result) => {
                    result.cover = result.cover.or(self.info.cover.take());
                    self.info = result;
                    self.pending = None
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                _ => {}
            }
        }
        ui.spacing_mut().item_spacing.y = 8.;
        ui.label(
            egui::RichText::new("Credits & lyrics")
                .strong()
                .size(16.)
                .color(t.text_primary),
        );
        if self.pending.is_some() {
            ui.spinner();
        } else if (lyrics || credits)
            && ui
                .add_enabled(
                    self.loaded,
                    egui::Button::new(
                        egui::RichText::new(match (lyrics, credits) {
                            (true, true) => "Find artwork, credits and lyrics",
                            (true, false) => "Find lyrics",
                            _ => "Find artwork and credits",
                        })
                        .color(if netflix {
                            Color32::WHITE
                        } else {
                            t.text_on_accent
                        }),
                    )
                    .corner_radius(9)
                    .min_size(egui::vec2(200., 34.))
                    .fill(accent),
                )
                .clicked()
        {
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let ctx = ui.ctx().clone();
            let info = self.info.clone();
            let duration = self.duration;
            std::thread::spawn(move || {
                let _ = tx.send(lookup(info, duration, &ctx, lyrics, credits));
                ctx.request_repaint();
            });
        }
        ui.weak(match (lyrics, credits) {
            (true, true) => "On request • MusicBrainz, Cover Art Archive and LRCLIB",
            (true, false) => "On request • LRCLIB",
            (false, true) => "On request • MusicBrainz and Cover Art Archive",
            _ => "Online lookup is off in Settings → Integrations.",
        });
        if !self.info.lyrics.is_empty() {
            ui.separator();
            ui.label(
                egui::RichText::new(&self.info.lyrics)
                    .color(t.text_primary)
                    .size(15.),
            );
        }
    }
}

fn cover(ui: &mut egui::Ui, icons: &IconRegistry, info: &Info, r: egui::Rect, accent: Color32) {
    if let Some(c) = &info.cover {
        egui::Image::new((c.id(), r.size()))
            .corner_radius(9)
            .paint_at(ui, r);
    } else {
        ui.painter().rect_filled(r, 9, accent.gamma_multiply(0.17));
        ui.painter()
            .circle_filled(r.center(), r.width() * 0.4, Color32::from_gray(28));
        for scale in [0.26, 0.30, 0.34] {
            ui.painter().circle_stroke(
                r.center(),
                r.width() * scale,
                egui::Stroke::new(1., Color32::from_gray(51)),
            );
        }
        ui.painter()
            .circle_filled(r.center(), r.width() * 0.18, accent);
        icons.paint_icon(
            ui,
            "transport.audio",
            r.shrink(r.width() * 0.39),
            Color32::WHITE,
        );
    }
}
fn icon(
    ui: &mut egui::Ui,
    icons: &IconRegistry,
    name: &str,
    c: egui::Pos2,
    color: Color32,
) -> bool {
    let r = egui::Rect::from_center_size(c, egui::vec2(36., 36.));
    icons.paint_icon(ui, name, r.shrink(8.), color);
    ui.interact(
        r,
        ui.id().with((name, c.x as i32, c.y as i32)),
        egui::Sense::click(),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}
fn bar(
    ui: &mut egui::Ui,
    id: &str,
    c: egui::Pos2,
    w: f32,
    f: f64,
    accent: Color32,
    bg: Color32,
) -> Option<f64> {
    let r = egui::Rect::from_center_size(c, egui::vec2(w.max(10.), 4.));
    ui.painter().rect_filled(r, 2, bg);
    let mut filled = r;
    filled.max.x = r.left() + r.width() * f.clamp(0., 1.) as f32;
    ui.painter().rect_filled(filled, 2, accent);
    ui.painter()
        .circle_filled(filled.right_center(), 4., accent);
    let resp = ui.interact(
        r.expand2(egui::vec2(0., 8.)),
        ui.id().with(id),
        egui::Sense::click_and_drag(),
    );
    if resp.clicked() || resp.dragged() {
        return resp
            .interact_pointer_pos()
            .map(|p| ((p.x - r.left()) / r.width()).clamp(0., 1.) as f64);
    }
    None
}

fn artwork(bytes: &[u8], ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.thumbnail(250, 250).to_rgba8();
    Some(ctx.load_texture(
        "album",
        egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            &rgba,
        ),
        Default::default(),
    ))
}

fn local_cover(path: PathBuf, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    for name in ["cover.jpg", "folder.jpg", "cover.png", "Folder.jpg"] {
        let file = path.parent()?.join(name);
        if file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 8_388_608)
        {
            if let Some(cover) = std::fs::read(file).ok().and_then(|b| artwork(&b, ctx)) {
                return Some(cover);
            }
        }
    }
    let mut cmd = std::process::Command::new(valor_cast::find_binary("ffmpeg")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-vf",
            "scale=250:250:force_original_aspect_ratio=decrease",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "pipe:1",
        ])
        .output()
        .ok()?;
    artwork(&out.stdout, ctx)
}

fn plays(n: u64) -> String {
    format!("{} {}", n, if n == 1 { "play" } else { "plays" })
}

fn clock(t: f64) -> String {
    format!("{}:{:02}", t as u64 / 60, t as u64 % 60)
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    let out = silent_curl()
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "9",
            "--max-filesize",
            "4194304",
            "-A",
            "Valor/0.1 (desktop music library)",
            url,
        ])
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}
fn json(url: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&fetch(url)?).ok()
}

fn matches_song(info: &Info, title: &str, artist: &str, seconds: f64, duration: f64) -> bool {
    title.trim().to_lowercase() == info.title.trim().to_lowercase()
        && (info.artist.is_empty()
            || artist.trim().to_lowercase() == info.artist.trim().to_lowercase())
        && (seconds <= 0. || duration <= 0. || (seconds - duration).abs() < 5.)
}
fn lookup(mut info: Info, duration: f64, ctx: &egui::Context, lyrics: bool, credits: bool) -> Info {
    if lyrics {
        let query = url_encode_query(&format!("{} {}", info.artist, info.title));
        if let Some(data) = json(&format!("https://lrclib.net/api/search?q={query}")) {
            if let Some(hit) = data.as_array().and_then(|a| {
                a.iter().find(|h| {
                    matches_song(
                        &info,
                        h["trackName"].as_str().unwrap_or_default(),
                        h["artistName"].as_str().unwrap_or_default(),
                        h["duration"].as_f64().unwrap_or_default(),
                        duration,
                    )
                })
            }) {
                if let Some(s) = hit["artistName"].as_str() {
                    info.artist = s.into()
                }
                if info.album.is_empty() {
                    info.album = hit["albumName"].as_str().unwrap_or_default().into()
                }
                if let Some(s) = hit["plainLyrics"]
                    .as_str()
                    .or_else(|| hit["syncedLyrics"].as_str())
                {
                    info.lyrics = s.into()
                }
            }
        }
    }
    if !credits {
        return info;
    }
    let mut q = format!("recording:\"{}\"", info.title.replace('"', ""));
    if !info.artist.is_empty() {
        q.push_str(&format!(" AND artist:\"{}\"", info.artist.replace('"', "")))
    }
    if let Some(data) = json(&format!(
        "https://musicbrainz.org/ws/2/recording/?fmt=json&limit=8&query={}",
        url_encode_query(&q)
    )) {
        if let Some(hit) = data["recordings"].as_array().and_then(|a| {
            a.iter().find(|h| {
                matches_song(
                    &info,
                    h["title"].as_str().unwrap_or_default(),
                    h["artist-credit"][0]["name"].as_str().unwrap_or_default(),
                    h["length"].as_f64().unwrap_or_default() / 1000.,
                    duration,
                )
            })
        }) {
            if let Some(s) = hit["artist-credit"][0]["name"].as_str() {
                info.artist = s.into()
            }
            if let Some(release) = hit["releases"].as_array().and_then(|a| {
                a.iter().find(|r| {
                    info.album.is_empty()
                        || r["title"]
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(&info.album))
                })
            }) {
                if let Some(s) = release["title"].as_str() {
                    info.album = s.into()
                }
                if let Some(id) = release["id"].as_str().filter(|s| {
                    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                }) {
                    if info.cover.is_none() {
                        info.cover = fetch(&format!(
                            "https://coverartarchive.org/release/{id}/front-250"
                        ))
                        .and_then(|bytes| artwork(&bytes, ctx));
                    }
                }
            }
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_button_cycles_without_starting_playback() {
        let mut music = Music::default();
        music.queue.push(Song::local("test.wav".as_ref()));
        music.paused = true;
        let icons = IconRegistry::new();
        let tokens = ShellTokens::default();
        let ctx = egui::Context::default();
        let pos = egui::pos2(352., 665.);
        for expected in [0, 1, 3, 0] {
            let events = if expected == 0 && music.repeats_left == 0 {
                vec![]
            } else {
                [true, false]
                    .into_iter()
                    .map(|pressed| egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    })
                    .collect()
            };
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1080., 700.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    music.transport(ui, &icons, &tokens, true);
                },
            );
            out.textures_delta.clear();
            assert_eq!(music.repeats_left, expected);
            assert!(music.paused);
        }
    }

    #[test]
    fn music_lists_persist_in_order_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("library.db")).unwrap();
        let mut music = Music::new(db.clone());
        for path in ["b.wav", "a.wav", "b.wav"] {
            music.target = Some(Song::local(path.as_ref()));
            music.add_to_list("Mix".into());
        }
        let restored = Music::new(db);
        assert_eq!(restored.lists["Mix"], ["file:b.wav", "file:a.wav"]);
    }

    #[test]
    fn listening_counts_only_advancing_audio_and_persists_separately() {
        let db = Database::in_memory().unwrap();
        let mut p = Music::new(db.clone());
        let song = Song::local(std::path::Path::new("/tmp/voice.m4b"));
        let key = song.key.clone();
        p.queue.push(song);
        let now = Instant::now();
        p.observe(now, 0.);
        p.observe(now + Duration::from_secs(1), 1.);
        p.observe(now + Duration::from_secs(2), 90.);
        p.observe(now + Duration::from_secs(3), 90.);
        p.observe(now + Duration::from_secs(4), 91.);
        p.stats.get_mut(&key).unwrap().favourite = true;
        drop(p);
        let restored = Music::new(db.clone());
        assert_eq!(restored.stats[&key].plays, 1);
        assert_eq!(restored.stats[&key].seconds, 2.);
        assert!(restored.stats[&key].favourite);
        assert!(db.get_all_items().unwrap().is_empty());
    }

    #[test]
    fn music_scan_and_playback() {
        let dir = tempfile::Builder::new().prefix("music").tempdir().unwrap();
        let path = dir.path().join("Artist - Song.WAV");
        let mut wav = b"RIFF".to_vec();
        wav.extend(32036u32.to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(8000u32.to_le_bytes());
        wav.extend(16000u32.to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(32000u32.to_le_bytes());
        wav.resize(32044, 0);
        std::fs::write(&path, &wav).unwrap();
        std::fs::write(dir.path().join("tiny.mp4"), &wav).unwrap();
        let db = valor_core::db::Database::open(&dir.path().join("library.db")).unwrap();
        db.add_folder_path(dir.path()).unwrap();
        valor_library::scanner::scan_directory(
            dir.path(),
            &db,
            Default::default(),
            Default::default(),
            |_| {},
        )
        .unwrap();
        db.purge_stale_items(valor_library::scanner::MIN_MEDIA_SIZE_BYTES)
            .unwrap();
        let items = db.get_all_items().unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].video_codec.is_none() && items[0].height.is_none());
        assert!(items[0].file_path.ends_with(".WAV"));
        image::RgbImage::new(16, 16)
            .save(dir.path().join("cover.png"))
            .unwrap();
        let mut music = Music::default();
        let ctx = egui::Context::default();
        assert!(music.open_files(std::slice::from_ref(&path)));
        music.enqueue(Song::local(&path));
        assert_eq!(music.index, 0);
        assert_eq!(music.queue.len(), 2);
        for _ in 0..40 {
            music.tick(&ctx, false);
            if music.loaded {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(music.loaded, "{}", music.error);
        assert_eq!(music.info.artist, "Artist");
        music.eq.bands[2] = 3;
        music.eq.boost = 6;
        music.apply_eq();
        let filters = || {
            music
                .mpv
                .as_ref()
                .unwrap()
                .get_property::<String>("af")
                .unwrap()
        };
        let active = filters();
        assert!(
            active.contains("equalizer")
                && active.contains("volume=6dB")
                && active.contains("alimiter"),
            "{active}"
        );
        music.eq = MusicEq::default();
        music.apply_eq();
        assert!(filters().is_empty());
        music.tick(&ctx, true);
        assert!(music
            .mpv
            .as_ref()
            .unwrap()
            .get_property::<bool>("pause")
            .unwrap());
        music.tick(&ctx, false);
        assert!(music.playing());
        music.paused = true;
        music.sync_pause();
        music.tick(&ctx, true);
        music.tick(&ctx, false);
        assert!(music
            .mpv
            .as_ref()
            .unwrap()
            .get_property::<bool>("pause")
            .unwrap());
        music.repeats_left = 3;
        music.step(true);
        assert_eq!(music.repeats_left, 0);
        assert_eq!(music.index, 1);
        music.step(false);
        assert_eq!(music.index, 0);
        music.repeats_left = 3;
        let mut remaining = vec![3];
        for _ in 0..260 {
            music.tick(&ctx, false);
            if remaining.last() != Some(&music.repeats_left) {
                assert_eq!(music.index, 0);
                remaining.push(music.repeats_left);
            }
            if music.index == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(remaining, vec![3, 2, 1, 0]);
        assert_eq!(music.index, 1, "Queue should advance after three replays");
        assert!(local_cover(dir.path().join("Artist - Song.WAV"), &ctx).is_some());
    }
}

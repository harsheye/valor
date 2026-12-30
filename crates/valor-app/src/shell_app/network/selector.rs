use super::{identify, stream_ui, HashMap, PlaybackPosition};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui};
use std::sync::mpsc::Receiver;
use valor_ui::ui_helpers::truncate_text_exact;

use egui::{pos2, Pos2};
use valor_ui::dialog_style as style;
use valor_ui::shell_state::ShellState;
const LINK: Color32 = Color32::from_rgb(238, 123, 132);
const RED: Color32 = LINK;
const PRIMARY: Color32 = Color32::from_rgb(184, 59, 71);
const INK: Color32 = Color32::from_rgb(241, 242, 244);
const MUTED: Color32 = Color32::from_rgb(180, 183, 191);
const LINE: Color32 = Color32::from_rgb(56, 59, 67);
const ROW: f32 = 60.;
const PLACEHOLDER: Color32 = LINE;

fn focus_ring(ui: &Ui, resp: &egui::Response, radius: u8) {
    if resp.has_focus() && ui.input(|i| !i.pointer.any_down()) {
        ui.painter().rect_stroke(
            resp.rect.expand(2.),
            radius,
            Stroke::new(2., INK),
            egui::StrokeKind::Outside,
        );
    }
}

// Treat the virtualized list as one tab stop. Its children may disappear
// during scrolling, so the keyboard cursor lives on the list itself.
fn focus_cycle(ui: &Ui, controls: &[&str]) {
    let ids: Vec<_> = controls.iter().map(|key| ui.scope_id().with(*key)).collect();
    let (tab, back) = ui.input(|i| (i.key_pressed(egui::Key::Tab), i.modifiers.shift));
    ui.memory_mut(|m| {
        let current = ids.iter().position(|id| m.focused() == Some(*id));
        if tab || current.is_none() {
            let next = match current {
                None => 0,
                Some(i) if back => (i + ids.len() - 1) % ids.len(),
                Some(i) => (i + 1) % ids.len(),
            };
            m.move_focus(egui::FocusDirection::None);
            m.request_focus(ids[next]);
        }
    });
}

#[derive(Clone, Debug, Default)]
pub(super) struct TmdbMatchItem {
    pub id: u64,
    pub media_type: String,
    pub title: String,
    pub year: String,
    pub rating: f32,
    pub overview: String,
    pub poster_path: Option<std::path::PathBuf>,
}

#[derive(Default)]
pub(super) struct SelectorUiState {
    pub query: String,
    pub show_search: bool,
    pub pending: Option<Receiver<Option<Vec<TmdbMatchItem>>>>,
    pub results: Vec<TmdbMatchItem>,
    pub active_match: Option<TmdbMatchItem>,
    pub status: String,
    chosen: Option<usize>,
    order: Vec<usize>,
    pub(super) total_bytes: Option<u64>,
    initialized: bool,
    auto_searched: bool,
    auto: bool,
    preview_only: bool,
    requested: String,
    typed_at: Option<f64>,
    words: Vec<String>,
    correction: Option<String>,
    artwork: Option<Receiver<(String, u64, std::path::PathBuf)>>,
    focus: bool,
    episode_names: HashMap<String, String>,
    numbers: HashMap<String, (u32, u32)>,
    history: HashMap<String, PlaybackPosition>,
}
#[derive(Default)]
pub(super) struct Action {
    pub close: bool,
    pub add_part: bool,
    pub pick: Option<usize>,
    pub search_tmdb: Option<String>,
    pub apply_tmdb: Option<TmdbMatchItem>,
}
fn close_button(ui: &mut Ui, close_rect: Rect, salt: &str, tooltip: &str) -> bool {
    let close_resp = ui
        .interact(close_rect, ui.scope_id().with(salt), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    ui.painter().circle_filled(
        close_rect.center(),
        18.,
        if close_resp.hovered() { LINE } else { style::FIELD },
    );
    close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    focus_ring(ui, &close_resp, 20);
    let xs = Stroke::new(1.6, MUTED);
    ui.painter().line_segment(
        [
            close_rect.center() + vec2(-4.2, -4.2),
            close_rect.center() + vec2(4.2, 4.2),
        ],
        xs,
    );
    ui.painter().line_segment(
        [
            close_rect.center() + vec2(4.2, -4.2),
            close_rect.center() + vec2(-4.2, 4.2),
        ],
        xs,
    );
    close_resp.clicked()
}

#[derive(Clone, Debug)]
pub(super) struct SelectorItem {
    pub raw_name: String,
    pub display_name: String,
    pub fingerprint: String,
    pub detail: String,
    pub supported: bool,
}

impl SelectorUiState {
    pub fn search(&mut self, ctx: egui::Context, token: String, query: String) {
        use super::super::{tmdb_artwork, tmdb_get_json, tmdb_search, TmdbSearchKind};
        let (tx, rx) = std::sync::mpsc::channel();
        let (images, art) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        self.artwork = Some(art);
        let auto = self.auto;
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let hits = tmdb_search(TmdbSearchKind::All, &query, ["tv", "movie"], |url| {
                tmdb_get_json(&token, url)
            });
            let Some(hits) = hits else {
                let _ = tx.send(None);
                ctx.request_repaint();
                return;
            };
            let mut posters = Vec::new();
            let results: Vec<TmdbMatchItem> = hits
                .take(12)
                .map(|(hit, poster)| {
                    if let Some(path) = poster {
                        posters.push((hit.media_type.clone(), hit.id, path));
                    }
                    TmdbMatchItem {
                        id: hit.id,
                        media_type: hit.media_type,
                        title: hit.title,
                        year: hit.year,
                        rating: hit.rating,
                        overview: hit.overview,
                        poster_path: None,
                    }
                })
                .collect();
            // Don't make the episode poster wait for unrelated movie results.
            if auto {
                posters.sort_by_key(|(kind, id, _)| {
                    !results.iter().any(|hit| {
                        hit.id == *id && hit.media_type == *kind && hit.title.eq_ignore_ascii_case(&query)
                    })
                });
            }
            tracing::debug!(
                elapsed_ms = started.elapsed().as_millis() as u64,
                count = results.len(),
                "Selector metadata ready"
            );
            // Results remain selectable even if the image CDN is slow.
            if tx.send(Some(results)).is_err() {
                return;
            }
            ctx.request_repaint();
            for (kind, id, path) in posters {
                let local = tmdb_artwork(id, &kind, "w342", Some(&path));
                if let Some(file) = local {
                    if images.send((kind, id, file)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
    }
    fn poll_artwork(&mut self) {
        if let Some(rx) = &self.artwork {
            while let Ok((kind, id, path)) = rx.try_recv() {
                for m in self.results.iter_mut().chain(self.active_match.iter_mut()) {
                    if m.id == id && m.media_type == kind && m.poster_path.is_none() {
                        m.poster_path = Some(path.clone());
                    }
                }
            }
        }
    }
    pub fn prepare(
        &mut self,
        items: &[SelectorItem],
        state: &ShellState,
        positions: &HashMap<String, PlaybackPosition>,
    ) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        let remote: HashMap<_, _> = state
            .all_remote_items
            .iter()
            .map(|r| (r.fingerprint.as_str(), r))
            .collect();
        let mut by_key = HashMap::new();
        for (fp, pos) in positions {
            if let Some(key) = state.library_cache.source_key_by_fp.get(fp).filter(|k| !k.is_empty()) {
                let prev = by_key.entry(key).or_insert(pos);
                if pos.updated_at > prev.updated_at {
                    *prev = pos;
                }
            }
        }
        for item in items {
            let fp = &item.fingerprint;
            if let Some(pos) = state.library_cache.source_key_by_fp.get(fp).and_then(|k| by_key.get(k)) {
                if positions.get(fp).is_none_or(|old| old.updated_at < pos.updated_at) {
                    self.history.insert(fp.clone(), (*pos).clone());
                }
            }
            let parsed = identify(&item.raw_name);
            let ov = state.tmdb_overrides.get(fp);
            let row = remote.get(fp.as_str());
            let tele = state.media_telemetry.get(fp);
            let id = tele
                .and_then(|t| t.tmdb_id)
                .filter(|&id| id > 0)
                .or_else(|| row.and_then(|r| r.tmdb_id).filter(|&id| id > 0));
            let series = ov
                .and_then(|o| o.series_title.as_deref())
                .or_else(|| row.and_then(|r| r.series_name.as_deref()));
            let details = state
                .tmdb_library_details
                .get(fp)
                .filter(|d| id.is_none_or(|i| i == d.tmdb_id));
            let show = series
                .and_then(|s| state.tmdb_info_for(s))
                .filter(|d| id.or_else(|| details.map(|v| v.tmdb_id)).is_none_or(|i| i == d.tmdb_id));
            let info = details.or(show);
            let season = ov
                .and_then(|o| o.season_number)
                .or_else(|| row.and_then(|r| r.season_number))
                .or(parsed.season)
                .unwrap_or(1);
            let episode = ov
                .and_then(|o| o.episode_number)
                .or_else(|| row.and_then(|r| r.episode_number))
                .or(parsed.episode);
            if let Some(n) = episode {
                self.numbers.insert(fp.clone(), (season, n));
                if let Some(title) = show
                    .or(details)
                    .and_then(|s| {
                        s.episode_titles
                            .get(&(season, n))
                            .or_else(|| s.episode_details.get(&(season, n)).map(|d| &d.title))
                    })
                    .filter(|s| !s.is_empty())
                {
                    self.episode_names.insert(fp.clone(), title.clone());
                }
            }
            let id = id.or_else(|| info.map(|d| d.tmdb_id)).unwrap_or(0);
            if id == 0 && ov.is_none() {
                continue;
            }
            if self.active_match.is_some() {
                continue;
            }
            let title = ov
                .and_then(|o| o.series_title.as_ref().or(o.title.as_ref()))
                .or_else(|| info.map(|d| &d.name).filter(|n| !n.is_empty()))
                .or_else(|| row.map(|r| r.series_name.as_ref().unwrap_or(&r.title)))
                .unwrap_or(&parsed.title);
            let tv = ov
                .map(|o| o.series_title.is_some() || o.episode_number.is_some())
                .or_else(|| info.filter(|d| !d.media_type.is_empty()).map(|d| d.media_type == "tv"))
                .unwrap_or(series.is_some() || episode.is_some());
            self.active_match = Some(TmdbMatchItem {
                id,
                media_type: if tv { "tv" } else { "movie" }.into(),
                title: title.clone(),
                year: ov
                    .and_then(|o| o.year)
                    .map(|y| y.to_string())
                    .or_else(|| info.map(|d| d.release_year.clone()).filter(|s| !s.is_empty()))
                    .or_else(|| row.and_then(|r| r.year).or(parsed.year).map(|y| y.to_string()))
                    .unwrap_or_default(),
                rating: info
                    .map(|d| d.vote_average)
                    .filter(|v| *v > 0.)
                    .or_else(|| tele.map(|t| t.vote_average).filter(|r| *r > 0.))
                    .or_else(|| row.and_then(|r| r.tmdb_rating))
                    .unwrap_or_default(),
                poster_path: info
                    .and_then(|d| d.poster_path.clone())
                    .or_else(|| show.and_then(|d| d.poster_path.clone())),
                overview: info.map(|d| d.overview.clone()).unwrap_or_default(),
            });
        }
        self.words.extend(
            state
                .tmdb_library_details
                .values()
                .chain(state.tmdb_series_cache.values())
                .map(|d| d.name.clone())
                .filter(|s| !s.is_empty())
                .take(1500),
        );
    }
    pub(super) fn change_match(&mut self, title: String, has_key: bool) {
        self.show_search = true;
        self.focus = true;
        self.auto_searched = true;
        self.auto = false;
        self.correction = suggestion(&title, &self.words);
        self.query = title;
        self.pending = None;
        self.status.clear();
        if has_key {
            self.requested = self.query.clone();
            self.results.clear();
        }
    }
    pub fn selected(&mut self, m: TmdbMatchItem) {
        self.active_match = Some(m);
        self.show_search = false;
        self.preview_only = false;
        self.episode_names.clear();
        self.status.clear();
        self.pending = None;
        self.typed_at = None;
    }
    pub fn position<'a>(
        &'a self,
        positions: &'a HashMap<String, PlaybackPosition>,
        fp: &str,
    ) -> Option<&'a PlaybackPosition> {
        self.history.get(fp).or_else(|| positions.get(fp))
    }
    fn request(&mut self, q: String, auto: bool, action: &mut Action) {
        self.auto = auto;
        self.requested = q.clone();
        self.typed_at = None;
        self.status.clear();
        self.results.clear();
        action.search_tmdb = Some(q);
    }
    fn poll(&mut self, tv: bool, year: Option<u32>) {
        let Some(rx) = &self.pending else { return };
        let reply = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => None,
        };
        self.pending = None;
        if !self.auto && self.query.trim() != self.requested {
            return;
        }
        let Some(list) = reply else {
            self.status = "TMDB lookup failed. Check the connection and API key, then retry.".into();
            return;
        };
        if self.auto {
            if let Some(active) = &mut self.active_match {
                if let Some(hit) = list
                    .iter()
                    .find(|m| m.id == active.id && m.media_type == active.media_type)
                {
                    if active.poster_path.is_none() {
                        active.poster_path = hit.poster_path.clone();
                    }
                    if active.overview.is_empty() {
                        active.overview = hit.overview.clone();
                    }
                    if active.rating <= 0. {
                        active.rating = hit.rating;
                    }
                    if active.year.is_empty() {
                        active.year = hit.year.clone();
                    }
                }
            } else {
                let pattern = crate::shell_app::network_titles::title_pattern(&self.requested);
                let mut exact = list.iter().filter(|m| {
                    pattern.as_ref().is_some_and(|p| p.is_match(&m.title))
                        && (m.media_type == "tv") == tv
                        && year.is_none_or(|y| m.year == y.to_string())
                });
                if let Some(m) = exact.next().filter(|_| exact.next().is_none()) {
                    self.active_match = Some(m.clone());
                    self.preview_only = true;
                }
            }
        }
        if list.is_empty() {
            self.status = "No TMDB results. Try another title or ID.".into();
        }
        self.words.extend(list.iter().map(|m| m.title.clone()));
        self.correction = suggestion(&self.query, &self.words);
        self.results = list;
    }
}

fn suggestion(q: &str, titles: &[String]) -> Option<String> {
    let q = q.trim();
    if q.len() < 3
        || q.len() > 120
        || q.chars().all(|c| c.is_ascii_digit())
        || q.to_lowercase().starts_with("tmdb:")
    {
        return None;
    }
    let mut changed = false;
    let words = q
        .split_whitespace()
        .map(|word| {
            if word.chars().count() < 3 {
                return word;
            }
            let key = word.to_lowercase();
            let limit = if key.chars().count() >= 7 { 2 } else { 1 };
            let mut best = limit + 1;
            let mut replacement = word;
            for candidate in titles.iter().flat_map(|s| s.split_whitespace()) {
                if candidate.len().abs_diff(word.len()) > limit + 2 {
                    continue;
                }
                let c = candidate.to_lowercase();
                if c == key {
                    return word;
                }
                let distance = strsim::osa_distance(&key, &c);
                if distance < best {
                    best = distance;
                    replacement = candidate
                }
            }
            changed |= replacement != word;
            replacement
        })
        .collect::<Vec<_>>();
    changed.then(|| words.join(" "))
}

fn text(ui: &Ui, at: Pos2, value: &str, size: f32, color: Color32, width: f32) -> Rect {
    let font = FontId::proportional(size);
    let label = truncate_text_exact(ui.painter(), value, font.clone(), width);
    ui.painter().text(at, Align2::LEFT_CENTER, label, font, color)
}

fn link(ui: &mut Ui, at: Pos2, label: &str, width: f32) -> bool {
    let rect = text(ui, at, label, 14., LINK, width);
    let resp = ui
        .interact(rect.expand(3.), ui.scope_id().with(label), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    focus_ring(ui, &resp, 4);
    if resp.hovered() {
        ui.painter().line_segment(
            [pos2(rect.left(), rect.bottom()), pos2(rect.right(), rect.bottom())],
            Stroke::new(1., Color32::WHITE),
        );
    }
    resp.clicked()
}

fn synopsis(ui: &Ui, rect: Rect, value: &str) {
    if value.is_empty() || rect.height() < 16. {
        return;
    }
    let mut job = egui::text::LayoutJob::simple(value.to_owned(), FontId::proportional(12.5), MUTED, rect.width());
    job.wrap.max_rows = (rect.height() / 16.) as usize;
    let g = ui.painter().layout_job(job);
    ui.painter_at(rect).galley(rect.min, g, MUTED);
}

struct Preview {
    header: Rect,
    poster: Rect,
    details: Rect,
    section: Rect,
    list: Rect,
    play: Rect,
    body: Rect,
    compact: bool,
}
impl Preview {
    fn new(ui: &mut Ui, zip: bool) -> Self {
        let width = stream_ui::width(ui.ctx(), 446.);
        ui.set_width(width);
        let compact = width < 380.;
        let height = ui.ctx().content_rect().height();
        let short = zip && height < 540.;
        let gap = if short { 8. } else { 24. };
        ui.spacing_mut().item_spacing.y = gap;
        let ph = if short { 76. } else { 99. };
        // Reserve the same five-row viewport before and after inspection.
        let max_h = (height - 66. - 12. - 36. - gap * 2. - 24.).max(ph + 30. + ROW + 52.);
        let h = if zip {
            (ph + 42. + ROW * 5. + 20. + 52.).min(max_h)
        } else {
            ph + 28. + 52.
        };
        let (header, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
        let (body, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let play = Rect::from_min_size(body.left_bottom() - vec2(0., 52.), vec2(width, 52.));
        let art_width = (width * 0.395).min(176.).min(ph * 16. / 9.);
        let art_h = art_width * 9. / 16.;
        let poster = Rect::from_min_size(body.min + vec2(0., (ph - art_h) / 2.), vec2(art_width, art_h));
        let details = Rect::from_min_max(
            body.min + vec2(art_width + if compact { 12. } else { 20. }, 0.),
            pos2(body.right(), body.top() + ph),
        );
        let section = Rect::from_min_size(body.min + vec2(0., ph), vec2(width, if short { 26. } else { 42. }));
        let list = Rect::from_min_max(
            section.left_bottom(),
            play.right_top() - vec2(0., if short { 6. } else { 20. }),
        );
        Self {
            header,
            body,
            poster,
            details,
            section,
            list,
            play,
            compact,
        }
    }
    fn close(&self) -> Rect {
        Rect::from_center_size(self.header.right_center() - vec2(18., 0.), vec2(36., 36.))
    }
}
fn skeleton_rad(ui: &Ui, r: Rect, radius: f32, reduced: bool) {
    if !r.is_positive() {
        return;
    }
    if reduced {
        ui.painter().rect_filled(r, radius as u8, PLACEHOLDER);
        return;
    }
    // One clamped, rounded highlight strip travels across the whole card.
    let id = egui::Id::unique("preview_shimmer");
    let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let pixels = (0..=64)
            .map(|i| {
                let k = (1. - ((i as f32 - 32.) / 32.).abs()) * 0.10;
                PLACEHOLDER.lerp_to_gamma(INK, k)
            })
            .collect();
        let tex = ui.ctx().load_texture(
            "preview sheen",
            egui::ColorImage::new([65, 1], pixels),
            egui::TextureOptions::LINEAR,
        );
        ui.data_mut(|d| d.insert_temp(id, tex.clone()));
        tex
    });
    let phase = ui.input(|i| (i.time / 1.4).fract() as f32);
    let x = ui.min_rect().left() - 180. + phase * (ui.min_rect().width() + 180.);
    let uv = Rect::from_min_max(pos2((r.left() - x) / 180., 0.), pos2((r.right() - x) / 180., 1.));
    ui.painter()
        .add(egui::epaint::RectShape::filled(r, radius as u8, Color32::WHITE).with_texture(texture.id(), uv));
    ui.ctx().request_repaint();
}

fn footer(ui: &mut Ui, remember: Option<&mut bool>, reduced: bool) {
    let remember_id = ui.scope_id().with("remember");
    ui.vertical_centered(|ui| {
        if let Some(remember) = remember {
            let label = "Remember links on this device";
            let font = FontId::proportional(if ui.available_width() < 244. { 12. } else { 14. });
            let g = ui
                .painter()
                .layout(label.to_owned(), font, MUTED, (ui.available_width() - 26.).max(1.));
            let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 26., 24.), Sense::hover());
            let response = ui.interact(r, remember_id, Sense::click());
            focus_ring(ui, &response, 5);
            if response.clicked() {
                *remember = !*remember;
            }
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *remember, label));
            let check = Rect::from_center_size(r.left_center() + vec2(9., 0.), vec2(18., 18.));
            ui.painter().rect(
                check,
                5,
                if *remember { PRIMARY } else { style::FIELD },
                Stroke::new(
                    1.,
                    if response.hovered() || response.has_focus() {
                        LINK
                    } else {
                        LINE
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if *remember {
                valor_ui::icons::paint_asset(ui.painter(), check.shrink(2.), "check", Color32::WHITE);
            }
            ui.painter()
                .galley(r.left_center() + vec2(26., -g.size().y / 2.), g, MUTED);
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        } else {
            let (r, _) = ui.allocate_exact_size(vec2(218., 24.), Sense::hover());
            skeleton_rad(
                ui,
                Rect::from_min_size(r.min + vec2(0., 3.), vec2(18., 18.)),
                5.,
                reduced,
            );
            skeleton_rad(
                ui,
                Rect::from_min_size(r.min + vec2(28., 5.), vec2(190., 14.)),
                7.,
                reduced,
            );
        }
    });
}
/// Filename metadata is provisional. Only the verified ZIP directory can
/// supply playable entries, fingerprints and saved matches.
pub(super) struct ZipPreview {
    pub(super) info: valor_library::parser::ParsedFilename,
    lookup: SelectorUiState,
}

impl ZipPreview {
    pub(super) fn update_name(slot: &mut Option<Self>, name: &str) {
        let info = identify(name);
        if info.title.is_empty() || (valor_player::is_generic_or_opaque_remote_title(&info.title)
            && !super::network_titles::is_numeric_title(&info.title)) { return; }
        if let Some(old) = slot.as_mut().filter(|old| old.info.title.eq_ignore_ascii_case(&info.title)) {
            old.info = info;
        } else {
            *slot = Some(Self { info, lookup: SelectorUiState::default() });
        }
    }
    pub(super) fn from_link(input: &str) -> Option<Self> {
        let links = valor_player::remote_zip::split_links(input);
        let [link] = links.as_slice() else { return None };
        if !valor_player::remote_zip::url_hints_zip(link) {
            let mut preview = None;
            let mut path = url::Url::parse(link).ok()?;
            path.set_query(None);
            path.set_fragment(None);
            let leaf = path.path_segments()?.next_back()?;
            if leaf.contains('.') && matches!(path.scheme(), "http" | "https") {
                Self::update_name(&mut preview, leaf);
            }
            return preview;
        }
        // Decode just the basename, never the signed path or query string.
        let mut path = url::Url::parse(link).ok()?;
        path.set_query(None);
        path.set_fragment(None);
        let leaf = path.path_segments()?.next_back()?;
        if !leaf.to_ascii_lowercase().ends_with(".zip") {
            return None;
        }
        let name = valor_player::display_name_from_url(path.as_str());
        let (media, extension) = name.rsplit_once('.')?;
        if !extension.eq_ignore_ascii_case("zip") {
            return None;
        }
        let info = identify(media);
        if (info.episode.is_none() && info.year.is_none() && info.resolution.is_none())
            || info.title.trim().is_empty()
            || valor_player::is_generic_or_opaque_remote_title(&info.title)
        {
            return None;
        }
        Some(Self {
            info,
            lookup: SelectorUiState::default(),
        })
    }

    pub(super) fn show(&mut self, ui: &mut Ui, reduced: bool, token: &str) -> bool {
        self.prefetch(ui.ctx(), token);
        show_loading(ui, false, reduced)
    }

    pub(super) fn heading(&self) -> String {
        let mut heading = self.info.title.clone();
        if let Some(year) = self.info.year {
            heading.push_str(&format!(" ({year})"));
        }
        if let Some(resolution) = &self.info.resolution {
            heading.push_str(&format!(" · {}", resolution.replace('P', "p")));
        }
        heading
    }

    pub(super) fn prefetch(&mut self, ctx: &egui::Context, token: &str) {
        let lookup = &mut self.lookup;
        if !lookup.auto_searched && !token.trim().is_empty() {
            lookup.auto_searched = true;
            lookup.auto = true;
            lookup.query = self.info.title.clone();
            lookup.requested = lookup.query.clone();
            lookup.search(ctx.clone(), token.to_owned(), lookup.query.clone());
        }
        lookup.poll(self.info.episode.is_some(), self.info.year);
        lookup.poll_artwork();
    }

    pub(super) fn reconcile(self, items: &[SelectorItem], target: &mut SelectorUiState) {
        let Some(first) = items.first() else { return };
        let actual = identify(&first.raw_name);
        if target.active_match.is_some()
            || !self.lookup.auto_searched
            || !actual.title.eq_ignore_ascii_case(&self.info.title)
            || actual.episode.is_some() != self.info.episode.is_some()
            || actual.year != self.info.year
        {
            return;
        }
        // Retain the prepared episode map and watch history. Reuse both
        // completed results and in-flight requests for the confirmed title.
        let lookup = self.lookup;
        target.auto_searched = true;
        target.auto = true;
        target.preview_only = lookup.preview_only;
        target.active_match = lookup.active_match;
        target.query = lookup.query;
        target.requested = lookup.requested;
        target.results = lookup.results;
        target.pending = lookup.pending;
        target.artwork = lookup.artwork;
        target.status = lookup.status;
    }
}

pub(in crate::shell_app) fn show_loading(ui: &mut Ui, direct: bool, reduced: bool) -> bool {
    let layout = Preview::new(ui, !direct);
    focus_cycle(ui, &["close_preview"]);
    let block = |r, rad| skeleton_rad(ui, r, rad, reduced);
    {
        block(
            Rect::from_min_size(layout.header.left_center() - vec2(0., 7.), vec2(96., 14.)),
            7.,
        );
        block(layout.poster, 14.);
        for (i, fraction) in [0.58, 0.96, 0.42].iter().enumerate() {
            let y = [0.12, 0.46, 0.74][i] * layout.details.height();
            block(
                Rect::from_min_size(
                    layout.details.min + vec2(0., y),
                    vec2(layout.details.width() * fraction, if i == 0 { 22. } else { 14. }),
                ),
                7.,
            );
        }
    }
    if !direct {
        let mut row = layout.list.min;
        while row.y + ROW <= layout.list.bottom() {
            for (y, f) in [(10., 0.42), (30., 0.62)] {
                block(
                    Rect::from_min_size(row + vec2(14., y), vec2(layout.list.width() * f, 12.)),
                    6.,
                );
            }
            block(
                Rect::from_min_size(row + vec2(layout.list.width() - 32., 17.), vec2(18., 18.)),
                6.,
            );
            row.y += ROW;
        }
    }
    block(layout.play, 26.);
    footer(ui, None, reduced);
    close_button(ui, layout.close(), "close_preview", "Cancel (Esc)")
        || ui
            .ctx()
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

fn poster(
    ui: &Ui,
    rect: Rect,
    m: Option<&TmdbMatchItem>,
    fingerprint: Option<&str>,
    textures: &mut valor_ui::LruTextureCache,
    loading: bool,
    reduced: bool,
) {
    let path = m.and_then(|m| m.poster_path.as_ref());
    let (texture, pending) = valor_ui::media_pages::tile_art(ui, textures, path, fingerprint);
    if let Some(tex) = texture {
        valor_ui::design_tokens::paint_cover_image(
            ui,
            &tex,
            rect,
            CornerRadius::same(if rect.width() > 90. { 14 } else { 6 }),
        );
    } else if loading || pending {
        skeleton_rad(ui, rect, 14.0, reduced);
    } else {
        ui.painter().rect_filled(rect, 14, style::FIELD);
        ui.painter()
            .rect_stroke(rect, 14, Stroke::new(1., LINE), egui::StrokeKind::Inside);
        triangle(ui, rect.center(), 9., MUTED);
    }
}
fn triangle(ui: &Ui, c: Pos2, r: f32, color: Color32) {
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + vec2(-r * 0.65, -r), c + vec2(r, 0.), c + vec2(-r * 0.65, r)],
        color,
        Stroke::NONE,
    ));
}
fn facts(m: &TmdbMatchItem) -> String {
    let mut parts = Vec::new();
    if !m.year.is_empty() {
        parts.push(m.year.clone());
    }
    if m.rating > 0. {
        parts.push(format!("★ {:.1}", m.rating));
    }
    parts.join("   ·   ")
}
pub(super) fn show_match_search(
    ui: &mut Ui,
    sel: &mut SelectorUiState,
    textures: &mut valor_ui::LruTextureCache,
    has_tmdb_key: bool,
    reduced: bool,
    remember: &mut bool,
) -> Action {
    sel.poll(false, None);
    sel.poll_artwork();
    let mut action = Action::default();
    let layout = Preview::new(ui, true);
    let h = layout.header;
    let close = layout.close();
    if link(ui, h.left_center(), "‹  Back", 80.) || close_button(ui, close, "back", "Back to preview") {
        sel.show_search = false;
        sel.pending = None;
        sel.typed_at = None;
        sel.status.clear();
    }
    text(
        ui,
        h.left_center() + vec2(82., 0.),
        "TMDB search",
        17.,
        Color32::WHITE,
        h.width() - 120.,
    );
    match_search(ui, &layout, sel, &mut action, textures, has_tmdb_key, reduced);
    footer(ui, Some(remember), reduced);
    action
}

fn match_search(
    ui: &mut Ui,
    layout: &Preview,
    sel: &mut SelectorUiState,
    action: &mut Action,
    textures: &mut valor_ui::LruTextureCache,
    key: bool,
    reduced: bool,
) {
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(layout.body));
    ui.spacing_mut().item_spacing.y = 8.;
    let width = layout.body.width();
    let mut trigger = false;
    ui.horizontal(|ui| {
        let edit = ui.add_sized(
            [width - 76., 36.],
            egui::TextEdit::singleline(&mut sel.query)
                .hint_text("Title or TMDB ID")
                .margin(8.)
                .char_limit(160),
        );
        if std::mem::take(&mut sel.focus) {
            edit.request_focus();
        }
        if edit.changed() {
            sel.pending = None;
            sel.results.clear();
            sel.status.clear();
            sel.typed_at = Some(ui.input(|i| i.time));
            sel.correction = suggestion(&sel.query, &sel.words);
        }
        trigger = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        trigger |= ui
            .add_enabled(
                key && !sel.query.trim().is_empty(),
                egui::Button::new("Search")
                    .fill(stream_ui::RED)
                    .min_size(vec2(66., 36.)),
            )
            .clicked();
    });
    if !key {
        ui.label("Add a TMDB API key in Settings to search. Your saved match is unchanged.");
        return;
    }
    if let Some(corrected) = &sel.correction {
        if ui
            .add(
                egui::Label::new(egui::RichText::new(format!("Did you mean “{corrected}”?")).color(LINK))
                    .truncate()
                    .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            sel.query = corrected.clone();
            sel.correction = None;
            trigger = true;
        }
    }
    let q = sel.query.trim().to_owned();
    if let Some(start) = sel.typed_at.filter(|_| q.chars().count() >= 2) {
        let wait = 0.38 - (ui.input(|i| i.time) - start);
        if wait <= 0. {
            trigger = true
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
    }
    if trigger && !q.is_empty() {
        sel.request(q, false, action);
    }
    if sel.pending.is_some() || action.search_tmdb.is_some() {
        let (r, _) = ui.allocate_exact_size(vec2(width, 72.), Sense::hover());
        skeleton_rad(ui, r, 4.0, reduced);
    } else if !sel.status.is_empty() {
        ui.colored_label(RED, &sel.status);
    } else if sel.results.is_empty() {
        ui.label(egui::RichText::new("Search by title or numeric TMDB ID, then select a result.").color(MUTED));
    } else {
        egui::ScrollArea::vertical()
            .id_salt(("match_hits", &sel.requested))
            .max_height(ui.available_height())
            .show(ui, |ui| {
                for m in &sel.results {
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(width - 10., if layout.compact { 118. } else { 108. }),
                        Sense::click(),
                    );
                    let active = sel
                        .active_match
                        .as_ref()
                        .is_some_and(|a| a.media_type == m.media_type && a.id == m.id);
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        4,
                        Color32::from_rgb(
                            if resp.hovered() { 0x24 } else { 0x1A },
                            if resp.hovered() { 0x24 } else { 0x1A },
                            if resp.hovered() { 0x28 } else { 0x1E },
                        ),
                    );
                    focus_ring(ui, &resp, 5);
                    if resp.gained_focus() {
                        resp.scroll_to_me(None);
                    }
                    if active {
                        p.rect_stroke(r, 4, Stroke::new(1., RED), egui::StrokeKind::Inside);
                    }
                    let art = Rect::from_min_size(r.min + vec2(10., 9.), vec2(58., 87.));
                    poster(ui, art, Some(m), None, textures, false, reduced);
                    let at = art.right_top() + vec2(12., 10.);
                    let w = r.right() - at.x - 10.;
                    text(ui, at, &m.title, 16., Color32::WHITE, w);
                    let kind = if m.media_type == "tv" { "Series" } else { "Movie" };
                    text(
                        ui,
                        at + vec2(0., 21.),
                        &format!("{kind}   ·   TMDB ID {}", m.id),
                        12.,
                        MUTED,
                        w,
                    );
                    text(ui, at + vec2(0., 39.), &facts(m), 12., RED, w);
                    synopsis(
                        ui,
                        Rect::from_min_max(at + vec2(0., 52.), r.max - vec2(8., 4.)),
                        &m.overview,
                    );
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let resp = if m.overview.is_empty() {
                        resp
                    } else {
                        resp.on_hover_text(format!("{}\n{}", m.title, m.overview))
                    };
                    if resp.clicked() {
                        action.apply_tmdb = Some(m.clone());
                    }
                }
            });
    }
}

fn state_label(pos: Option<&PlaybackPosition>) -> (String, Color32) {
    match pos {
        Some(p) if p.completed => ("✓ Watched".into(), Color32::from_rgb(123, 214, 172)),
        Some(p) if p.position_secs > 0. => {
            let t = p.position_secs as u64;
            let time = if t >= 3600 {
                format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
            } else {
                format!("{}:{:02}", t / 60, t % 60)
            };
            (format!("Resume {time}"), RED)
        }
        _ => ("Unplayed".into(), MUTED),
    }
}
fn progress(ui: &Ui, r: Rect, pos: Option<&PlaybackPosition>) {
    if let Some(p) = pos.filter(|p| !p.completed && p.position_secs > 0. && p.duration_secs > 0.) {
        ui.painter().rect_filled(r, 2, Color32::from_gray(65));
        let frac = (p.position_secs / p.duration_secs).clamp(0., 1.) as f32;
        ui.painter()
            .rect_filled(Rect::from_min_size(r.min, vec2(r.width() * frac, r.height())), 2, RED);
    }
}
// Index into the original archive throughout. A visual sort must never
// change the entry handed to the player or its history fingerprint.
fn order_entries(items: &[SelectorItem], sel: &mut SelectorUiState) {
    if sel.order.len() == items.len() {
        return;
    }
    if !sel.initialized {
        for item in items {
            let parsed = identify(&item.raw_name);
            if let Some(n) = parsed.episode {
                sel.numbers
                    .entry(item.fingerprint.clone())
                    .or_insert((parsed.season.unwrap_or(1), n));
            }
        }
    }
    sel.order = (0..items.len()).collect();
    sel.order.sort_by(|&a, &b| {
        let (a, b) = (&items[a], &items[b]);
        let key = |item: &SelectorItem| {
            sel.numbers
                .get(&item.fingerprint)
                .copied()
                .unwrap_or((u32::MAX, u32::MAX))
        };
        key(a)
            .cmp(&key(b))
            .then_with(|| valor_core::path_utils::natural_cmp(&a.raw_name, &b.raw_name))
    });
}
fn next_entry(
    items: &[SelectorItem],
    sel: &SelectorUiState,
    positions: &HashMap<String, PlaybackPosition>,
) -> Option<usize> {
    let playable = sel.order.iter().copied().filter(|&i| items[i].supported);
    let pos = |i: usize| sel.position(positions, &items[i].fingerprint);
    sel.chosen
        .filter(|&i| items.get(i).is_some_and(|e| e.supported))
        .or_else(|| {
            playable
                .clone()
                .filter_map(|i| {
                    pos(i)
                        .filter(|p| !p.completed && p.position_secs > 0.)
                        .map(|p| (p.updated_at, i))
                })
                .max_by_key(|&(time, _)| time)
                .map(|(_, i)| i)
        })
        .or_else(|| playable.clone().find(|&i| !pos(i).is_some_and(|p| p.completed)))
        .or_else(|| playable.into_iter().next())
}

fn play_button(ui: &Ui, r: Rect, label: &str) -> bool {
    let resp = ui
        .interact(r, ui.scope_id().with("play"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let p = ui.painter();
    p.rect_filled(
        r,
        26,
        if resp.hovered() {
            Color32::from_rgb(202, 65, 79)
        } else {
            PRIMARY
        },
    );
    focus_ring(ui, &resp, 28);
    let g = p.layout_no_wrap(
        label.into(),
        FontId::proportional(if r.width() < 300. { 14. } else { 16. }),
        INK,
    );
    let at = r.center() - g.size() * 0.5 + vec2(10., 0.);
    triangle(ui, pos2(at.x - 12., r.center().y), 6.5, INK);
    p.galley(at, g, INK);
    resp.clicked()
}

fn episode_row(
    ui: &Ui,
    r: Rect,
    number: Option<u32>,
    label: &str,
    detail: &str,
    pos: Option<&PlaybackPosition>,
    supported: bool,
    selected: bool,
    hover: bool,
) {
    let p = ui.painter();
    if selected || hover {
        p.rect(
            r.shrink(2.),
            12,
            if selected { style::SELECTED } else { LINE },
            if selected {
                Stroke::new(1., PRIMARY)
            } else {
                Stroke::NONE
            },
            egui::StrokeKind::Inside,
        );
    }
    let mut left = r.left_center() + vec2(14., 0.);
    if let Some(n) = number {
        let index = text(ui, left, &n.to_string(), 14., MUTED, 42.);
        left.x += (index.width() + 12.).max(34.);
    }
    let icon = r.right_center() - vec2(23., 0.);
    let (status, tint) = if !supported {
        ("Unsupported".into(), MUTED)
    } else if selected && !pos.is_some_and(|v| v.completed || v.position_secs > 0.) {
        ("Up next".into(), LINK)
    } else {
        state_label(pos)
    };
    let status_width = p
        .layout_no_wrap(status.clone(), FontId::proportional(12.), tint)
        .size()
        .x;
    let w = icon.x - left.x - 23.;
    text(
        ui,
        left - vec2(0., 10.),
        label,
        15.,
        if supported { INK } else { MUTED },
        w,
    );
    let detail_rect = text(
        ui,
        left + vec2(0., 10.),
        detail,
        12.,
        MUTED,
        (w - status_width - 16.).max(1.),
    );
    text(
        ui,
        detail_rect.right_center() + vec2(10., 0.),
        &status,
        12.,
        tint,
        status_width + 4.,
    );
    if supported {
        triangle(ui, icon, 6., if selected || hover { LINK } else { MUTED });
        progress(
            ui,
            Rect::from_min_size(pos2(left.x, r.bottom() - 7.), vec2(w.min(210.), 3.)),
            pos,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show_with_tmdb(
    ui: &mut Ui,
    items: &[SelectorItem],
    parts: usize,
    is_zip: bool,
    reduced: bool,
    positions: &HashMap<String, PlaybackPosition>,
    remember: &mut bool,
    sel: &mut SelectorUiState,
    textures: &mut valor_ui::LruTextureCache,
    has_tmdb_key: bool,
) -> Action {
    let mut action = Action::default();
    let Some(first) = items.first() else {
        action.close = true;
        return action;
    };
    let info = identify(&first.raw_name);
    let base = if !info.title.is_empty() && !valor_player::is_generic_or_opaque_remote_title(&info.title) {
        &info.title
    } else {
        &first.display_name
    };
    let base = if valor_player::is_generic_or_opaque_remote_title(base) {
        ""
    } else {
        base.as_str()
    };
    if is_zip {
        order_entries(items, sel);
    }
    let episodic = info.episode.is_some() || !sel.numbers.is_empty();
    sel.poll(episodic, info.year);
    sel.poll_artwork();
    if !sel.auto_searched {
        sel.auto_searched = true;
        sel.query = sel
            .active_match
            .as_ref()
            .map(|m| m.title.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| base.into());
        if sel.active_match.is_some() {
            sel.words.push(sel.query.clone());
        } else if suggestion(base, &sel.words).is_none() {
            sel.words.push(base.to_owned());
        }
        if has_tmdb_key && !sel.show_search {
            let lookup = match &sel.active_match {
                Some(m) if m.id > 0 && (m.poster_path.is_none() || m.overview.is_empty()) => {
                    Some(m.id.to_string())
                }
                None if !base.is_empty() && (items.len() == 1 || episodic) => Some(base.to_owned()),
                _ => None,
            };
            if let Some(q) = lookup {
                sel.request(q, true, &mut action);
            }
        }
    }
    if sel.show_search {
        return show_match_search(ui, sel, textures, has_tmdb_key, reduced, remember);
    }
    let layout = Preview::new(ui, is_zip);
    let h = layout.header;
    let close = layout.close();
    let m = sel.active_match.as_ref();
    let tv = m.map_or(episodic, |m| m.media_type == "tv");
    let title = m
        .map(|m| m.title.as_str())
        .filter(|t| !t.is_empty())
        .unwrap_or(if base.is_empty() {
            if is_zip {
                "Remote archive"
            } else {
                "Remote video"
            }
        } else {
            base
        });
    let count = items.len();
    let match_label = if m.is_some() { "Change match" } else { "Find match" };
    let mut controls = vec!["close_preview", match_label];
    if is_zip {
        controls.push("+ Add part");
    }
    if items.iter().any(|e| e.supported) {
        if is_zip {
            controls.push("episodes");
        }
        controls.push("play");
    }
    controls.push("remember");
    focus_cycle(ui, &controls);
    text(
        ui,
        h.left_center(),
        if is_zip {
            "Ready to play · ZIP"
        } else {
            "Ready to play"
        },
        15.,
        MUTED,
        h.width() - 40.,
    );
    action.close = close_button(ui, close, "close_preview", "Close (Esc)");
    let loading = sel.pending.is_some() || action.search_tmdb.is_some();
    poster(
        ui,
        layout.poster,
        m,
        Some(&first.fingerprint),
        textures,
        loading,
        reduced,
    );
    let d = layout.details;
    let tight = layout.compact;
    let line = |y: f32, s: &str, size, color| text(ui, d.min + vec2(0., y), s, size, color, d.width());
    let title_rect = line(
        if tv { d.height() * 0.23 } else { 12. },
        title,
        if tight { 18. } else { 24. },
        INK,
    );
    ui.interact(title_rect, ui.scope_id().with("title"), Sense::hover())
        .on_hover_text(title);
    let year = m
        .map(facts)
        .filter(|s| !s.is_empty())
        .or_else(|| info.year.map(|year| year.to_string()));
    let size = first
        .detail
        .split(" · ")
        .find(|s| s.ends_with(" GB") || s.ends_with(" MB") || s.ends_with(" KB"))
        .unwrap_or_default();
    let quality = [info.source.as_deref(), info.resolution.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("  ·  ");
    let summary = if is_zip {
        let noun = match (tv, count) {
            (true, 1) => "episode",
            (true, _) => "episodes",
            (false, 1) => "file",
            _ => "files",
        };
        let season = sel
            .numbers
            .values()
            .next()
            .map(|v| v.0)
            .or(info.season)
            .filter(|&n| tv && sel.numbers.values().all(|&(season, _)| season == n));
        let mut label = season.map_or_else(String::new, |n| format!("Season {n}  ·  "));
        label.push_str(&format!("{count} {noun}"));
        if let Some(size) = sel.total_bytes.filter(|&size| size > 0) {
            label.push_str(&format!("  ·  {}", super::formatted_size(size)));
        }
        label
    } else if tv {
        let mut label = sel
            .numbers
            .get(&first.fingerprint)
            .copied()
            .or_else(|| info.episode.map(|ep| (info.season.unwrap_or(1), ep)))
            .map(|(season, ep)| format!("Season {season}  ·  Episode {ep}"))
            .unwrap_or_default();
        if !size.is_empty() {
            if !label.is_empty() {
                label.push_str("  ·  ");
            }
            label.push_str(size);
        }
        label
    } else if quality.is_empty() {
        "Direct stream".into()
    } else {
        quality
    };

    let mut y = d.height() * 0.54;
    if !tv {
        y = 32.;
        if let Some(year) = &year {
            line(y, year, 12., MUTED);
            y += 16.;
        }
    }
    let summary_rect = if tight && tv {
        let g = ui
            .painter()
            .layout(summary.clone(), FontId::proportional(11.), MUTED, d.width());
        let r = Rect::from_min_size(pos2(d.left(), d.center().y + 2. - g.size().y / 2.), g.size());
        ui.painter().galley(pos2(d.left(), r.top()), g, MUTED);
        r
    } else {
        line(y, &summary, if tight { 11. } else { 13. }, MUTED)
    };
    ui.interact(summary_rect, ui.scope_id().with("summary"), Sense::hover())
        .on_hover_text(&summary);
    if !tv && !is_zip && !size.is_empty() {
        line(y + 17., size, 13., MUTED);
    }
    let at = d.min + vec2(0., d.height() - if tv { 17. } else { 10. });
    let edit = link(ui, at, match_label, d.width());
    if !sel.status.is_empty() {
        let err = text(
            ui,
            layout.header.left_center() + vec2(150., 0.),
            "Match issue",
            12.,
            LINK,
            layout.header.width() - 188.,
        );
        ui.interact(err, ui.scope_id().with("lookup_error"), Sense::hover())
            .on_hover_text(&sel.status);
    } else if let Some(m) = m.filter(|m| !m.overview.is_empty()) {
        ui.interact(layout.poster, ui.scope_id().with("synopsis"), Sense::hover())
            .on_hover_text(&m.overview);
    }
    if edit {
        sel.show_search = true;
        sel.focus = true;
        sel.correction = suggestion(title, &sel.words);
        sel.query = if base.is_empty() && m.is_none() {
            String::new()
        } else {
            title.into()
        };
        sel.pending = None;
        sel.auto = false;
        sel.status.clear();
        if has_tmdb_key && !sel.query.is_empty() {
            sel.request(sel.query.clone(), false, &mut action);
        }
    }
    if is_zip {
        let section = layout.section;
        ui.painter()
            .line_segment([section.left_top(), section.right_top()], Stroke::new(1., LINE));
        if parts > 1 {
            text(ui, section.left_center(), &format!("{parts} parts"), 12., MUTED, 90.);
        }
        if let Some(m) = sel.active_match.as_ref().filter(|m| m.id > 0) {
            let x = if parts > 1 { 80. } else { 0. };
            text(
                ui,
                section.left_center() + vec2(x, 0.),
                &format!("TMDB ID {}", m.id),
                12.,
                MUTED,
                section.width() - x - 94.,
            );
        }
        action.add_part = link(ui, section.right_center() - vec2(82., 0.), "+ Add part", 82.);
        let list_id = ui.scope_id().with("episodes");
        let list = ui.interact(layout.list, list_id, Sense::focusable_noninteractive());
        let mut selected = next_entry(items, sel, positions);
        let mut reveal = sel.chosen.is_none() || list.gained_focus();
        if list.has_focus() {
            use egui::Key;
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            let pressed = |key| ui.input(|i| i.key_pressed(key));
            let forward = pressed(Key::ArrowDown) || pressed(Key::End);
            if forward || pressed(Key::ArrowUp) || pressed(Key::Home) {
                let playable: Vec<_> = sel.order.iter().copied().filter(|&i| items[i].supported).collect();
                if let Some(idx) = playable.iter().position(|&i| Some(i) == selected) {
                    let last = playable.len() - 1;
                    let idx = if pressed(Key::Home) {
                        0
                    } else if pressed(Key::End) {
                        last
                    } else if forward {
                        (idx + 1).min(last)
                    } else {
                        idx.saturating_sub(1)
                    };
                    selected = Some(playable[idx]);
                    reveal = true;
                }
            }
            if pressed(Key::Enter) || pressed(Key::Space) {
                action.pick = selected;
            }
        }
        sel.chosen = selected;
        focus_ring(ui, &list, 10);
        if let Some(i) = selected {
            let e = &items[i];
            let pos = sel.position(positions, &e.fingerprint);
            let verb = match pos {
                Some(p) if p.completed => "Replay",
                Some(p) if p.position_secs > 0. => "Resume",
                _ => "Play",
            };
            let label = if let Some((_, n)) = sel.numbers.get(&e.fingerprint).filter(|_| tv) {
                format!("{verb} episode {n}")
            } else if count == 1 && !tv {
                format!("{verb} movie")
            } else {
                format!(
                    "{verb} file {}",
                    sel.order.iter().position(|&idx| idx == i).unwrap_or(0) + 1
                )
            };
            list.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListBox, true, &label));
            if play_button(ui, layout.play, &label) {
                action.pick = Some(i);
            }
        } else {
            text(
                ui,
                layout.play.left_center(),
                "No supported files in this ZIP",
                14.,
                LINK,
                layout.play.width(),
            );
        }
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(layout.list));
        ui.spacing_mut().item_spacing.y = 0.;
        let mut scroll = egui::ScrollArea::vertical().id_salt(("zip_videos", &first.fingerprint));
        if reveal {
            if let Some(idx) = sel.order.iter().position(|&i| Some(i) == selected) {
                scroll = scroll.vertical_scroll_offset(
                    ((idx as f32 + 0.5) * ROW - layout.list.height() / 2.)
                        .clamp(0., (count as f32 * ROW - layout.list.height()).max(0.)),
                );
            }
        }
        scroll
            .max_height(layout.list.height())
            .min_scrolled_height(30.)
            .show_rows(ui, ROW, count, |ui, range| {
                for idx in range {
                    let i = sel.order[idx];
                    let e = &items[i];
                    let number = sel.numbers.get(&e.fingerprint).copied().filter(|_| tv);
                    let label = if let Some((_, n)) = number {
                        sel.episode_names
                            .get(&e.fingerprint)
                            .cloned()
                            .unwrap_or_else(|| format!("Episode {n}"))
                    } else {
                        e.raw_name.rsplit(['/', '\\']).next().unwrap_or(&e.raw_name).to_owned()
                    };
                    let detail = e
                        .detail
                        .split(" · ")
                        .find(|s| s.ends_with(" GB") || s.ends_with(" MB") || s.ends_with(" KB"))
                        .unwrap_or(&e.detail);
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(layout.list.width() - 10., ROW),
                        if e.supported { Sense::click() } else { Sense::hover() },
                    );
                    let icon = Rect::from_min_size(r.right_top() - vec2(46., 0.), vec2(46., r.height()));
                    episode_row(
                        ui,
                        r,
                        number.map(|(_, n)| n),
                        &label,
                        detail,
                        sel.position(positions, &e.fingerprint),
                        e.supported,
                        selected == Some(i),
                        resp.hovered() || resp.has_focus(),
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::Role::ListBoxOption,
                            e.supported,
                            selected == Some(i),
                            &label,
                        )
                    });
                    let resp = resp.on_hover_text(format!("{}\n{}", e.raw_name, e.detail));
                    if e.supported {
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() || resp.double_clicked() {
                            list.request_focus();
                            if resp.double_clicked()
                                || resp.interact_pointer_pos().is_none_or(|p| icon.contains(p))
                            {
                                action.pick = Some(i);
                            } else {
                                sel.chosen = Some(i);
                            }
                        }
                    }
                }
            });
    } else {
        let r = layout.play;
        let pos = sel.position(positions, &first.fingerprint);
        let verb = match pos {
            Some(p) if p.completed => "Replay",
            Some(p) if p.position_secs > 0. => "Resume",
            _ => "Play",
        };
        let mut label = format!("{verb} {}", if tv { "episode" } else { "movie" });
        if verb == "Resume" {
            label.push_str(&format!("  ·  {}", state_label(pos).0.trim_start_matches("Resume ")));
        }
        let clicked = play_button(ui, r, &label);
        progress(
            ui,
            Rect::from_min_size(r.left_bottom() + vec2(12., -5.), vec2(r.width() - 24., 3.)),
            pos,
        );
        if clicked && first.supported {
            action.pick = Some(0);
        }
    }
    if action.pick.is_some() && sel.preview_only {
        action.apply_tmdb = sel.active_match.clone();
    }
    footer(ui, Some(remember), reduced);
    action
}

#[test]
fn direct_movie_selector_displays_clean_title_without_episode_tags_or_add_part() {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 600.));
    let mut textures = valor_ui::LruTextureCache::default();
    let mut sel = SelectorUiState {
        active_match: Some(TmdbMatchItem {
            overview: "A courtroom drama".into(),
            id: 915935,
            media_type: "movie".into(),
            title: "Anatomy of a Fall".into(),
            year: "2023".into(),
            rating: 7.5,
            poster_path: None,
        }),
        ..Default::default()
    };
    let mut remember = true;
    let items = [SelectorItem {
        raw_name: "Anatomy.of.a.Fall.2024.1080p.BluRay.REMUX.mkv".into(),
        display_name: "Anatomy of a Fall (2024)".into(),
        fingerprint: "https://example.org/movie.mkv".into(),
        detail: "35.34 GB · 1080P".into(),
        supported: true,
    }];
    let positions = HashMap::new();
    let mut texts = Vec::new();
    for frame in 0..4 {
        let mut center = egui::Pos2::ZERO;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                stream_ui::contents(ui, true, |ui| {
                    if frame < 2 {
                        stream_ui::error_dialog(ui, valor_player::remote_zip::WEB_PAGE, "example.org");
                        return;
                    }
                    show_with_tmdb(
                        ui,
                        &items,
                        1,
                        false,
                        true,
                        &positions,
                        &mut remember,
                        &mut sel,
                        &mut textures,
                        false,
                    );
                    center = ui.min_rect().center();
                });
            },
        );
        if frame >= 2 {
            assert!(center.distance(screen.center()) < 1., "{center:?}");
        }
        if frame == 2 {
            stream_ui::assert_translucent_backdrop(&out, screen);
            texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
        }
        out.textures_delta.clear();
    }
    assert!(texts.iter().any(|t| t == "Anatomy of a Fall"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Change match"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "35.34 GB"), "{texts:?}");
    assert_eq!(texts.iter().filter(|t| *t == "Anatomy of a Fall").count(), 1);
    assert!(!texts.iter().any(|t| t.contains("TMDB")), "{texts:?}");
    assert!(
        !texts.iter().any(|t| t == "+ Add part"),
        "direct stream must omit + Add part: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("S1 · E")),
        "movie must not show fake season/episode tags: {texts:?}"
    );
}

#[test]
fn single_zip_episode_and_movie_show_distinct_actions() {
    for width in [360., 960.] {
        for (name, expected) in [
            ("Show.S02E03.mkv", ["Episode 3", "1.25 GB", "Find match"]),
            ("Film.2024.1080p.mkv", ["2024", "Play movie", "Find match"]),
        ] {
            let ctx = egui::Context::default();
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 450.));
            let mut textures = valor_ui::LruTextureCache::default();
            let mut sel = SelectorUiState::default();
            let items = [SelectorItem {
                raw_name: name.into(),
                display_name: String::new(),
                fingerprint: name.into(),
                detail: "1.25 GB".into(),
                supported: true,
            }];
            for frame in 0..4 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        stream_ui::dialog(egui::Id::unique("single_zip")).show(ui.ctx(), |ui| {
                            show_with_tmdb(
                                ui,
                                &items,
                                1,
                                true,
                                true,
                                &HashMap::new(),
                                &mut true,
                                &mut sel,
                                &mut textures,
                                false,
                            );
                        });
                    },
                );
                out.textures_delta.clear();
                if frame == 3 {
                    for text in expected {
                        assert!(
                            out.shapes.iter().any(|s| matches!(&s.shape,
                            egui::Shape::Text(t) if t.galley.text() == text && screen.intersect(s.clip_rect)
                            .contains_rect(Rect::from_min_size(t.pos, t.galley.size())))),
                            "{text} at {width}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn loading_skeleton_fits_without_status_text() {
    for width in [360., 960.] {
        for direct in [true, false] {
            let ctx = egui::Context::default();
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 450.));
            for frame in 0..3 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(frame as f64 * 0.3),
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        stream_ui::dialog(egui::Id::unique("loading_test")).show(ui.ctx(), |ui| {
                            show_loading(ui, direct, true);
                        });
                    },
                );
                out.textures_delta.clear();
                if frame == 2 {
                    assert!(!out.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Text(_))));
                    let blocks: Vec<_> = out
                        .shapes
                        .iter()
                        .filter_map(|s| match &s.shape {
                            egui::Shape::Rect(r) if r.fill == PLACEHOLDER => Some(r.rect),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        blocks.len() >= 7 && blocks.iter().all(|r| screen.contains_rect(*r)),
                        "{blocks:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn series_list_keeps_episode_rows_between_metadata_and_footer() {
    for width in [360., 960.] {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 450.));
        let items: Vec<_> = (1..=8)
            .map(|n| SelectorItem {
                raw_name: format!("Show.S02E{n:02}.mkv"),
                display_name: "Show".into(),
                fingerprint: n.to_string(),
                detail: "720P".into(),
                supported: true,
            })
            .collect();
        let mut sel = SelectorUiState::default();
        let mut textures = valor_ui::LruTextureCache::default();
        for frame in 0..4 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(frame as f64 * 0.25),
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    stream_ui::dialog(egui::Id::unique("series_list")).show(ui.ctx(), |ui| {
                        show_with_tmdb(
                            ui,
                            &items,
                            1,
                            true,
                            true,
                            &HashMap::new(),
                            &mut false,
                            &mut sel,
                            &mut textures,
                            true,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            if frame == 3 {
                let mut bottom = 0.;
                for label in [
                    "Ready to play · ZIP",
                    "Season 2  ·  8 episodes",
                    "Episode 1",
                    "Episode 2",
                    "Remember links on this device",
                ] {
                    let rect = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                let rect = Rect::from_min_size(t.pos, t.galley.size());
                                assert!(screen.intersect(s.clip_rect).contains_rect(rect), "{label} {rect:?}");
                                Some(rect)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} at {width}"));
                    assert!(rect.top() > bottom);
                    bottom = rect.bottom();
                }
            }
        }
    }
}

#[cfg(test)]
mod matching_tests {
    use super::*;
    #[test]
    fn zip_preview_prefetches_behind_skeleton_and_rejects_different_contents() {
        let link = "https://example.org/signed/Walking%20on%20Thin%20Ice%20S01E01%20Korean%201080p%20WEB-DL%20ESub%20[BollyFlix].mkv.zip?bytes=1401665304";
        let mut preview = ZipPreview::from_link(link).unwrap();
        assert_eq!(preview.info.title, "Walking on Thin Ice");
        assert_eq!(preview.info.episode, Some(1));
        let movie = ZipPreview::from_link("https://example.org/Dont.Move.2024.2160p.NF.WEB-DL.DUAL.DDP5.1.DV.HDR.H.265-4kHdHub.Com.mkv.zip").unwrap();
        assert_eq!(movie.heading(), "Dont Move (2024) · 2160p");
        assert!(ZipPreview::from_link("https://example.org/opaque.zip").is_none());
        assert!(ZipPreview::from_link(&format!("{link}\n{link}")).is_none());
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            preview.show(ui, true, "");
        });
        out.textures_delta.clear();
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.is_empty(), "{labels:?}");
        preview.lookup.auto_searched = true;
        let mut state = SelectorUiState::default();
        preview.reconcile(&[row("Another.Show.S01E01.mkv", "other")], &mut state);
        assert!(!state.auto_searched);
    }

    #[test]
    fn confirmed_zip_reuses_pending_lookup_and_keeps_saved_matches() {
        let make = || {
            let mut preview = ZipPreview::from_link("https://example.org/Ghost.Soldier.S01E01.mkv.zip").unwrap();
            preview.lookup.auto = true;
            preview.lookup.auto_searched = true;
            preview.lookup.requested = preview.info.title.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            preview.lookup.pending = Some(rx);
            (preview, tx)
        };
        let rows = [row("Ghost.Soldier.S01E01.mkv", "ep")];
        let (preview, tx) = make();
        let mut target = SelectorUiState::default();
        preview.reconcile(&rows, &mut target);
        assert!(target.auto_searched && target.pending.is_some());
        tx.send(Some(vec![candidate(true)])).unwrap();
        target.poll(true, None);
        assert_eq!(target.active_match.as_ref().unwrap().id, 42);
        let (preview, _) = make();
        target.active_match.as_mut().unwrap().id = 100;
        preview.reconcile(&rows, &mut target);
        assert_eq!(target.active_match.unwrap().id, 100);
    }

    fn candidate(tv: bool) -> TmdbMatchItem {
        TmdbMatchItem {
            id: 42,
            title: "Ghost Soldier".into(),
            media_type: if tv { "tv" } else { "movie" }.into(),
            year: "2026".into(),
            rating: 8.2,
            overview: "An example synopsis".into(),
            poster_path: None,
        }
    }
    fn row(name: &str, fp: &str) -> SelectorItem {
        SelectorItem {
            raw_name: name.into(),
            display_name: "Ghost Soldier".into(),
            fingerprint: fp.into(),
            detail: "1.20 GB · 2160P".into(),
            supported: true,
        }
    }
    #[test]
    fn ordering_and_resume_keep_original_archive_indices() {
        let items = [
            row("Z.S01E10.mkv", "ten"),
            row("A.S01E04.mkv", "four"),
            row("X.S01E02.mkv", "two"),
            row("clip10.mkv", "a"),
            row("clip2.mkv", "b"),
        ];
        let mut sel = SelectorUiState::default();
        order_entries(&items, &mut sel);
        assert_eq!(sel.order, [2, 1, 0, 4, 3]);
        let mut pos = HashMap::new();
        assert_eq!(next_entry(&items, &sel, &pos), Some(2));
        for fp in ["ten", "four"] {
            pos.insert(
                fp.into(),
                PlaybackPosition {
                    fingerprint: fp.into(),
                    position_secs: 20.,
                    duration_secs: 60.,
                    completed: false,
                    updated_at: chrono::Utc::now() - chrono::Duration::seconds(if fp == "ten" { 100 } else { 0 }),
                },
            );
        }
        assert_eq!(next_entry(&items, &sel, &pos), Some(1));
        pos.get_mut("four").unwrap().completed = true;
        assert_eq!(next_entry(&items, &sel, &pos), Some(0));
        sel.chosen = Some(2);
        assert_eq!(next_entry(&items, &sel, &pos), Some(2));
    }

    #[test]
    fn loading_and_preview_share_dimensions_and_close_target() {
        for zip in [false, true] {
            let ctx = egui::Context::default();
            let mut sel = SelectorUiState::default();
            let mut textures = valor_ui::LruTextureCache::default();
            let items = [row("Gift.S01E08.mkv", "a"), row("Gift.S01E10.mkv", "b")];
            let mut prev = None;
            for frame in 0..6 {
                let mut rect = Rect::NOTHING;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 800.))),
                        ..Default::default()
                    },
                    |ui| {
                        stream_ui::contents(ui, true, |ui| {
                            if frame < 3 {
                                show_loading(ui, !zip, true);
                            } else {
                                show_with_tmdb(
                                    ui,
                                    &items[..if zip { 2 } else { 1 }],
                                    1,
                                    zip,
                                    true,
                                    &HashMap::new(),
                                    &mut true,
                                    &mut sel,
                                    &mut textures,
                                    false,
                                );
                            }
                            rect = ui.min_rect();
                        });
                    },
                );
                out.textures_delta.clear();
                if frame >= 2 {
                    let close = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Circle(c) if c.radius == 18. => Some(c.center),
                            _ => None,
                        })
                        .unwrap();
                    assert!(out
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect.size()==vec2(176.,99.))));
                    assert!(out
                        .shapes
                        .iter()
                        .any(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect.size()==vec2(446.,52.))));
                    if let Some(last) = prev {
                        assert_eq!((rect, close), last);
                    }
                    prev = Some((rect, close));
                }
            }
        }
    }

    #[test]
    fn keyboard_cycles_and_plays_sorted_episode() {
        use egui::Key::*;
        let ctx = egui::Context::default();
        let mut sel = SelectorUiState::default();
        let mut textures = valor_ui::LruTextureCache::default();
        let items = [row("Gift.S01E08.mkv", "a"), row("Gift.S01E02.mkv", "b")];
        let mut remember = false;
        for (frame, key) in [
            None,
            None,
            None,
            Some(Tab),
            Some(Tab),
            Some(Tab),
            Some(ArrowDown),
            Some(Enter),
            Some(Tab),
            Some(Tab),
            Some(Space),
            Some(Tab),
            Some(Escape),
        ]
        .into_iter()
        .enumerate()
        {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 800.))),
                ..Default::default()
            };
            if let Some(key) = key {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
            }
            let mut action = Action::default();
            let mut closed = false;
            let mut out = ctx.run_ui(input, |ui| {
                let _ = ui.button("background");
                let modal = stream_ui::contents(ui, true, |ui| {
                    action = show_with_tmdb(
                        ui,
                        &items,
                        1,
                        true,
                        true,
                        &HashMap::new(),
                        &mut remember,
                        &mut sel,
                        &mut textures,
                        false,
                    );
                    let expected = match frame {
                        3 => "Find match",
                        4 => "+ Add part",
                        5..=7 => "episodes",
                        8 => "play",
                        9..=10 => "remember",
                        _ => "close_preview",
                    };
                    if (2..12).contains(&frame) {
                        assert!(
                            ui.memory(|m| m.has_focus(ui.scope_id().with(expected))),
                            "frame {frame} expected {expected}"
                        );
                    }
                });
                closed = modal.should_close() || action.close;
            });
            out.textures_delta.clear();
            if frame == 2 {
                stream_ui::assert_translucent_backdrop(&out, ctx.content_rect());
            }
            assert_eq!(closed, frame == 12);
            assert_eq!(action.pick, (frame == 7).then_some(0), "frame {frame}");
            assert_eq!(remember, frame >= 10);
        }
    }

    #[test]
    fn row_icon_plays_original_index_without_confirmation() {
        let ctx = egui::Context::default();
        let mut sel = SelectorUiState::default();
        let mut textures = valor_ui::LruTextureCache::default();
        let items = [row("Gift.S01E10.mkv", "a"), row("Gift.S01E02.mkv", "b")];
        let mut point = Pos2::ZERO;
        for frame in 0..5 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 720.))),
                ..Default::default()
            };
            if frame >= 3 {
                input.events = vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: frame == 3,
                        modifiers: Default::default(),
                    },
                ];
            }
            let mut action = Action::default();
            let mut out = ctx.run_ui(input, |ui| {
                stream_ui::contents(ui, true, |ui| {
                    action = show_with_tmdb(
                        ui,
                        &items,
                        1,
                        true,
                        true,
                        &HashMap::new(),
                        &mut true,
                        &mut sel,
                        &mut textures,
                        false,
                    );
                    point = pos2(
                        ui.min_rect().right() - 33.,
                        ui.min_rect().top() + 36. + 24. + 99. + 42. + ROW * 1.5,
                    );
                });
            });
            out.textures_delta.clear();
            assert_eq!(sel.chosen, Some(1));
            assert_eq!(action.pick, (frame == 4).then_some(0));
        }
    }

    #[test]
    fn zip_row_selects_and_primary_plays_the_selected_entry() {
        let ctx = egui::Context::default();
        let mut sel = SelectorUiState::default();
        let mut textures = valor_ui::LruTextureCache::default();
        let items = [row("Gift.S01E01.mkv", "a"), row("Gift.S01E02.mkv", "b")];
        let mut point = Pos2::ZERO;
        for frame in 0..10 {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(720., 600.))),
                ..Default::default()
            };
            if matches!(frame, 3 | 4 | 8 | 9) {
                input.events = vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed: frame == 3 || frame == 8,
                        modifiers: Default::default(),
                    },
                ];
            }
            let mut action = Action::default();
            let mut out = ctx.run_ui(input, |ui| {
                stream_ui::contents(ui, true, |ui| {
                    action = show_with_tmdb(
                        ui,
                        &items,
                        1,
                        true,
                        true,
                        &HashMap::new(),
                        &mut true,
                        &mut sel,
                        &mut textures,
                        false,
                    );
                });
            });
            out.textures_delta.clear();
            if frame == 2 || frame == 7 {
                let label = if frame == 2 { "Episode 2" } else { "Play episode 2" };
                point = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing {label}"));
            }
            assert_eq!(action.pick, (frame == 9).then_some(1));
        }
    }

    #[test]
    fn typo_suggestions_are_optional_and_respect_ids() {
        let titles = vec!["Ghost Soldier".into(), "Anatomy of a Fall".into()];
        assert_eq!(suggestion("Ghsot Solider", &titles).as_deref(), Some("Ghost Soldier"));
        assert_eq!(
            suggestion("Anatmy of a Fall", &titles).as_deref(),
            Some("Anatomy of a Fall")
        );
        for text in ["Ghost Soldier", "TMDB: 42", "1562642", ""] {
            assert_eq!(suggestion(text, &titles), None);
        }
    }
    #[test]
    fn lookup_failure_empty_result_and_stale_response_preserve_the_selection() {
        let mut sel = SelectorUiState {
            query: "Solider".into(),
            requested: "Solider".into(),
            active_match: Some(candidate(false)),
            ..Default::default()
        };
        for (reply, status) in [
            (None, "lookup failed"),
            (Some(vec![]), "No TMDB results"),
            (Some(vec![candidate(true)]), ""),
        ] {
            let (tx, rx) = std::sync::mpsc::channel();
            sel.pending = Some(rx);
            sel.status.clear();
            tx.send(reply).unwrap();
            sel.poll(false, None);
            assert!(sel.status.contains(status));
            assert_eq!(sel.query, "Solider");
            assert_eq!(sel.active_match.as_ref().unwrap().media_type, "movie");
        }
        assert_eq!(sel.correction.as_deref(), Some("Soldier"));
        let (tx, rx) = std::sync::mpsc::channel();
        sel.pending = Some(rx);
        sel.query = "42".into();
        tx.send(None).unwrap();
        sel.poll(false, None);
        assert!(sel.status.is_empty());
    }
    #[test]
    fn direct_match_survives_cleanup_before_playback_and_sync_details_win_over_filename() {
        let db = valor_core::db::Database::in_memory().unwrap();
        let mut state = ShellState::default();
        let fp = "https://example.org/other.mkv";
        let mut remote = super::super::item("Wrong.2025.mkv", 100, String::new());
        remote.fingerprint = fp.into();
        let (ov, _) = super::super::matched_item(&remote, 0, &candidate(false), None);
        db.save_tmdb_mapping(&[ov], 42).unwrap();
        db.prune_orphan_overrides();
        state.tmdb_overrides = db.get_all_metadata_overrides().unwrap();
        assert!(state.tmdb_overrides.contains_key(fp));
        state.media_telemetry = db.get_all_media_telemetry().unwrap();
        let mut sel = SelectorUiState::default();
        sel.prepare(&[row("Wrong.2025.mkv", fp)], &state, &HashMap::new());
        assert_eq!(sel.active_match.unwrap().title, "Ghost Soldier");
        state.tmdb_overrides.clear();
        state.tmdb_library_details.insert(
            fp.into(),
            valor_ui::shell_state::TmdbSeriesInfo {
                tmdb_id: 42,
                media_type: "movie".into(),
                name: "Synced title".into(),
                overview: "Synced details".into(),
                ..Default::default()
            },
        );
        let mut sel = SelectorUiState::default();
        sel.prepare(&[row("Wrong.2025.mkv", fp)], &state, &HashMap::new());
        let m = sel.active_match.unwrap();
        assert_eq!(
            (m.title.as_str(), m.overview.as_str()),
            ("Synced title", "Synced details")
        );
    }
    #[test]
    fn series_rematch_keeps_all_episode_numbers_positions_and_visible_states() {
        let db = valor_core::db::Database::in_memory().unwrap();
        let mut items = vec![];
        let mut overrides = vec![];
        for i in 0..3 {
            let name = format!("Original.S02E0{}.mkv", i + 3);
            let r = super::super::item(&name, 200, String::new());
            let (ov, media) = super::super::matched_item(&r, i, &candidate(true), None);
            assert_eq!(media.episode_number, Some(i as u32 + 3));
            assert_eq!(media.season_number, Some(2));
            if i < 2 {
                db.save_playback_position(&PlaybackPosition {
                    fingerprint: r.fingerprint.clone(),
                    position_secs: 1122.,
                    duration_secs: 2244.,
                    completed: i == 0,
                    updated_at: chrono::Utc::now(),
                })
                .unwrap();
            }
            items.push(row(&name, &r.fingerprint));
            overrides.push(ov);
        }
        let positions = db.get_all_playback_positions().unwrap();
        db.save_tmdb_mapping(&overrides, 11).unwrap();
        db.save_tmdb_mapping(&overrides, 42).unwrap();
        assert_eq!(db.get_all_playback_positions().unwrap(), positions);
        let mut state = ShellState::default();
        state.tmdb_overrides = db.get_all_metadata_overrides().unwrap();
        state.media_telemetry = db.get_all_media_telemetry().unwrap();
        assert!(items
            .iter()
            .all(|e| state.media_telemetry[&e.fingerprint].tmdb_id == Some(42)));
        let mut sel = SelectorUiState::default();
        sel.prepare(&items, &state, &positions);
        let ctx = egui::Context::default();
        let mut textures = valor_ui::LruTextureCache::default();
        for frame in 0..4 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 720.))),
                    time: Some(frame as f64 * 0.3),
                    ..Default::default()
                },
                |ui| {
                    stream_ui::dialog(egui::Id::unique("history_states")).show(ui.ctx(), |ui| {
                        show_with_tmdb(
                            ui,
                            &items,
                            1,
                            true,
                            true,
                            &positions,
                            &mut true,
                            &mut sel,
                            &mut textures,
                            false,
                        );
                    });
                },
            );
            out.textures_delta.clear();
            if frame == 3 {
                for label in [
                    "Ghost Soldier",
                    "TMDB ID 42",
                    "Change match",
                    "✓ Watched",
                    "Resume 18:42",
                    "Unplayed",
                ] {
                    assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label&&s.clip_rect.contains_rect(Rect::from_min_size(t.pos,t.galley.size())))),"{label}");
                }
                assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Rect(r) if r.fill==RED&&r.rect.height()==3.&&r.rect.width()>80.)));
            }
        }
    }
    #[test]
    fn title_and_id_results_select_only_on_click_and_return_to_the_same_preview() {
        for zip in [false, true] {
            let mut sel = SelectorUiState {
                query: if zip { "42" } else { "Ghost Soldier" }.into(),
                auto_searched: true,
                show_search: true,
                results: vec![candidate(zip)],
                ..Default::default()
            };
            let items = [row("Original.S01E01.mkv", "fp")];
            let ctx = egui::Context::default();
            let mut textures = valor_ui::LruTextureCache::default();
            let mut pos = Pos2::ZERO;
            for frame in 0..7 {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if (4..=5).contains(&frame) {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: frame == 4,
                        modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 720.))),
                        time: Some(frame as f64 * 0.3),
                        ..Default::default()
                    },
                    |ui| {
                        stream_ui::dialog(egui::Id::unique("match_test")).show(ui.ctx(), |ui| {
                            let action = show_with_tmdb(
                                ui,
                                &items,
                                1,
                                zip,
                                true,
                                &HashMap::new(),
                                &mut true,
                                &mut sel,
                                &mut textures,
                                true,
                            );
                            if let Some(m) = action.apply_tmdb {
                                assert_eq!(frame, 5);
                                sel.selected(m);
                            }
                        });
                    },
                );
                out.textures_delta.clear();
                if frame == 2 {
                    let label = if zip {
                        "Series   ·   TMDB ID 42"
                    } else {
                        "Movie   ·   TMDB ID 42"
                    };
                    pos = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos + vec2(6., 5.)),
                            _ => None,
                        })
                        .unwrap();
                    assert!(out.shapes.iter().any(
                        |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="An example synopsis")
                    ));
                }
                if frame == 6 {
                    assert!(!sel.show_search);
                    assert_eq!(sel.active_match.as_ref().unwrap().id, 42);
                    assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==if zip{"Play episode 1"}else{"Play movie"})));
                }
            }
        }
    }
}

use super::{identify, stream_ui, HashMap, PlaybackPosition};
use egui::{vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui};
use std::sync::mpsc::Receiver;
use valor_ui::ui_helpers::truncate_text_exact;

use egui::{pos2, Pos2};
use valor_ui::{
    media_pages::paint_tile_media_icons,
    motion::skeleton_rad,
    shell_state::ShellState,
};
use stream_ui::RED;
const LINK: Color32 = Color32::from_rgb(212, 216, 226);
const MUTED: Color32 = Color32::from_rgb(179, 179, 179);
const LINE: Color32 = Color32::from_gray(46);
const ROW: f32 = 60.;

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
        14.,
        Color32::from_gray(if close_resp.hovered() { 68 } else { 42 }),
    );
    let xs = Stroke::new(1.6, Color32::WHITE);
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
                    !results.iter().any(|hit| hit.id == *id && hit.media_type == *kind
                        && hit.title.eq_ignore_ascii_case(&query))
                });
            }
            tracing::debug!(elapsed_ms = started.elapsed().as_millis() as u64,
                count = results.len(), "Selector metadata ready");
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
            if let Some(key) = state
                .library_cache
                .source_key_by_fp
                .get(fp)
                .filter(|k| !k.is_empty())
            {
                let prev = by_key.entry(key).or_insert(pos);
                if pos.updated_at > prev.updated_at {
                    *prev = pos;
                }
            }
        }
        for item in items {
            let fp = &item.fingerprint;
            if let Some(pos) = state
                .library_cache
                .source_key_by_fp
                .get(fp)
                .and_then(|k| by_key.get(k))
            {
                if positions
                    .get(fp)
                    .is_none_or(|old| old.updated_at < pos.updated_at)
                {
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
            let show = series.and_then(|s| state.tmdb_info_for(s)).filter(|d| {
                id.or_else(|| details.map(|v| v.tmdb_id))
                    .is_none_or(|i| i == d.tmdb_id)
            });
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
                .or_else(|| {
                    info.filter(|d| !d.media_type.is_empty())
                        .map(|d| d.media_type == "tv")
                })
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
                let mut exact = list.iter().filter(|m| {
                    m.title.eq_ignore_ascii_case(&self.requested)
                        && (m.media_type == "tv") == tv
                        && year.is_none_or(|y| tv || m.year == y.to_string())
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
    let mut job =
        egui::text::LayoutJob::simple(value.to_owned(), FontId::proportional(12.5), MUTED, rect.width());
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
    body: Rect,
    compact: bool,
}
impl Preview {
    fn new(ui: &mut Ui, zip: bool, rows: usize) -> Self {
        let width = stream_ui::width(ui.ctx(), if zip { 640. } else { 540. });
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 12.;
        let compact = width < 455.;
        let h = (ui.ctx().content_rect().height() - 158.).clamp(
            196.,
            if zip {
                250. + ROW * rows.clamp(2, 4) as f32
            } else if compact {
                232.
            } else {
                304.
            },
        );
        let (header, _) = ui.allocate_exact_size(vec2(width, 30.), Sense::hover());
        let (body, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let divider = header.left_bottom() + vec2(0., 5.);
        ui.painter().line_segment([divider, divider + vec2(width, 0.)], Stroke::new(1., LINE));
        let max_poster = if zip {
            (h - 158.).clamp(108., 204.)
        } else {
            (h - 76.).min(228.)
        };
        let ph = max_poster.min(if compact { 156. } else { 228. });
        let poster = Rect::from_min_size(body.min, vec2(ph * 2. / 3., ph));
        let details = Rect::from_min_max(
            poster.right_top() + vec2(if compact { 14. } else { 24. }, 0.),
            pos2(body.right(), poster.bottom()),
        );
        let section = Rect::from_min_size(body.min + vec2(0., ph + 10.), vec2(width, 32.));
        let list = Rect::from_min_max(
            pos2(
                body.left(),
                if zip {
                    section.bottom()
                } else {
                    poster.bottom() + 18.
                },
            ),
            body.max,
        );
        Self {
            header,
            body,
            poster,
            details,
            section,
            list,
            compact,
        }
    }
    fn close(&self) -> Rect {
        Rect::from_center_size(self.header.right_center() - vec2(15., 0.), vec2(30., 30.))
    }
}
fn footer(ui: &mut Ui, remember: Option<&mut bool>, reduced: bool) {
    ui.separator();
    if let Some(remember) = remember {
        ui.visuals_mut().selection.bg_fill = stream_ui::RED;
        ui.checkbox(remember, "Remember links on this device");
    } else {
        let (r, _) = ui.allocate_exact_size(vec2(190., 16.), Sense::hover());
        skeleton_rad(ui, r, 2.0, reduced);
    }
}
/// Filename metadata is provisional. Only the verified ZIP directory can
/// supply playable entries, fingerprints and saved matches.
pub(super) struct ZipPreview {
    info: valor_library::parser::ParsedFilename,
    lookup: SelectorUiState,
}

impl ZipPreview {
    pub(super) fn from_link(input: &str) -> Option<Self> {
        let links = valor_player::remote_zip::split_links(input);
        let [link] = links.as_slice() else { return None };
        if !valor_player::remote_zip::url_hints_zip(link) {
            return None;
        }
        // Decode just the basename, never the signed path or query string.
        let mut path = url::Url::parse(link).ok()?;
        path.set_query(None);
        path.set_fragment(None);
        let leaf = path.path_segments()?.next_back()?;
        if !leaf.to_ascii_lowercase().ends_with(".zip") { return None; }
        let name = valor_player::display_name_from_url(path.as_str());
        let (media, extension) = name.rsplit_once('.')?;
        if !extension.eq_ignore_ascii_case("zip") { return None; }
        let info = identify(media);
        if info.episode.is_none() || info.title.trim().is_empty()
            || valor_player::is_generic_or_opaque_remote_title(&info.title) {
            return None;
        }
        Some(Self { info, lookup: SelectorUiState::default() })
    }

    pub(super) fn show(&mut self, ui: &mut Ui, reduced: bool, token: &str,
        textures: &mut valor_ui::LruTextureCache) -> bool {
        let lookup = &mut self.lookup;
        if !lookup.auto_searched && !token.trim().is_empty() {
            lookup.auto_searched = true;
            lookup.auto = true;
            lookup.query = self.info.title.clone();
            lookup.requested = lookup.query.clone();
            lookup.search(ui.ctx().clone(), token.to_owned(), lookup.query.clone());
        }
        lookup.poll(true, self.info.year);
        lookup.poll_artwork();
        loading_layout(ui, false, reduced, Some((self, textures)))
    }

    pub(super) fn reconcile(self, items: &[SelectorItem], target: &mut SelectorUiState) {
        let Some(first) = items.first() else { return };
        let actual = identify(&first.raw_name);
        if target.active_match.is_some() || !self.lookup.auto_searched
            || !actual.title.eq_ignore_ascii_case(&self.info.title)
            || actual.episode.is_none() || actual.year != self.info.year {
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
    loading_layout(ui, direct, reduced, None)
}

fn loading_layout(ui: &mut Ui, direct: bool, reduced: bool,
    preview: Option<(&ZipPreview, &mut valor_ui::LruTextureCache)>) -> bool {
    let layout = Preview::new(ui, !direct, 4);
    let block = |r, rad| skeleton_rad(ui, r, rad, reduced);
    if let Some((preview, textures)) = preview {
        let info = &preview.info;
        let matched = preview.lookup.active_match.as_ref();
        text(ui, layout.header.left_center(), "CHECKING ZIP", 14., MUTED, layout.header.width() - 40.);
        poster(ui, layout.poster, matched, None, textures, preview.lookup.pending.is_some(), reduced);
        let d = layout.details;
        text(ui, d.min + vec2(0., 14.), &info.title, if layout.compact { 17. } else { 22. }, Color32::WHITE, d.width());
        let mut episode = format!("S{:02}E{:02}", info.season.unwrap_or(1), info.episode.unwrap_or_default());
        if let Some(res) = &info.resolution {
            episode.push_str(&format!("  ·  {res}"));
        }
        text(ui, d.min + vec2(0., 40.), &episode, 13., MUTED, d.width());
        if let Some(m) = matched {
            text(ui, d.min + vec2(0., 62.), &facts(m), 14., RED, d.width());
            synopsis(ui, Rect::from_min_max(d.min + vec2(0., 80.), d.max), &m.overview);
        } else if preview.lookup.pending.is_some() {
            block(Rect::from_min_size(d.min + vec2(0., 58.), vec2(d.width() * 0.5, 12.)), 2.);
        }
    } else {
        block(
            Rect::from_min_size(layout.header.min + vec2(0., 6.), vec2(134., 16.)),
            2.0,
        );
        block(layout.poster, 4.0);
        for (i, factor) in [0.78, 0.42, 0.62].iter().enumerate() {
            let at = layout.details.min + vec2(0., 8. + i as f32 * 24.);
            block(
                Rect::from_min_size(
                    at,
                    vec2(layout.details.width() * factor, if i == 0 { 22. } else { 12. }),
                ),
                2.0,
            );
        }
        let pill_y = layout.details.min.y + 84.;
        if pill_y + 14. <= layout.details.bottom() {
            let mut px = layout.details.min.x;
            for pw in [42., 48., 44.] {
                if px + pw <= layout.details.right() {
                    block(Rect::from_min_size(pos2(px, pill_y), vec2(pw, 14.)), 2.0);
                    px += pw + 8.;
                }
            }
        }
    }
    if direct {
        block(
            Rect::from_min_size(
                layout.list.min,
                vec2(layout.list.width(), layout.list.height().min(50.)),
            ),
            4.0,
        );
    } else {
        block(
            Rect::from_min_size(layout.section.min + vec2(0., 8.), vec2(112., 14.)),
            2.0,
        );
        let mut row = Rect::from_min_size(
            layout.list.min + vec2(0., 6.),
            vec2(layout.list.width(), ROW - 12.),
        );
        while row.bottom() <= layout.list.bottom() {
            let mut left = row.left();
            if row.width() >= 430. {
                block(Rect::from_min_size(row.min, vec2(84., 48.)), 4.);
                left += 96.;
            }
            let width = row.right() - left;
            for (y, fraction) in [(8., 0.58), (28., 0.38)] {
                block(Rect::from_min_size(pos2(left, row.top() + y), vec2(width * fraction, 11.)), 2.);
            }
            block(Rect::from_center_size(row.right_center() - vec2(28., 0.), vec2(50., 12.)), 2.);
            row = row.translate(vec2(0., ROW));
        }
    }
    footer(ui, None, reduced);
    close_button(ui, layout.close(), "zip_skel_close", "Cancel (Esc)")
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
        valor_ui::design_tokens::paint_cover_image(ui, &tex, rect, CornerRadius::same(4));
    } else if loading || pending {
        skeleton_rad(ui, rect, 4.0, reduced);
    } else {
        ui.painter().rect_filled(rect, 4, Color32::from_rgb(0x18, 0x18, 0x1C));
        ui.painter()
            .rect_stroke(rect, 4, Stroke::new(1., LINE), egui::StrokeKind::Inside);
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
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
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
        ui.label(
            egui::RichText::new("Search by title or numeric TMDB ID, then select a result.").color(MUTED),
        );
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
        Some(p) if p.completed => ("✓ Played".into(), Color32::from_rgb(123, 214, 172)),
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
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(r.width() * frac, r.height())),
            2,
            RED,
        );
    }
}
#[allow(clippy::too_many_arguments)]
fn episode_row(
    ui: &Ui,
    textures: &mut valor_ui::LruTextureCache,
    reduced: bool,
    r: Rect,
    e: &SelectorItem,
    label: &str,
    detail: &str,
    pos: Option<&PlaybackPosition>,
    hover: bool,
) {
    let compact = r.width() < 430.;
    let icon = r.right_center() - vec2(if compact { 14. } else { 65. }, 0.);
    let sx = icon.x - if compact { 112. } else { 146. };

    if hover && e.supported {
        ui.painter()
            .rect_filled(r.shrink(1.), 4, Color32::from_rgb(0x22, 0x22, 0x26));
    }
    ui.painter()
        .line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1., LINE));
    let mut left = r.left_center() + vec2(5., 0.);
    if !compact {
        let thumb = Rect::from_min_size(r.min + vec2(4., 6.), vec2(84., 48.));
        let (frame, pending) = valor_ui::media_pages::tile_art(ui, textures, None, [e.fingerprint.as_str()]);
        if let Some(tex) = frame {
            valor_ui::design_tokens::paint_cover_image(ui, &tex, thumb, CornerRadius::same(4));
            left.x += 96.;
        } else if pending {
            skeleton_rad(ui, thumb, 4., reduced);
            left.x += 96.;
        }
    }
    let w = sx - left.x - 7.;
    text(
        ui,
        left - vec2(0., 9.),
        label,
        if compact { 13. } else { 15. },
        Color32::WHITE,
        w,
    );
    text(ui, left + vec2(0., 11.), detail, 12., MUTED, w);
    let (status, tint) = if e.supported {
        state_label(pos)
    } else {
        ("Unsupported".into(), MUTED)
    };
    text(
        ui,
        pos2(sx, r.center().y),
        &status,
        if compact { 11.5 } else { 13. },
        tint,
        icon.x - sx - 10.,
    );
    if e.supported {
        triangle(ui, icon, 6., RED);
        if !compact {
            text(ui, icon + vec2(13., 0.), "Play", 14., RED, 48.);
        }
        progress(
            ui,
            Rect::from_min_size(pos2(sx, r.bottom() - 9.), vec2(r.right() - sx - 8., 3.)),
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
    let layout = Preview::new(ui, is_zip, items.len());
    let h = layout.header;
    let close = layout.close();
    if sel.show_search {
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
        return action;
    }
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
    let kind = match (is_zip, tv) {
        (true, true) => "SERIES ZIP",
        (true, false) => "ZIP",
        (false, true) => "EPISODE",
        _ => "MOVIE",
    };
    text(
        ui,
        h.left_center(),
        "READY TO PLAY",
        if layout.compact { 14. } else { 17. },
        Color32::WHITE,
        h.width() - 40.,
    );
    if !layout.compact {
        let badge = if is_zip {
            format!("{kind}   ·   {count} {}", if tv { "EPISODES" } else { "FILES" })
        } else {
            kind.into()
        };
        ui.painter().text(
            close.left_center() - vec2(18., 0.),
            Align2::RIGHT_CENTER,
            badge,
            FontId::proportional(13.),
            MUTED,
        );
    }
    action.close = close_button(ui, close, "close_preview", "Close (Esc)");
    let loading = sel.pending.is_some() || action.search_tmdb.is_some();
    poster(ui, layout.poster, m, Some(&first.fingerprint), textures, loading, reduced);
    let d = layout.details;
    let tight = d.height() < 155.;
    let step = if tight { 19. } else { 24. };
    let top = d.min + vec2(0., if tight { 10. } else { 14. });
    let line = |n: f32, s: &str, size, color| text(ui, top + vec2(0., step * n), s, size, color, d.width());
    let title_rect = line(
        0.,
        title,
        if layout.compact || tight { 17. } else { 22. },
        Color32::WHITE,
    );
    ui.interact(title_rect, ui.scope_id().with("title"), Sense::hover())
        .on_hover_text(title);
    let mut year = m.map(facts).unwrap_or_default();
    if year.is_empty() {
        year = info.year.map(|y| y.to_string()).unwrap_or_else(|| if is_zip && m.is_none() { "Unmatched".into() } else { kind.into() });
    }
    line(1.1, &year, 14., RED);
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
        format!(
            "{count} {noun}  ·  ZIP{}",
            if parts > 1 {
                format!("  ·  {parts} parts")
            } else {
                String::new()
            }
        )
    } else if let Some(ep) = info.episode.filter(|_| tv) {
        format!("Season {}  ·  Episode {ep:02}", info.season.unwrap_or(1))
    } else if quality.is_empty() {
        "Direct stream".into()
    } else {
        quality
    };

    let is_4k = info.resolution.as_deref().is_some_and(|r| r.contains("4K") || r.contains("2160"))
        || first.detail.contains("2160")
        || first.detail.contains("4K");
    let is_hdr = first.raw_name.to_ascii_uppercase().contains("HDR") || first.detail.contains("HDR");
    let icons = paint_tile_media_icons(
        ui.painter(),
        pos2(d.right() - 2., top.y + step * 2.2 - 7.),
        is_4k,
        is_hdr,
        true,
    );
    text(ui, top + vec2(0., step * 2.2), &summary, 13., MUTED, (d.width() - icons - 8.).max(0.));
    let extra = if is_zip {
        m.filter(|m| m.id > 0)
            .map(|m| format!("TMDB ID {}", m.id))
            .unwrap_or_default()
    } else {
        first
            .detail
            .split(" · ")
            .find(|s| s.contains("GB"))
            .unwrap_or_default()
            .to_owned()
    };
    if !extra.is_empty() {
        line(3.2, &extra, 13., MUTED);
    }
    let y = if extra.is_empty() { 3.35 } else { 4.35 };
    let at = top + vec2(0., step * y);
    let edit = link(
        ui,
        at,
        if m.is_some() { "Change match" } else { "Find match" },
        d.width(),
    );
    let notes = Rect::from_min_max(at + vec2(0., 16.), d.max);
    if !sel.status.is_empty() {
        if notes.height() >= 16. {
            synopsis(ui, notes, &sel.status);
        } else {
            ui.interact(d, ui.scope_id().with("lookup_error"), Sense::hover())
                .on_hover_text(&sel.status);
        }
    } else if let Some(m) = m {
        synopsis(ui, notes, &m.overview);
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
        text(
            ui,
            section.left_center(),
            if tv { "EPISODES" } else { "FILES" },
            13.,
            Color32::WHITE,
            95.,
        );
        if !layout.compact {
            let hint = if count as f32 * ROW > layout.list.height() {
                "  ·  Scroll for more"
            } else {
                ""
            };
            text(
                ui,
                section.left_center() + vec2(105., 0.),
                &format!("{count} files{hint}"),
                12.,
                MUTED,
                section.width() - 205.,
            );
        }
        action.add_part = link(ui, section.right_center() - vec2(82., 0.), "+ Add part", 82.);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(layout.list));
        ui.spacing_mut().item_spacing.y = 0.;
        egui::ScrollArea::vertical()
            .id_salt("zip_videos")
            .max_height(layout.list.height())
            .min_scrolled_height(30.)
            .show_rows(ui, ROW, count, |ui, range| {
                for i in range {
                    let e = &items[i];
                    let parsed = identify(&e.raw_name);
                    let (s, n) = sel
                        .numbers
                        .get(&e.fingerprint)
                        .copied()
                        .unwrap_or((parsed.season.unwrap_or(1), parsed.episode.unwrap_or(i as u32 + 1)));
                    let title = if tv {
                        sel.episode_names
                            .get(&e.fingerprint)
                            .cloned()
                            .unwrap_or_else(|| format!("Episode {n}"))
                    } else {
                        e.display_name.clone()
                    };
                    let label = if tv {
                        format!("{:02}   {title}", i + 1)
                    } else if count == 1 {
                        "Play movie".into()
                    } else {
                        title
                    };
                    let detail = if tv {
                        format!("S{s:02}E{n:02}  ·  {}", e.detail)
                    } else {
                        e.detail.clone()
                    };
                    let (r, resp) = ui.allocate_exact_size(
                        vec2(layout.list.width() - 10., ROW),
                        if e.supported {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    episode_row(
                        ui,
                        textures,
                        reduced,
                        r,
                        e,
                        &label,
                        &detail,
                        sel.position(positions, &e.fingerprint),
                        resp.hovered() || resp.has_focus(),
                    );
                    let resp = resp.on_hover_text(&e.raw_name);
                    if e.supported && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        action.pick = Some(i);
                    }
                }
            });
    } else {
        let r = Rect::from_min_size(
            layout.list.min,
            vec2(layout.list.width(), layout.list.height().min(56.)),
        );
        let pos = sel.position(positions, &first.fingerprint);
        let verb = match pos {
            Some(p) if p.completed => "Replay",
            Some(p) if p.position_secs > 0. => "Resume",
            _ => "Play",
        };
        let mut label = format!("{verb} {}", if tv { "episode" } else { "movie" });
        if verb == "Resume" {
            label.push_str(&format!(
                "  ·  {}",
                state_label(pos).0.trim_start_matches("Resume ")
            ));
        }
        let resp = ui
            .interact(r, ui.scope_id().with("play_direct"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        p.rect_filled(
            r,
            4,
            if resp.hovered() {
                Color32::from_rgb(0xF4, 0x06, 0x12)
            } else {
                RED
            },
        );
        let g = p.layout_no_wrap(label, FontId::proportional(15.5), Color32::WHITE);
        let at = r.center() - g.size() * 0.5 + vec2(11., 0.);
        triangle(ui, pos2(at.x - 17., r.center().y), 6.5, Color32::WHITE);
        p.galley(at, g, Color32::WHITE);
        progress(
            ui,
            Rect::from_min_size(r.left_bottom() + vec2(12., -5.), vec2(r.width() - 24., 3.)),
            pos,
        );
        if resp.clicked() {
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
            ("Show.S02E03.mkv", ["01   Episode 3", "S02E03  ·  1.25 GB", "Find match"]),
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
                            egui::Shape::Rect(r)
                                if r.fill == Color32::from_rgb(0x1E, 0x1E, 0x1E)
                                    || r.fill == Color32::from_rgb(0x22, 0x22, 0x22) =>
                            {
                                Some(r.rect)
                            }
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
                    "READY TO PLAY",
                    "8 episodes  ·  ZIP",
                    "01   Episode 1",
                    "02   Episode 2",
                    "Remember links on this device",
                ] {
                    let rect = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                let rect = Rect::from_min_size(t.pos, t.galley.size());
                                assert!(
                                    screen.intersect(s.clip_rect).contains_rect(rect),
                                    "{label} {rect:?}"
                                );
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
    fn zip_preview_shows_episode_before_io_and_rejects_different_contents() {
        let link = "https://example.org/signed/Walking%20on%20Thin%20Ice%20S01E01%20Korean%201080p%20WEB-DL%20ESub%20[BollyFlix].mkv.zip?bytes=1401665304";
        let mut preview = ZipPreview::from_link(link).unwrap();
        assert_eq!(preview.info.title, "Walking on Thin Ice");
        assert_eq!(preview.info.episode, Some(1));
        assert!(ZipPreview::from_link("https://example.org/opaque.zip").is_none());
        assert!(ZipPreview::from_link(&format!("{link}\n{link}")).is_none());
        let ctx = egui::Context::default();
        let mut cache = valor_ui::LruTextureCache::new();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            preview.show(ui, true, "", &mut cache);
        });
        out.textures_delta.clear();
        let labels: Vec<_> = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()), _ => None,
        }).collect();
        assert!(labels.contains(&"Walking on Thin Ice"), "{labels:?}");
        assert!(labels.iter().any(|s| s.contains("S01E01")));
        assert!(!labels.contains(&"READY TO PLAY"));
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
    fn typo_suggestions_are_optional_and_respect_ids() {
        let titles = vec!["Ghost Soldier".into(), "Anatomy of a Fall".into()];
        assert_eq!(
            suggestion("Ghsot Solider", &titles).as_deref(),
            Some("Ghost Soldier")
        );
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
                    "✓ Played",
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
                    assert!(out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==if zip{"EPISODES"}else{"Play movie"})));
                }
            }
        }
    }
}

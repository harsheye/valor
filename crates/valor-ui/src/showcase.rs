use crate::{
    design_tokens::paint_cover_image, shell_state::ShellState, texture_cache::LruTextureCache,
};
use egui::*;
use valor_core::models::MediaItem;

pub(crate) fn art(
    ui: &Ui,
    state: &ShellState,
    cache: &mut LruTextureCache,
    fp: &str,
    key: Option<&str>,
    poster: bool,
) -> Option<TextureHandle> {
    let info = crate::title_art::info(state, fp, key);
    let wide = info.and_then(|i| i.backdrop_path.clone());
    let tall = info.and_then(|i| i.poster_path.clone());
    let local = crate::media_pages::thumbnail_path(fp);
    let paths = if poster {
        [tall, wide, local]
    } else {
        [wide, tall, local]
    };
    paths.into_iter().flatten().find_map(|p| {
        cache
            .get_or_request(ui.ctx(), &p.to_string_lossy(), Some(&p))
            .cloned()
    })
}

pub fn ambient(ui: &Ui, tex: Option<&TextureHandle>, home: bool) {
    let palette = tex
        .and_then(|t| {
            ui.ctx()
                .data(|d| d.get_temp::<crate::texture_cache::AmbientPalette>(Id::unique(("ambient", t.id()))))
        });
    let Some((slot, r)) = ui
        .ctx()
        .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(Id::unique("showcase_bg")))
    else {
        return;
    };
    let mut mesh = Mesh::default();
    for y in 0..=16 {
        for x in 0..=24 {
            let u = x as f32 / 24.;
            let v = y as f32 / 16.;
            let glow = if home {
                // Rich top ambient glow that settles smoothly into deep obsidian below (no muddy slab).
                0.40 * (1. - v).powi(3)
            } else {
                (0.58 - 0.16 * (u * std::f32::consts::PI).sin()) * (1. - v * v * 0.85)
            };
            let channel = |i: usize| {
                let c = match &palette {
                    Some(p) if home => p.mean[i] as f32,
                    Some(p) => {
                        let [tl, tr, bl, br] = p.corners;
                        let top = tl[i] + (tr[i] - tl[i]) * u;
                        let bottom = bl[i] + (br[i] - bl[i]) * u;
                        top + (bottom - top) * (v * 1.6).min(1.)
                    }
                    None => [118., 30., 69.][i],
                };
                (8. + (c - 8.) * glow) as u8
            };
            mesh.colored_vertex(
                r.min + vec2(u * r.width(), v * r.height()),
                Color32::from_rgb(channel(0), channel(1), channel(2)),
            );
            if x > 0 && y > 0 {
                let n = y * 25 + x;
                mesh.add_triangle(n - 26, n - 25, n);
                mesh.add_triangle(n - 26, n, n - 1);
            }
        }
    }
    ui.ctx()
        .layer_painter(ui.layer_id())
        .set(slot, Shape::mesh(mesh));
}
pub fn feature(
    ui: &mut Ui,
    state: &mut ShellState,
    cache: &mut LruTextureCache,
    Entry(item, key, title, start, _): Entry<'_>,
    home: bool,
    preview: Option<&mut dyn crate::hero_preview::HeroPreviewSource>,
) -> bool {
    let tex = art(ui, state, cache, &item.fingerprint, key, !home);
    ambient(ui, tex.as_ref(), home);
    let info = crate::title_art::info(state, &item.fingerprint, key);
    let available = ui.available_width();
    let r = if home {
        crate::hero_preview::billboard(ui, available)
    } else {
        ui.add_space(14.);
        ui.allocate_exact_size(vec2(available,(available*0.41).clamp(320.,570.)),Sense::hover()).0
    };
    let (w,h) = (r.width(),r.height());
    let cover = if home {
        r
    } else {
        Rect::from_min_size(r.min, vec2((h / 1.5).min(w * 0.34), h))
    };
    let response = ui
        .interact(cover, ui.scope_id().with("feature-play"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter()
        .rect_filled(cover, 22, Color32::from_rgb(24, 24, 24));
    if let Some(t) = &tex {
        paint_cover_image(ui, t, cover, CornerRadius::same(22));
    }
    let preview_path = std::path::Path::new(&item.file_path);
    let mut preview_control_clicked = false;
    let mut preview_visible = false;
    if let Some(source) = preview.filter(|_| home) {
        if let Some(shape) = source.preview(ui, cover, preview_path, start) {
            preview_visible = state.hero_preview_playing && source.ready_for(preview_path);
            ui.painter().add(shape);
        }
    }
    if home {
        crate::hero_preview::scrim(ui, r, 22., true, 162.);
        crate::hero_preview::scrim(ui, r, 22., false, 146.);
        ui.painter().rect_stroke(r, 22, egui::Stroke::new(1.5, Color32::from_black_alpha(155)), egui::StrokeKind::Inside);
    }
    let x = if home {
        r.left() + 28.
    } else {
        cover.right() + 24.
    };
    let width = if home {
        (w * 0.53).max(245.).min(w - 44.)
    } else {
        r.right() - x - 12.
    };
    let category = crate::view_models::classify_media_item_with_overrides(item, &state.tmdb_overrides);
    let mut meta = vec![match category {
        _ if key.is_some() => "Series",
        crate::view_models::MediaCategory::Series => "Series",
        crate::view_models::MediaCategory::Movie => "Movie",
        crate::view_models::MediaCategory::OtherMedia => "Video",
    }.to_string()];
    if let Some(i) = info {
        meta.push(i.release_year.clone());
        meta.extend(i.genres.iter().take(2).cloned());
        if i.total_seasons > 0 && key.is_some() {
            meta.push(format!(
                "{} season{}",
                i.total_seasons,
                if i.total_seasons == 1 { "" } else { "s" }
            ));
        }
        if let Some(v) = state.display_rating(i) {
            meta.push(format!("★ {v:.1}"));
        }
    }
    if item.duration > 0. {
        meta.push(crate::view_models::format_duration_compact(item.duration));
    }
    let mut y = r.bottom() - 44.;
    let play = Rect::from_center_size(pos2(x + 57., y), vec2(114., 40.));
    let transition = ui.ctx().animate_bool_with_time(response.id.with(("preview", &item.fingerprint)),
        preview_visible, if state.settings_reduce_motion { 0. } else { 0.32 });
    let play_clicked = if transition < 0.99 {
        let play_button = ui.interact(play, ui.scope_id().with("play-pill"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hover = ui.ctx().animate_bool_with_time(play_button.id.with("hover"), play_button.hovered(),
            if state.settings_reduce_motion { 0. } else { 0.09 });
        let mut button_painter = ui.painter().clone();
        button_painter.set_opacity(1. - transition);
        let inset = if play_button.is_pointer_button_down_on() { -1.5 } else { hover * 2. };
        button_painter.rect_filled(play.expand(inset), 20, Color32::from_gray((255. - 24. * hover) as u8));
        crate::icons::paint_asset(&button_painter, Rect::from_center_size(
            play.center() - vec2(if start > 0. { 34. } else { 22. }, 0.), Vec2::splat(18.)), "play", Color32::BLACK);
        button_painter.text(
            play.center() + vec2(11., 0.),
            Align2::CENTER_CENTER,
            if start > 0. { "Resume" } else { "Play" },
            FontId::proportional(16.),
            Color32::BLACK,
        );
        play_button.clicked()
    } else { false };
    y -= 38. - transition * 58.;
    let mut line = |s: String, size: f32, rows: usize| {
        if s.is_empty() {
            return;
        }
        let mut j = text::LayoutJob::simple(s, FontId::proportional(size), Color32::WHITE, width);
        j.wrap.max_rows = rows;
        let g = ui.painter().layout_job(j);
        let opacity = if rows > 1 { 1. - transition } else { 1. };
        y -= (g.size().y + 12.) * opacity;
        let mut text = ui.painter().clone();
        text.set_opacity(opacity);
        text.galley(pos2(x, y + 12.), g, Color32::WHITE);
    };
    if let Some(i) = info {
        line(i.overview.clone(), 16., if home { 3 } else { 5 });
        if !home && !i.directors.is_empty() {
            line(format!("Directed by {}", i.directors.join(", ")), 14., 1);
        }
    }
    line(
        meta.into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("   ·   "),
        14.,
        1,
    );
    if let Some(t) = crate::title_art::logo(ui.ctx(), state, cache, info) {
        let size = t.size_vec2();
        let scale = (width / size.x).min(((y - r.top() - 8.).clamp(28., 125.)) / size.y);
        ui.painter().image(
            t.id(),
            Rect::from_min_size(pos2(x, y - size.y * scale), size * scale),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        line(title.to_owned(), (width / 11.).clamp(24., 52.), 1);
    }
    if home && !item.is_missing {
        let (icon,label) = if state.hero_preview_muted {
            ("speaker-simple-slash","Unmute preview")
        } else { ("speaker-simple-high","Mute preview") };
        let center = pos2(r.right()-44.,r.top()+38.);
        let hit = Rect::from_center_size(center,vec2(40.,40.));
        let button = ui.interact(hit,response.id.with("mute"),Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label);
        ui.painter().circle_filled(center,18.,Color32::from_black_alpha(112));
        crate::icons::paint_asset(ui.painter(),hit.shrink(9.),icon,Color32::WHITE);
        if button.clicked() {
            preview_control_clicked=true;
            state.hero_preview_muted = !state.hero_preview_muted;
        }
    }
    let play = !preview_control_clicked && (response.clicked() || play_clicked);
    if play { crate::motion::origin(ui.ctx(), cover, tex.as_ref()); }
    play
}

pub fn lane_range(
    ui: &mut Ui,
    id: Id,
    count: usize,
    cols: usize,
    h: f32,
) -> std::ops::Range<usize> {
    let max = count.saturating_sub(cols);
    let mut start = ui
        .ctx()
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(max);
    let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
    if ui.rect_contains_pointer(row) && max > 0 {
        for right in [false, true] {
            if (right && start == max) || (!right && start == 0) {
                continue;
            }
            let x = if right {
                row.right() - 22.
            } else {
                row.left() + 22.
            };
            let center = pos2(x, row.center().y);
            let rect = Rect::from_center_size(center, vec2(38., 38.));
            ui.interact(rect, id.with(("lane_arrow",right)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let painter = ui.ctx().layer_painter(LayerId::new(Order::Foreground, id));
            painter.circle_filled(center,19.,Color32::from_black_alpha(197));
            painter.circle_stroke(center,18.5,Stroke::new(1.,Color32::from_white_alpha(68)));
            crate::icons::paint_asset(
                &painter, Rect::from_center_size(center, vec2(20., 20.)),
                if right { "caret-right" } else { "caret-left" }, Color32::WHITE,
            );
            if ui.rect_contains_pointer(rect) {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::unique("nf_arrow"), true));
                if ui.input(|i| i.pointer.primary_clicked()) {
                    start = if right {
                        (start + cols).min(max)
                    } else {
                        start.saturating_sub(cols)
                    };
                    ui.ctx().request_repaint();
                }
            }
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, start));
    start..(start + cols).min(count)
}

pub struct Entry<'a>(
    pub &'a MediaItem,
    pub Option<&'a str>,
    pub &'a str,
    pub f64,
    pub f64,
);
impl<'a> Entry<'a> {
    pub fn new(item: &'a MediaItem, key: Option<&'a str>, title: &'a str, start: f64) -> Self {
        Self(item, key, title, start, item.duration)
    }
}

fn arrival<'a>(state: &'a ShellState, item: &'a MediaItem, key: Option<&str>) -> Option<&'a MediaItem> {
    if state.discovered_media.is_empty() { return None; }
    let episodes = key.and_then(|k| state.library_cache.series_index.get(k))
        .and_then(|&i| state.library_cache.series.get(i))
        .map_or(std::slice::from_ref(item), |series| series.episodes.as_slice());
    episodes.iter().filter(|e| !e.is_missing && e.episode_number.is_some()
        && state.discovered_media.contains(&e.fingerprint))
        .min_by_key(|e| (e.season_number.unwrap_or(1), e.episode_number))
}

fn episode_badge(p: &Painter, r: Rect, ep: &MediaItem) -> Rect {
    let scale = (r.width()/318.).min(1.15);
    let red = Color32::from_rgb(229,9,20);
    let half = vec2(104.,27.)*scale;
    let split = r.center_bottom()-vec2(0.,half.y);
    let left = Rect::from_min_size(split-vec2(half.x,0.),half);
    let right = Rect::from_min_size(split,half);
    p.rect_filled(left,CornerRadius{nw:4,..Default::default()},red);
    p.rect_filled(right,CornerRadius{ne:4,..Default::default()},Color32::WHITE);
    let font = FontId::proportional(14.*scale);
    p.text(left.center(),Align2::CENTER_CENTER,"New Episode",font.clone(),Color32::WHITE);
    p.text(right.center(),Align2::CENTER_CENTER,"Watch Now",font,Color32::BLACK);
    let tag = Rect::from_min_size(r.min,vec2(78.,25.)*scale);
    p.rect_filled(tag,CornerRadius{nw:10,se:5,..Default::default()},red);
    p.text(tag.center(),Align2::CENTER_CENTER,format!("S{:02} E{:02}",ep.season_number.unwrap_or(1),
        ep.episode_number.unwrap_or_default()),FontId::proportional(14.*scale),Color32::WHITE);
    left.union(right)
}

pub fn lane(
    ui: &mut Ui,
    state: &mut ShellState,
    cache: &mut LruTextureCache,
    action: &mut crate::shell::ShellAction,
    name: &str,
    entries: &[Entry<'_>],
) {
    let stride = 226.;
    let cols = (((ui.available_width() + 16.) / stride).floor() as usize).max(1);
    let w = ((ui.available_width() + 16.) / cols as f32 - 16.).min(380.);
    let h = w * 0.5625;
    let id = ui.scope_id().with(("lane", name));
    let range = lane_range(ui, id, entries.len(), cols, h);
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), h + 18.));
    for (col, index) in range.enumerate() {
        let Entry(m, key, title, start, dur) = entries[index];
        let start = if start > 0. && !state.network_tiles.contains_key(&m.fingerprint) && crate::video_grid::local_clip(m, state) { 0. } else { start };
        let r = Rect::from_min_size(row.min + vec2(col as f32 * (w + 16.), 0.), vec2(w, h));
        let resp = ui
            .interact(r, id.with(("lane_tile",index)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if !m.is_missing {
            crate::media_pages::attach_media_context_menu(
                &resp, &m.file_path, &m.fingerprint, &mut state.selected_media_info, action,
            );
        }
        let clicked = resume(ui, state, cache, Entry(m, key, title, start, dur), r, &resp, action);
        if clicked && !ui
            .ctx()
            .data(|d| d.get_temp::<bool>(Id::unique("nf_arrow")).unwrap_or(false))
        {
            if key.is_some() && !m.is_missing && crate::view_models::needs_episode_mapping(m) {
                *action = crate::shell::ShellAction::MapEpisode(m.fingerprint.clone());
                continue;
            }
            if m.is_missing {
                if let Some(key) = key {
                    state.selected_series = Some(key.to_owned());
                    state.selected_series_season = m.season_number;
                }
                continue;
            }
            *action = crate::shell::ShellAction::PlayMediaFromMiniBar {
                path: m.file_path.clone().into(),
                start_secs: start,
                audio_only: false,
            };
        }
    }
}

pub fn resume(
    ui: &mut Ui,
    state: &ShellState,
    cache: &mut LruTextureCache,
    Entry(item, key, title, start, duration): Entry<'_>,
    r: Rect,
    response: &Response,
    action: &mut crate::shell::ShellAction,
) -> bool {
    if !ui.is_rect_visible(r) { return false; }
    if !item.is_missing && (key.is_none() || !crate::view_models::needs_episode_mapping(item)) && candidate(ui, response) {
        let mut current = item.clone();
        current.duration = duration;
        tile(ui, state, Entry::new(&current, key, title, start), r, response);
        // The preview owns the artwork, badge, clicks and progress until it closes.
        if ui.ctx().data(|d| d.get_temp::<Tile>(Id::unique("nf_active"))
            .is_some_and(|active| active.id == response.id)) {
            return false;
        }
    }
    let new = arrival(state, item, key);
    let tex = art(ui, state, cache, &item.fingerprint, key, false);
    let info = crate::title_art::info(state, &item.fingerprint, key);
    let logo = crate::title_art::logo(ui.ctx(), state, cache, info);
    let draw = |ui: &Ui, r: Rect, tex: Option<&TextureHandle>| {
        ui.painter().rect_filled(r, 12, Color32::from_gray(32));
        if let Some(t) = tex {
            paint_cover_image(ui, t, r, CornerRadius::same(12));
        }
        if tex.is_none() && cache.pending() {
            crate::motion::skeleton(ui, r, state.settings_reduce_motion);
        }
        crate::title_art::paint(ui.painter(), r, tex, logo.as_ref(), title, if new.is_some() {r.height()*0.18} else {0.});
    };
    let hover = ui.ctx().animate_bool_with_time(response.id.with("lift"), response.hovered(),
        if state.settings_reduce_motion { 0. } else { 0.09 });
    let visual = crate::motion::reveal(ui, r.expand(3. * hover));
    draw(ui, visual, tex.as_ref());
    if item.is_missing {
        ui.painter().rect_filled(visual, 12, Color32::from_black_alpha(140));
        ui.painter().text(visual.center(), Align2::CENTER_CENTER, "Unavailable",
            FontId::proportional(15.), Color32::WHITE);
        return response.clicked();
    }
    if response.clicked() {
        crate::motion::origin(ui.ctx(), visual, tex.as_ref());
    }
    if let Some(ep) = new {
        let target = episode_badge(ui.painter(), visual, ep);
        if response.clicked() && response.interact_pointer_pos().is_some_and(|pos| target.contains(pos)) {
            *action = crate::shell::ShellAction::PlayMedia(ep.file_path.clone().into());
            return false;
        }
    }
    let track = |ui: &Ui, p: Pos2, w: f32| {
        ui.painter()
            .hline(p.x..=p.x + w, p.y, Stroke::new(3., Color32::LIGHT_GRAY));
        ui.painter().hline(
            p.x..=p.x + w * (start / duration.max(1.)).clamp(0., 1.) as f32,
            p.y,
            Stroke::new(3., Color32::from_rgb(232, 20, 32)),
        );
    };
    if start > 0. && !crate::video_grid::local_clip(item, state) {
        track(
            ui,
            r.left_bottom() + vec2(r.width() * 0.2, 6.),
            r.width() * 0.6,
        );
    }
    response.clicked()
}

#[derive(Clone)]
struct Tile {
    id: Id,
    item: MediaItem,
    key: Option<String>,
    title: String,
    r: Rect,
    bounds: Rect,
    start: f64,
    clip_rows: Option<Vec<String>>,
}

impl Tile {
    fn footer_height(&self) -> f32 {
        self.clip_rows.as_ref().map_or(if self.key.is_some() || self.start > 0. { 146. } else { 115. }, |rows| 86. + 18. * rows.len() as f32)
    }
}

fn clip_rows(item: &MediaItem, state: &ShellState) -> Vec<String> {
    let path = std::path::Path::new(&item.file_path);
    let metadata = state.video_metadata.read();
    let info = metadata.get(&item.file_path);
    let mut rows = Vec::with_capacity(3);
    if let Some(date) = info.and_then(|m| m.recorded) {
        rows.push(format!("Recorded  {}", date.format("%d %b %Y · %H:%M")));
    } else {
        // Forwarded videos often have a dated filename but no recording tags.
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let digits = stem.split(|c: char| !c.is_ascii_digit()).find(|s| s.len() == 8);
        if let Some(date) = digits.and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y%m%d").ok()) {
            rows.push(format!("{} · From filename", date.format("%d %b %Y")));
        }
        if let Some(date) = info.and_then(|m| m.modified) {
            rows.push(format!("Modified  {}", date.format("%d %b %Y · %H:%M")));
        }
    }
    if let Some(location) = info.and_then(|m| m.location.as_deref()) {
        rows.push(format!("Near  {location}"));
    } else if let Some(folder) = path.parent().and_then(|p| p.file_name()) {
        rows.push(format!("Folder  {}", folder.to_string_lossy()));
    }
    rows
}

pub fn candidate(ui: &Ui, response: &Response) -> bool {
    response.hovered()
        || ui.rect_contains_pointer(response.rect)
        || ui.ctx().data(|d| {
            d.get_temp::<Tile>(Id::unique("nf_active"))
                .is_some_and(|v| v.id == response.id)
        })
}
pub fn tile(
    ui: &Ui,
    state: &ShellState,
    Entry(item, key, title, start, _): Entry<'_>,
    r: Rect,
    response: &Response,
) {
    if !state.settings.skin_id.eq_ignore_ascii_case("netflix")
        || !ui.is_rect_visible(r)
        || state.active_popup.is_some()
        || egui::Popup::is_any_open(ui.ctx())
        || response.secondary_clicked()
    {
        return;
    }
    let id = response.id;
    let bounds = ui.clip_rect().intersect(ui.ctx().content_rect());
    let hovered = response.hovered() || ui.rect_contains_pointer(r);
    let clip = key.is_none() && crate::video_grid::local_clip(item, state);
    ui.ctx().data_mut(|d| {
        let active = Id::unique("nf_active");
        if hovered || d.get_temp::<Tile>(active).is_some_and(|v| v.id == id) {
            let tile = Tile {
                id,
                item: item.clone(),
                key: key.map(str::to_owned),
                title: title.into(),
                r,
                bounds,
                start: if clip { 0. } else { start },
                clip_rows: clip.then(|| clip_rows(item, state)),
            };
            if hovered {
                d.insert_temp(Id::unique("nf_target"), tile.clone());
            }
            if d.get_temp::<Tile>(active).is_some_and(|v| v.id == id) {
                d.insert_temp(active, tile);
            }
        }
    });
}

fn expanded(tile: &Tile, screen: Rect) -> Rect {
    let r = tile.r;
    let bounds = tile.bounds.intersect(screen);
    let w = (r.width() * 1.52)
        .clamp(310., 460.)
        .max(r.width())
        .min(bounds.width());
    let size = vec2(
        w,
        (w * 0.5625 + tile.footer_height())
            .max(r.height())
            .min(bounds.height().max(1.)),
    );
    let left = if r.left() - bounds.left() < 36. {
        r.left()
    } else if bounds.right() - r.right() < 36. {
        r.right() - w
    } else {
        r.center().x - w / 2.
    };
    Rect::from_min_size(
        pos2(
            left.clamp(bounds.left(), (bounds.right() - w).max(bounds.left())),
            if r.top() - bounds.top() < 36. {
                r.top()
            } else if bounds.bottom() - r.bottom() < 36. {
                r.bottom() - size.y
            } else {
                r.center().y - size.y / 2.
            }
            .clamp(bounds.top(), (bounds.bottom() - size.y).max(bounds.top())),
        ),
        size,
    )
}

pub fn dismiss_preview(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove::<Tile>(Id::unique("nf_active"));
        d.remove::<Tile>(Id::unique("nf_target"));
        d.remove::<(Id, f64)>(Id::unique("nf_hover_dwell"));
    });
}

pub fn previews(
    ui: &mut Ui,
    state: &mut ShellState,
    cache: &mut LruTextureCache,
    action: &mut crate::shell::ShellAction,
) {
    let active = Id::unique("nf_active");
    let (previous, target) = ui.ctx().data_mut(|d| {
        let key = Id::unique("nf_target");
        let target = d.get_temp::<Tile>(key);
        d.remove::<Tile>(key);
        (d.get_temp::<Tile>(active), target)
    });
    let arrow = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(Id::unique("nf_arrow")).unwrap_or(false));
    if arrow {
        *action = crate::shell::ShellAction::None;
    }
    if arrow
        || !state.settings.skin_id.eq_ignore_ascii_case("netflix")
        || state.in_settings()
        || state.active_popup.is_some()
        || egui::Popup::is_any_open(ui.ctx())
    {
        dismiss_preview(ui.ctx());
        return;
    }
    let dwell_id = Id::unique("nf_hover_dwell");
    let now = ui.input(|i| i.time);
    let ready = if let Some(next) = target.as_ref() {
        let since = ui.ctx().data_mut(|d| {
            let (old, since) = d.get_temp::<(Id, f64)>(dwell_id).unwrap_or((next.id, now));
            let since = if old == next.id { since } else { now };
            d.insert_temp(dwell_id, (next.id, since));
            since
        });
        let delay = 0.36;
        if now - since < delay { ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(delay - (now - since))); }
        now - since >= delay && !ui.input(|i| i.pointer.any_down())
    } else {
        ui.ctx().data_mut(|d| d.remove::<(Id, f64)>(dwell_id));
        false
    };
    let screen = ui.ctx().content_rect();
    let switching = ready && previous.as_ref().zip(target.as_ref()).is_some_and(|(old, next)|
        old.id != next.id && !ui.input(|i| i.pointer.hover_pos().is_some_and(|p| expanded(old, screen).contains(p))));
    let previous = previous.filter(|_| !switching);
    let Some(tile) = previous.as_ref().or_else(|| target.as_ref().filter(|_| ready)) else {
        return;
    };
    let end = expanded(tile, ui.ctx().content_rect().shrink(6.));
    let over = ui.input(|i| i.pointer.hover_pos().is_some_and(|p| end.contains(p)));
    // Once the tile has expanded, the expanded panel IS the tile:
    // staying anywhere inside it (or back over the original tile)
    // keeps it open. The old logic keyed `want` off `target` — the
    // tile registered under the *small* rect — so moving into the
    // expanded area (where no tile registers hover) set target=None
    // and fired the close animation.
    let within = over || target.as_ref().is_some_and(|next| next.id == tile.id);
    let want = within;
    let now = ui.input(|i| i.time);
    let timer = active.with("time");
    let (since, from, opening) = ui
        .ctx()
        .data(|d| d.get_temp::<(f64, f32, bool)>(timer))
        .filter(|_| previous.is_some())
        .unwrap_or((now, 0., true));
    let duration = if opening { 0.26 } else { 0.18 };
    let phase = ((now - since) / duration).clamp(0., 1.) as f32;
    let mut t = egui::lerp(
        from..=if opening { 1. } else { 0. },
        1. - (1. - phase).powi(3),
    );
    if state.settings_reduce_motion {
        t = if want { 1. } else { 0. };
    }
    if !want && t <= 0. {
        ui.ctx().data_mut(|d| d.remove::<Tile>(active));
        ui.ctx().request_repaint();
        // Draw the collapsed image for this last frame before the row takes over.
    } else {
        ui.ctx().data_mut(|d| {
            d.insert_temp(active, tile.clone());
            if previous.is_none() || opening != want {
                d.insert_temp(timer, (now, t, want));
            }
        });
    }
    if t < 1. || !want {
        ui.ctx().request_repaint();
    }
    let Tile {
        id,
        item,
        key,
        title,
        r,
        start,
        ..
    } = tile;
    let (r, id, start, key, title) = (*r, *id, *start, key.as_deref(), title.as_str());
    let duration = item.duration.max(start);
    let (pos, size, w) = (end.min, end.size(), end.width());
    let episode_card = key.is_some() && state.selected_series.as_deref() == key;
    let info = crate::title_art::info(state, &item.fingerprint, key);
    let episode = info.and_then(|i| {
        i.episode_details
            .get(&(item.season_number?, item.episode_number?))
    });
    let still = if episode_card { crate::media_pages::still(ui, episode.and_then(|d| d.still_path.as_deref()))
        .or_else(|| crate::media_pages::thumbnail_path(&item.fingerprint))
        .and_then(|p| {
            cache
                .get_or_request(ui.ctx(), &p.to_string_lossy(), Some(&p))
                .cloned()
        })
    } else {
        art(ui, state, cache, &item.fingerprint, key, false)
    };
    let panel = Rect::from_min_size(r.min + (pos - r.min) * t, r.size() + (size - r.size()) * t)
        .intersect(tile.bounds);
    if !panel.is_positive() {
        return;
    }
    let mut popup = ui.new_child(UiBuilder::new().max_rect(panel).id_salt(("preview_panel",id)));
    if !want { popup.disable(); }
    popup.set_clip_rect(panel);
    // Swallow clicks on empty preview card surface (and open details for movies/series)
    // so they never pass through to cards underneath.
    let bg_shield = popup
        .interact(panel, id.with("panel_bg"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let image = Rect::from_min_size(
        panel.min,
        vec2(panel.width(), (panel.height() - tile.footer_height() * t).max(1.)),
    );
    let hit = popup
        .interact(image, id.with("panel"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let layer = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, id));
    let shadow = egui::Shadow {
        offset: [0, 8], blur: 28, spread: 3,
        color: Color32::from_black_alpha((185. * t) as u8),
    };
    layer.add(shadow.as_shape(panel, CornerRadius::same(10)));
    let mut painter = layer.with_clip_rect(panel);
    painter.rect_filled(panel, 10, Color32::from_gray(24));
    if let Some(tex) = &still {
        let shape = epaint::RectShape::filled(
            image,
            CornerRadius {
                nw: 12,
                ne: 12,
                sw: 0,
                se: 0,
            },
            Color32::WHITE,
        );
        let aspect = tex.size_vec2().x / tex.size_vec2().y;
        let ratio = image.aspect_ratio().max(0.001) / aspect;
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(ratio.min(1.), ratio.recip().min(1.)));
        painter.add(shape.with_texture(tex.id(), uv));
    }
    let new = if episode_card { None } else { arrival(state, item, key) };
    if !episode_card {
        let logo = crate::title_art::logo(ui.ctx(), state, cache, info);
        crate::title_art::paint(&painter, image, still.as_ref(), logo.as_ref(), "", if new.is_some() {image.height()*0.18} else {0.});
    }
    if let Some(ep) = new {
        let badge = episode_badge(&painter,image,ep);
        if want && hit.clicked() && hit.interact_pointer_pos().is_some_and(|pos|badge.contains(pos)) {
            crate::motion::origin(ui.ctx(), image, still.as_ref());
            *action = crate::shell::ShellAction::PlayMedia(ep.file_path.clone().into());
            return;
        }
    }
    // Keep the artwork in place as the controls fade in under it.
    let reveal = ((t - 0.48) / 0.52).clamp(0., 1.);
    if reveal <= 0. { return; }
    painter.set_opacity(reveal);
    if reveal < 0.65 { popup.disable(); }
    let p = image.left_bottom() + vec2(16., 14. + 7. * (1. - reveal));
    let f = FontId::proportional(16.);
    let label = match (item.season_number, item.episode_number) {
        (Some(s), Some(e)) => format!(
            "S{s}:E{e}   {}",
            episode.map(|d| d.title.as_str()).filter(|t| !t.is_empty()).unwrap_or(&item.title)
        ),
        _ => title.to_owned(),
    };
    let mut play = false;
    for n in 0..4 {
        let center = p + vec2(17. + 43. * n as f32, 15.);
        let b = popup.interact(
            Rect::from_center_size(center, vec2(36., 36.)),
            id.with(("preview_button",n)),
            Sense::click(),
        );
        let highlight = ui.ctx().animate_bool_with_time(b.id.with("highlight"), b.hovered(),
            if state.settings_reduce_motion { 0. } else { 0.085 });
        let radius = if b.is_pointer_button_down_on() { 14.5 } else { 16. + 1.5 * highlight };
        painter.circle_filled(
            center,
            radius,
            if n == 0 {
                Color32::WHITE
            } else {
                Color32::from_gray((40. + 45. * highlight) as u8)
            },
        );
        painter.circle_stroke(center, radius, Stroke::new(1., Color32::GRAY));
        let saved = state.favourites.contains(&item.fingerprint);
        let icon = match n {
            0 => "play",
            1 if state.playlists.iter().any(|pl| pl.item_ids.iter().any(|v| v == &item.id || v == &item.file_path || v == &item.fingerprint)) => "check",
            1 if b.hovered() => "folder-plus",
            1 => "plus",
            3 if state.active_queue_paths.iter().any(|v| v == std::path::Path::new(&item.file_path)) => "check",
            3 if b.hovered() => "plus",
            3 => "queue",
            _ => crate::icons::love_icon(saved, b.hovered(), b.is_pointer_button_down_on()),
        };
        let tint = if n == 0 { Color32::BLACK } else if n == 2 && saved { Color32::LIGHT_RED } else { Color32::WHITE };
        crate::icons::paint_asset(&painter, Rect::from_center_size(center, vec2(19., 19.)), icon, tint);
        let b = b.on_hover_cursor(egui::CursorIcon::PointingHand);
        if b.clicked() {
            match n {
                0 => play = true,
                1 => {
                    *action =
                        crate::shell::ShellAction::OpenAddToPlaylistModal(item.file_path.clone())
                }
                3 => *action = crate::shell::ShellAction::EnqueueMedia(vec![item.file_path.clone().into()]),
                _ => *action = crate::shell::ShellAction::ToggleFavourite(item.fingerprint.clone()),
            }
        }
    }
    let movie = key.is_none()
        && state
            .library_cache
            .movies
            .iter()
            .any(|m| m.primary_fingerprint == item.fingerprint);
    if (key.is_some() && !episode_card) || movie {
        // Icon-only affordance: a round button carrying a downward chevron
        // (⌄) instead of a "More details" pill — it reads as "expand this
        // tile" without spending horizontal space on a text label.
        let details = Rect::from_center_size(
            pos2(panel.right() - 33., p.y + 17.),
            vec2(34., 34.),
        );
        let button = popup
            .interact(details, id.with("details"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("More details");
        painter.circle_filled(
            details.center(),
            17.,
            Color32::from_gray(if button.hovered() { 85 } else { 47 }),
        );
        painter.circle_stroke(details.center(), 17., Stroke::new(1., Color32::GRAY));
        crate::icons::paint_asset(
            &painter, Rect::from_center_size(details.center(), vec2(21., 21.)),
            "caret-down", Color32::WHITE,
        );
        if button.clicked() || bg_shield.clicked() {
            state.selected_folder = None;
            state.selected_nav = crate::shell_state::NavItem::Library;
            state.library_subview = crate::shell_state::LibrarySubView::Category;
            state.selected_series = key.map(str::to_owned);
            state.selected_series_season = item.season_number;
            state.library_tab = if movie {
                crate::view_models::LibraryTab::Movies
            } else {
                crate::view_models::LibraryTab::Series
            };
            state.library_tab_user_picked = true;
            ui.ctx().data_mut(|d| {
                d.insert_temp(Id::unique("valor_this_pc_main_view"), false);
                d.remove::<Tile>(active);
                if movie {
                    d.insert_temp(Id::unique("library_movie"), item.fingerprint.clone());
                }
            });
            *action = crate::shell::ShellAction::None;
            return;
        }
    }
    if let Some(rows) = &tile.clip_rows {
        painter.text(p + vec2(0., 40.), Align2::LEFT_TOP,
            crate::ui_helpers::truncate_text_exact(&painter, &label, f.clone(), w - 32.),
            f, Color32::WHITE);
        let path = std::path::Path::new(&item.file_path);
        let ext = path.extension().and_then(|v| v.to_str()).unwrap_or("").to_uppercase();
        let bytes = crate::shell::format_file_size(item.size_bytes);
        let specs = [ext, bytes].into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" · ");
        let font = FontId::proportional(13.);
        painter.text(
            pos2(panel.right() - 16., p.y + 15.),
            Align2::RIGHT_CENTER,
            crate::ui_helpers::truncate_text_exact(&painter, &specs, font.clone(), w - 166.),
            font.clone(),
            Color32::LIGHT_GRAY,
        );
        for (index, line) in rows.iter().enumerate() {
            painter.text(
                p + vec2(0., 62. + index as f32 * 18.),
                Align2::LEFT_TOP,
                crate::ui_helpers::truncate_text_exact(&painter, line, font.clone(), w - 32.),
                font.clone(),
                Color32::LIGHT_GRAY,
            );
        }
    } else {
        let series = key.and_then(|k| state.library_cache.series_index.get(k))
            .and_then(|&i| state.library_cache.series.get(i));
        let mut metadata = Vec::new();
        if let Some(info) = info.filter(|_| !episode_card) {
            if !info.release_year.is_empty() { metadata.push(info.release_year.clone()); }
            if !info.certification.is_empty() { metadata.push(info.certification.clone()); }
            if series.is_none() && key.is_some() && info.total_seasons > 0 {
                metadata.push(format!("{} season{}", info.total_seasons, if info.total_seasons == 1 { "" } else { "s" }));
            }
        }
        if let Some(series) = series {
            metadata.push(format!("{} season{}", series.season_count, if series.season_count == 1 { "" } else { "s" }));
        }
        let duration = if episode_card && item.duration <= 0. { episode.and_then(|d| d.runtime_mins).map_or(duration, |m| m as f64 * 60.) } else { duration };
        if duration > 0. { metadata.push(crate::shell::format_gallery_duration(duration)); }
        if let Some(h) = item.height {
            metadata.push(match h { 2160.. => "4K", 720.. => "HD", _ => "SD" }.into());
        }
        let genres = info.map(|i| i.genres.iter().take(3).cloned().collect::<Vec<_>>().join("  •  ")).unwrap_or_default();
        let specs = metadata.join("   ·   ");
        let (first, second) = if key.is_some() || start > 0. || genres.is_empty() || specs.is_empty() {
            (label, if specs.is_empty() { genres } else { specs })
        } else { (specs, genres) };
        let right = panel.right() - 16.;
        let line = p.y + 57.;
        let reserve = series.map_or(0., |s| crate::netflix_library::series_status(&painter, pos2(right, line), s));
        let mut left = p.x;
        let mut name = first.as_str();
        if let (Some(sn), Some(en)) = (item.season_number, item.episode_number) {
            let marker = format!("S{sn}:E{en}");
            let tag = painter.layout_no_wrap(marker.clone(), FontId::proportional(13.), Color32::WHITE);
            let rect = Rect::from_min_size(pos2(left,line-10.),vec2(tag.size().x+16.,20.));
            painter.rect_filled(rect,10,Color32::from_white_alpha(24));
            painter.galley(pos2(left+8.,line-tag.size().y/2.),tag,Color32::WHITE);
            left = rect.right()+8.;
            name = name.strip_prefix(&marker).unwrap_or(name).trim();
        }
        for (text,x,y,limit) in [(name,left,line,right-reserve),(second.as_str(),p.x,line+26.,right)] {
            let font = FontId::proportional(14.);
            painter.text(pos2(x,y), Align2::LEFT_CENTER,
                crate::ui_helpers::truncate_text_exact(&painter, text, font.clone(), (limit-x).max(1.)),
                font, Color32::from_gray(191));
        }
        let fraction = if start > 0. && duration > 0. { start/duration }
            else { series.filter(|_| !episode_card).map_or(0., |s| s.progress as f64) };
        if fraction > 0. {
            let bar = pos2(p.x, panel.bottom() - 18.);
            let len = (panel.right() - 16. - bar.x).max(1.);
            painter.hline(bar.x..=bar.x + len, bar.y, Stroke::new(3., Color32::from_gray(85)));
            painter.hline(bar.x..=bar.x + len * fraction.clamp(0., 1.) as f32,
                bar.y, Stroke::new(3., Color32::from_rgb(232, 20, 32)));
        }
    }
    if want && (play || hit.clicked()) && *action == crate::shell::ShellAction::None {
        crate::motion::origin(ui.ctx(), image, still.as_ref());
        *action = crate::shell::ShellAction::PlayMediaFromMiniBar {
            path: item.file_path.clone().into(),
            start_secs: start,
            audio_only: false,
        };
    }
}

#[cfg(not(target_os = "macos"))]
pub fn window_controls(ui: &Ui, action: &mut crate::shell::ShellAction, background: bool) {
    let ctx = ui.ctx();
    let id = Id::unique("netflix_window");
    let (now, pointer, full) = ctx.input(|i| {
        (
            i.time,
            i.pointer.hover_pos(),
            i.viewport().fullscreen.unwrap_or(false),
        )
    });

    let left = cfg!(target_os = "macos");
    let anchor = if left { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
    let mut since = ctx.data(|d| d.get_temp::<f64>(id));
    let shown = since.is_some_and(|s| now - s >= 0.5);
    let hot = if shown {
        vec2(190., 72.)
    } else {
        vec2(104., 42.)
    };
    let zone = anchor.align_size_within_rect(hot, ui.max_rect());
    let inside = pointer.is_some_and(|p| zone.contains(p));
    if inside {
        let start = *since.get_or_insert(now);
        ctx.data_mut(|d| d.insert_temp(id, start));
        if !shown {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (0.501 - (now - start)).max(0.),
            ));
        }
    } else {
        ctx.data_mut(|d| d.remove::<f64>(id));
    }
    let opacity = ctx.animate_bool_with_time(id.with("fade"), shown && inside, 0.16);
    if opacity <= 0. {
        return;
    }
    let radius = if full || ctx.input(|i| i.viewport().maximized.unwrap_or(false)) { 0 } else { 12 };
    Area::new(id.with("controls"))
        .order(Order::Foreground)
        .anchor(anchor, Vec2::ZERO)
        .movable(false)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            Frame::new()
                .corner_radius(if left {
                    CornerRadius { nw: radius, se: 12, ..Default::default() }
                } else {
                    CornerRadius { ne: radius, sw: 12, ..Default::default() }
                })
                .fill(Color32::from_black_alpha(228))
                .inner_margin(0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        for n in 0..3 {
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(46., 42.), Sense::click());
                            let c = rect.center();
                            let stroke = Stroke::new(1.6, Color32::WHITE);
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    match (left, n) {
                                        (true, 0) => CornerRadius { nw: radius, ..Default::default() },
                                        (true, 2) => CornerRadius { se: 12, ..Default::default() },
                                        (false, 0) => CornerRadius { sw: 12, ..Default::default() },
                                        (false, 2) => CornerRadius { ne: radius, ..Default::default() },
                                        _ => CornerRadius::ZERO,
                                    },
                                    if n == 2 {
                                        Color32::from_rgb(232, 20, 32)
                                    } else {
                                        Color32::from_gray(55)
                                    },
                                );
                            }
                            match n {
                                0 => {
                                    ui.painter().hline(c.x - 6.0..=c.x + 6., c.y, stroke);
                                }
                                1 => {
                                    for x in [-1., 1.] {
                                        for y in [-1., 1.] {
                                            let corner =
                                                c + vec2(x, y) * if full { 2. } else { 7. };
                                            let dir = if full { 5. } else { -5. };
                                            ui.painter().add(Shape::line(
                                                vec![
                                                    corner + vec2(x * dir, 0.),
                                                    corner,
                                                    corner + vec2(0., y * dir),
                                                ],
                                                stroke,
                                            ));
                                        }
                                    }
                                }
                                _ => {
                                    for y in [-6., 6.] {
                                        ui.painter().line_segment(
                                            [c + vec2(-6., y), c + vec2(6., -y)],
                                            stroke,
                                        );
                                    }
                                }
                            }
                            if n == 2 && resp.hovered() {
                                ui.painter().text(
                                    c + vec2(0.0, 22.0),
                                    Align2::CENTER_TOP,
                                    if background { "Hide to tray" } else { "Quit Valor" },
                                    FontId::proportional(10.0),
                                    Color32::WHITE,
                                );
                            }
                            if resp.clicked() && inside {
                                match n {
                                    0 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                                    1 => ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full)),
                                    _ => {
                                        ctx.data_mut(|d| d.remove::<f64>(id));
                                        *action = crate::shell::ShellAction::CloseWindow;
                                    }
                                }
                                ctx.data_mut(|d| d.remove::<f64>(id));
                            }
                        }
                    });
                });
        });
}

use crate::{
    design_tokens::paint_cover_image, shell_state::ShellState, texture_cache::LruTextureCache,
};
use egui::*;
use valor_core::models::MediaItem;

fn art(
    ui: &Ui,
    state: &ShellState,
    cache: &mut LruTextureCache,
    fp: &str,
    key: Option<&str>,
    poster: bool,
) -> Option<TextureHandle> {
    let info = key
        .and_then(|k| state.tmdb_info_for(k))
        .or_else(|| state.tmdb_library_details.get(fp));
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
    let rgb = tex
        .and_then(|t| {
            ui.ctx()
                .data(|d| d.get_temp::<[u8; 3]>(Id::new(("ambient", t.id()))))
        })
        .unwrap_or([93, 84, 115]);
    let Some((slot, r)) = ui
        .ctx()
        .data(|d| d.get_temp::<(egui::layers::ShapeIdx, Rect)>(Id::new("showcase_bg")))
    else {
        return;
    };
    let mut mesh = Mesh::default();
    for y in 0..=16 {
        for x in 0..=24 {
            let u = x as f32 / 24.;
            let v = y as f32 / 16.;
            let glow = if home {
                0.56 * (1. - v).powi(3)
            } else {
                0.78 * (-3.8 * u * u - 1.7 * v * v).exp()
            };
            let channel = |base: f32, c: u8| (base + (c as f32 - base) * glow) as u8;
            mesh.colored_vertex(
                r.min + vec2(u * r.width(), v * r.height()),
                Color32::from_rgb(
                    channel(21., rgb[0]),
                    channel(20., rgb[1]),
                    channel(26., rgb[2]),
                ),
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
pub fn series(ui: &Ui, state: &ShellState, cache: &mut LruTextureCache, fp: &str, key: &str) {
    let tex = art(ui, state, cache, fp, Some(key), true);
    ambient(ui, tex.as_ref(), false);
}

pub fn feature(
    ui: &mut Ui,
    state: &ShellState,
    cache: &mut LruTextureCache,
    item: &MediaItem,
    key: Option<&str>,
    title: &str,
    start: f64,
    home: bool,
) -> bool {
    let tex = art(ui, state, cache, &item.fingerprint, key, !home);
    ambient(ui, tex.as_ref(), home);
    let info = key
        .and_then(|k| state.tmdb_info_for(k))
        .or_else(|| state.tmdb_library_details.get(&item.fingerprint));
    let w = ui.available_width();
    let h = if home {
        (w * 0.46).clamp(290., 520.)
    } else {
        (w * 0.41).clamp(320., 570.)
    };
    if !home {
        ui.add_space(14.);
    }
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let cover = if home {
        r
    } else {
        Rect::from_min_size(r.min, vec2((h / 1.5).min(w * 0.34), h))
    };
    let response = ui
        .interact(cover, ui.id().with("feature-play"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter()
        .rect_filled(cover, 22, Color32::from_rgb(29, 27, 36));
    if let Some(t) = tex {
        paint_cover_image(ui, &t, cover, CornerRadius::same(22));
    }
    if home {
        let mut mesh = Mesh::default();
        for n in 0..=32 {
            let u = n as f32 / 32.;
            let x = r.left() + u * w * 0.85;
            let dx = (22. - u * w * 0.85).max(0.);
            let inset = 22. - (484. - dx * dx).sqrt();
            let alpha = (1. - u).powf(1.35);
            mesh.colored_vertex(
                pos2(x, r.top() + inset),
                Color32::from_black_alpha((120. * alpha) as u8),
            );
            mesh.colored_vertex(
                pos2(x, r.bottom() - inset),
                Color32::from_black_alpha((224. * alpha) as u8),
            );
            if n > 0 {
                let k = n * 2;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k, k - 1, k + 1);
            }
        }
        ui.painter().add(mesh);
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
    let mut meta = vec![if key.is_some() {
        "Series".to_string()
    } else {
        "Movie".to_string()
    }];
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
    ui.painter().rect_filled(play, 20, Color32::WHITE);
    ui.painter().text(
        play.center(),
        Align2::CENTER_CENTER,
        if start > 0. {
            "▶  Resume"
        } else {
            "▶  Play"
        },
        FontId::proportional(16.),
        Color32::BLACK,
    );
    y -= 38.;
    let mut line = |s: String, size: f32, rows: usize| {
        if s.is_empty() {
            return;
        }
        let mut j = text::LayoutJob::simple(s, FontId::proportional(size), Color32::WHITE, width);
        j.wrap.max_rows = rows;
        let g = ui.painter().layout_job(j);
        y -= g.size().y;
        ui.painter().galley(pos2(x, y), g, Color32::WHITE);
        y -= 12.;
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
    if let Some(t) = info
        .and_then(|i| i.logo_path.as_ref())
        .and_then(|p| cache.get_or_request(ui.ctx(), &p.to_string_lossy(), Some(p)))
    {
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
    let clicked = response.clicked()
        || ui
            .interact(play, ui.id().with("play-pill"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked();
    if !home {
        if let Some(i) = info.filter(|i| !i.cast.is_empty()) {
            ui.add_space(22.);
            ui.heading("Actors");
            ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    for person in &i.cast {
                        ui.vertical(|ui| {
                            ui.set_width(128.);
                            let (r, _) = ui.allocate_exact_size(vec2(128., 180.), Sense::hover());
                            if let Some(t) = person.photo_path.as_ref().and_then(|p| {
                                cache.get_or_request(ui.ctx(), &p.to_string_lossy(), Some(p))
                            }) {
                                paint_cover_image(ui, t, r, CornerRadius::same(14));
                            } else {
                                ui.painter().rect_filled(r, 14, Color32::from_gray(30));
                            }
                            ui.label(&person.name);
                            ui.weak(&person.role);
                        });
                    }
                });
            });
        }
    }
    clicked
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
                row.right() - 14.
            } else {
                row.left() + 14.
            };
            let center = pos2(x, row.center().y);
            let rect = Rect::from_center_size(center, vec2(30., 58.));
            ui.interact(rect, id.with(right), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let painter = ui.ctx().layer_painter(LayerId::new(Order::Foreground, id));
            painter.rect_filled(rect, 15, Color32::from_black_alpha(215));
            let sign = if right { 1. } else { -1. };
            painter.add(Shape::line(
                vec![
                    center + vec2(-4. * sign, -8.),
                    center + vec2(4. * sign, 0.),
                    center + vec2(-4. * sign, 8.),
                ],
                Stroke::new(2., Color32::WHITE),
            ));
            if ui.rect_contains_pointer(rect) {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::new("nf_arrow"), true));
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
pub fn lane(
    ui: &mut Ui,
    state: &mut ShellState,
    cache: &mut LruTextureCache,
    action: &mut crate::shell::ShellAction,
    name: &str,
    entries: &[Entry<'_>],
) {
    let cols = (((ui.available_width() + 16.) / 226.).floor() as usize).max(1);
    let w = ((ui.available_width() + 16.) / cols as f32 - 16.).min(380.);
    let h = w * 0.5625;
    let id = ui.id().with(("lane", name));
    let range = lane_range(ui, id, entries.len(), cols, h);
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), h + 18.));
    for (col, index) in range.enumerate() {
        let Entry(m, key, title, start, dur) = entries[index];
        let r = Rect::from_min_size(row.min + vec2(col as f32 * (w + 16.), 0.), vec2(w, h));
        let resp = ui
            .interact(r, id.with(index), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        crate::media_pages::attach_media_context_menu(
            &resp,
            &m.file_path,
            &m.fingerprint,
            &mut state.selected_media_info,
            action,
        );
        if resume(
            ui, state, cache, m, key, title, r, &resp, start, dur, action,
        ) && !ui
            .ctx()
            .data(|d| d.get_temp::<bool>(Id::new("nf_arrow")).unwrap_or(false))
        {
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
    item: &MediaItem,
    key: Option<&str>,
    title: &str,
    r: Rect,
    response: &Response,
    start: f64,
    duration: f64,
    _action: &mut crate::shell::ShellAction,
) -> bool {
    let tex = art(ui, state, cache, &item.fingerprint, key, false);
    let draw = |ui: &Ui, r: Rect, tex: Option<&TextureHandle>| {
        ui.painter().rect_filled(r, 12, Color32::from_gray(32));
        if let Some(t) = tex {
            paint_cover_image(ui, t, r, CornerRadius::same(12));
        }
        let f = FontId::proportional(18.);
        let name =
            crate::ui_helpers::truncate_text_exact(ui.painter(), title, f.clone(), r.width() - 22.);
        let p = r.left_bottom() + vec2(11., -13.);
        ui.painter().text(
            p + vec2(1., 1.),
            Align2::LEFT_BOTTOM,
            &name,
            f.clone(),
            Color32::BLACK,
        );
        ui.painter()
            .text(p, Align2::LEFT_BOTTOM, name, f, Color32::WHITE);
    };
    draw(ui, r, tex.as_ref());
    let track = |ui: &Ui, p: Pos2, w: f32| {
        ui.painter()
            .hline(p.x..=p.x + w, p.y, Stroke::new(3., Color32::LIGHT_GRAY));
        ui.painter().hline(
            p.x..=p.x + w * (start / duration.max(1.)).clamp(0., 1.) as f32,
            p.y,
            Stroke::new(3., Color32::from_rgb(235, 18, 42)),
        );
    };
    if start > 0. {
        track(
            ui,
            r.left_bottom() + vec2(r.width() * 0.2, 6.),
            r.width() * 0.6,
        );
    }
    if candidate(ui, response) {
        let mut current = item.clone();
        current.duration = duration;
        tile(ui, state, &current, key, title, r, response, start);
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
}

pub fn candidate(ui: &Ui, response: &Response) -> bool {
    response.hovered()
        || ui.rect_contains_pointer(response.rect)
        || ui.ctx().data(|d| {
            d.get_temp::<Tile>(Id::new("nf_active"))
                .is_some_and(|v| v.id == response.id)
        })
}
pub fn tile(
    ui: &Ui,
    state: &ShellState,
    item: &MediaItem,
    key: Option<&str>,
    title: &str,
    r: Rect,
    response: &Response,
    start: f64,
) {
    if !state.settings.skin_id.eq_ignore_ascii_case("netflix") || !ui.is_rect_visible(r) {
        return;
    }
    let id = response.id;
    let bounds = ui.clip_rect().intersect(ui.ctx().content_rect());
    let hovered = response.hovered() || ui.rect_contains_pointer(r);
    ui.ctx().data_mut(|d| {
        let active = Id::new("nf_active");
        if hovered || d.get_temp::<Tile>(active).is_some_and(|v| v.id == id) {
            let tile = Tile {
                id,
                item: item.clone(),
                key: key.map(str::to_owned),
                title: title.into(),
                r,
                bounds,
                start,
            };
            if hovered {
                d.insert_temp(Id::new("nf_target"), tile.clone());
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
        (w * 0.5625 + 155.)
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

pub fn previews(
    ui: &mut Ui,
    state: &mut ShellState,
    cache: &mut LruTextureCache,
    action: &mut crate::shell::ShellAction,
) {
    let active = Id::new("nf_active");
    let (previous, target) = ui.ctx().data_mut(|d| {
        let key = Id::new("nf_target");
        let target = d.get_temp::<Tile>(key);
        d.remove::<Tile>(key);
        (d.get_temp::<Tile>(active), target)
    });
    let arrow = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(Id::new("nf_arrow")).unwrap_or(false));
    if arrow {
        *action = crate::shell::ShellAction::None;
    }
    if arrow
        || !state.settings.skin_id.eq_ignore_ascii_case("netflix")
        || state.settings_modal_open
        || state.active_popup.is_some()
    {
        ui.ctx().data_mut(|d| d.remove::<Tile>(active));
        return;
    }
    let dwell_id = Id::new("nf_hover_dwell");
    let now = ui.input(|i| i.time);
    let ready = if let Some(next) = target.as_ref() {
        let since = ui.ctx().data_mut(|d| {
            let (old, since) = d.get_temp::<(Id, f64)>(dwell_id).unwrap_or((next.id, now));
            let since = if old == next.id { since } else { now };
            d.insert_temp(dwell_id, (next.id, since));
            since
        });
        if now - since < 0.7 { ui.ctx().request_repaint_after(std::time::Duration::from_millis(16)); }
        now - since >= 0.7
    } else {
        ui.ctx().data_mut(|d| d.remove::<(Id, f64)>(dwell_id));
        false
    };
    let Some(tile) = previous.clone().or_else(|| target.clone().filter(|_| ready)) else {
        return;
    };
    let end = expanded(&tile, ui.ctx().content_rect().shrink(6.));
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
    let phase = ((now - since) / 0.25).clamp(0., 1.) as f32;
    let mut t = egui::lerp(
        from..=if opening { 1. } else { 0. },
        phase * phase * (3. - 2. * phase),
    );
    if state.settings_reduce_motion {
        t = if want { 1. } else { 0. };
    }
    if !want && t <= 0. {
        ui.ctx().data_mut(|d| d.remove::<Tile>(active));
        ui.ctx().request_repaint();
        return;
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(active, tile.clone());
        if previous.is_none() || opening != want {
            d.insert_temp(timer, (now, t, want));
        }
    });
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
    } = &tile;
    let (r, id, start, key, title) = (*r, *id, *start, key.as_deref(), title.as_str());
    let duration = item.duration.max(start);
    let (pos, size, w) = (end.min, end.size(), end.width());
    let tex = art(ui, state, cache, &item.fingerprint, key, false);
    let info = key
        .and_then(|k| state.tmdb_info_for(k))
        .or_else(|| state.tmdb_library_details.get(&item.fingerprint));
    let episode = info.and_then(|i| {
        i.episode_details
            .get(&(item.season_number?, item.episode_number?))
    });
    let still = crate::media_pages::still(ui, episode.and_then(|d| d.still_path.as_deref()))
        .or_else(|| episode.and_then(|_| crate::media_pages::thumbnail_path(&item.fingerprint)))
        .and_then(|p| {
            cache
                .get_or_request(ui.ctx(), &p.to_string_lossy(), Some(&p))
                .cloned()
        })
        .or(tex);
    let panel = Rect::from_min_size(r.min + (pos - r.min) * t, r.size() + (size - r.size()) * t)
        .intersect(tile.bounds);
    if !panel.is_positive() {
        return;
    }
    let mut popup = ui.new_child(UiBuilder::new().max_rect(panel).id_salt(id));
    popup.set_clip_rect(panel);
    let image = Rect::from_min_size(
        panel.min,
        vec2(panel.width(), (panel.height() - 155. * t).max(1.)),
    );
    let hit = popup
        .interact(panel, id.with("panel"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, id))
        .with_clip_rect(panel);
    painter.rect_filled(panel, 12, Color32::from_gray(24));
    if let Some(tex) = still {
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
    let p = image.left_bottom() + vec2(16., 14.);
    let f = FontId::proportional(16.);
    let label = match (item.season_number, item.episode_number) {
        (Some(s), Some(e)) => format!(
            "S{s}:E{e}   {}",
            episode.map_or(item.title.as_str(), |d| &d.title)
        ),
        _ => title.to_owned(),
    };
    let mut play = false;
    for (n, label) in ["▶", "+", "♥"].iter().enumerate() {
        let center = p + vec2(17. + 43. * n as f32, 15.);
        let b = popup.interact(
            Rect::from_center_size(center, vec2(36., 36.)),
            id.with(n),
            Sense::click(),
        );
        painter.circle_filled(
            center,
            16.,
            if n == 0 {
                Color32::WHITE
            } else if b.hovered() {
                Color32::DARK_GRAY
            } else {
                Color32::from_gray(40)
            },
        );
        painter.circle_stroke(center, 16., Stroke::new(1., Color32::GRAY));
        painter.text(
            center,
            Align2::CENTER_CENTER,
            *label,
            f.clone(),
            if n == 0 {
                Color32::BLACK
            } else if n == 2 && state.favourites.contains(&item.fingerprint) {
                Color32::LIGHT_RED
            } else {
                Color32::WHITE
            },
        );
        if b.clicked() {
            match n {
                0 => play = true,
                1 => {
                    *action =
                        crate::shell::ShellAction::OpenAddToPlaylistModal(item.file_path.clone())
                }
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
    if key.is_some() || movie {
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
        let c = details.center();
        let r = 4.6_f32;
        painter.add(Shape::line(
            vec![
                c + vec2(-r, -r * 0.55),
                c + vec2(0., r * 0.65),
                c + vec2(r, -r * 0.55),
            ],
            Stroke::new(1.8, Color32::WHITE),
        ));
        if button.clicked() {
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
            ui.ctx().data_mut(|d| {
                d.insert_temp(Id::new("valor_this_pc_main_view"), false);
                d.remove::<Tile>(active);
                if movie {
                    d.insert_temp(Id::new("netflix_movie"), item.fingerprint.clone());
                }
            });
            *action = crate::shell::ShellAction::None;
            return;
        }
    }
    painter.text(
        p + vec2(0., 40.),
        Align2::LEFT_TOP,
        crate::ui_helpers::truncate_text_exact(&painter, &label, f.clone(), w - 32.),
        f,
        Color32::WHITE,
    );
    let description = episode
        .map(|d| d.overview.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| info.map(|i| i.overview.as_str()))
        .unwrap_or("");
    let mut job = text::LayoutJob::simple(
        description.into(),
        FontId::proportional(13.),
        Color32::LIGHT_GRAY,
        w - 32.,
    );
    job.wrap.max_rows = 2;
    painter.galley(
        p + vec2(0., 65.),
        painter.layout_job(job),
        Color32::LIGHT_GRAY,
    );
    let bar = p + vec2(0., 116.);
    let len = (w - 146.).max(10.);
    painter.hline(bar.x..=bar.x + len, bar.y, Stroke::new(3., Color32::GRAY));
    painter.hline(
        bar.x..=bar.x + len * (start / duration.max(1.)).clamp(0., 1.) as f32,
        bar.y,
        Stroke::new(3., Color32::RED),
    );
    painter.text(
        pos2(panel.right() - 14., bar.y),
        Align2::RIGHT_CENTER,
        format!("{:.0} of {:.0}m", start / 60., duration / 60.),
        FontId::proportional(14.),
        Color32::WHITE,
    );
    if want && (play || hit.clicked()) {
        *action = crate::shell::ShellAction::PlayMediaFromMiniBar {
            path: item.file_path.clone().into(),
            start_secs: start,
            audio_only: false,
        };
    }
}

pub fn window_controls(ui: &Ui, action: &mut crate::shell::ShellAction) {
    let ctx = ui.ctx();
    let id = Id::new("netflix_window");
    let corner = ui.max_rect().right_top();
    let (now, pointer, full) = ctx.input(|i| {
        (
            i.time,
            i.pointer.hover_pos(),
            i.viewport().fullscreen.unwrap_or(false),
        )
    });
    let mut since = ctx.data(|d| d.get_temp::<f64>(id));
    let shown = since.is_some_and(|s| now - s >= 0.5);
    let hot = if shown {
        vec2(190., 72.)
    } else {
        vec2(104., 42.)
    };
    let inside = pointer.is_some_and(|p| p.x >= corner.x - hot.x && p.y <= corner.y + hot.y);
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
    Area::new(id.with("controls"))
        .order(Order::Foreground)
        .fixed_pos(corner + vec2(-158., 9.))
        .movable(false)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            Frame::new()
                .corner_radius(22)
                .fill(Color32::from_black_alpha(228))
                .inner_margin(4)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        for n in 0..3 {
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(42., 34.), Sense::click());
                            let c = rect.center();
                            let stroke = Stroke::new(1.6, Color32::WHITE);
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    16,
                                    if n == 2 {
                                        Color32::from_rgb(204, 26, 43)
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
                                    "Hide to tray",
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
                                        *action = crate::shell::ShellAction::HideToTray;
                                    }
                                }
                                ctx.data_mut(|d| d.remove::<f64>(id));
                            }
                        }
                    });
                });
        });
}

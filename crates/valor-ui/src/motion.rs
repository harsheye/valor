use egui::*;

fn ease(x: f32) -> f32 {
    1. - (1. - x.clamp(0., 1.)).powi(3)
}

#[derive(Clone)]
struct Origin {
    rect: Rect,
    art: Option<TextureHandle>,
    at: f64,
}
pub fn origin(ctx: &Context, rect: Rect, art: Option<&TextureHandle>) {
    let at = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(
            Id::unique("play_origin"),
            Origin {
                rect,
                art: art.cloned(),
                at,
            },
        )
    });
}

#[derive(Clone, Default)]
struct Player {
    active: bool,
    opening: Option<Origin>,
    ready_at: Option<f64>,
    done: bool,
}

pub fn player(ui: &Ui, active: bool, ready: bool, reduced: bool) {
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let bounds = ui.max_rect();
    let id = Id::unique("player_transition");
    let mut state = ctx.data(|d| d.get_temp::<Player>(id)).unwrap_or_default();
    if !active {
        if state.active {
            ctx.data_mut(|d| d.remove::<Player>(id));
        }
        return;
    }
    if !state.active {
        state.active = true;
        state.opening = ctx
            .data_mut(|d| {
                let key = Id::unique("play_origin");
                let source = d.get_temp::<Origin>(key);
                d.remove::<Origin>(key);
                source
            })
            .filter(|o| now - o.at < 1. && o.rect.intersects(bounds));
        if let Some(o) = &mut state.opening {
            o.at = now;
        }
    }
    if ready && state.ready_at.is_none() {
        state.ready_at = Some(now);
    }
    if reduced {
        state.done = true;
    }
    if !state.done {
        let p = ctx
            .layer_painter(LayerId::new(Order::Tooltip, id))
            .with_clip_rect(bounds);
        let elapsed = state.ready_at.map(|at| (now - at) as f32);
        if let Some(o) = &state.opening {
            let age = (now - o.at) as f32;
            let t = if o.art.is_some() { Some(age) } else { elapsed };
            if let Some(t) = t {
                let r = expand(o.rect, bounds, t / 0.32);
                let fade = elapsed.unwrap_or(0.).min(t - 0.16).max(t - 0.48);
                let opacity = 1. - ease(fade / 0.18);
                state.done = opacity <= 0.;
                if !state.done {
                    for strip in [
                        Rect::from_min_max(bounds.min, pos2(bounds.right(), r.top())),
                        Rect::from_min_max(pos2(bounds.left(), r.bottom()), bounds.max),
                        Rect::from_min_max(pos2(bounds.left(), r.top()), r.left_bottom()),
                        Rect::from_min_max(r.right_top(), pos2(bounds.right(), r.bottom())),
                    ] {
                        if strip.is_positive() {
                            p.rect_filled(strip, 0, Color32::BLACK);
                        }
                    }
                    if let Some(tex) = &o.art {
                        let ratio = r.aspect_ratio() / tex.aspect_ratio();
                        let uv = Rect::from_center_size(
                            pos2(0.5, 0.5),
                            vec2(ratio.min(1.), ratio.recip().min(1.)),
                        );
                        p.image(tex.id(), r, uv, Color32::WHITE.gamma_multiply(opacity));
                    }
                    ctx.request_repaint();
                }
            }
        } else if let Some(t) = elapsed {
            state.done = t >= 0.18;
            if !state.done {
                p.rect_filled(
                    bounds,
                    0,
                    Color32::BLACK.gamma_multiply(1. - ease(t / 0.18)),
                );
                ctx.request_repaint();
            }
        }
    }
    if state.done {
        state.opening = None;
    }
    ctx.data_mut(|d| d.insert_temp(id, state));
}
fn expand(from: Rect, to: Rect, t: f32) -> Rect {
    let k = ease(t);
    Rect::from_min_max(from.min.lerp(to.min, k), from.max.lerp(to.max, k))
}

pub fn skeleton(ui: &Ui, r: Rect, reduced: bool) {
    let radius = if r.height() <= 24. { 2.0 } else { 4.0 };
    skeleton_rad(ui, r, radius, reduced);
}

pub fn skeleton_rad(ui: &Ui, r: Rect, radius: f32, reduced: bool) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    let rad = CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8);
    if reduced {
        p.rect_filled(r, rad, Color32::from_rgb(0x22, 0x22, 0x22));
        return;
    }
    p.rect_filled(r, rad, Color32::from_rgb(0x1E, 0x1E, 0x1E));
    let clip = r.shrink(0.5).intersect(p.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let phase = ui.input(|i| {
        (i.time as f32 / 1.4 - (r.left() * 0.00055 + r.top() * 0.00025)).rem_euclid(1.0)
    });
    let skew = r.height() * 20_f32.to_radians().tan();
    let half = r.width() * 0.36;
    let center = r.left() - half + phase * (r.width() + skew + 2. * half);
    let mut mesh = epaint::Mesh::default();
    let bounds = r.shrink(0.5);
    let radius = (rad.nw as f32 - 0.5).clamp(0., bounds.width().min(bounds.height()) * 0.5);
    let steps = (radius.sqrt() * 2.).ceil() as usize;
    let mut row = |y: f32, inset: f32| {
        let offset = (y - r.top()) * skew / r.height();
        let left = bounds.left() + inset;
        let right = (bounds.right() - inset).max(left);
        for i in 0..=16 {
            let x = (center + (i as f32 - 8.) * half / 8. - offset).clamp(left, right);
            let t = ((x + offset - center) / half).clamp(-1., 1.);
            let alpha = (13. * (1. + (std::f32::consts::PI * t).cos())).round() as u8;
            let n = mesh.vertices.len() as u32;
            mesh.colored_vertex(pos2(x, y), Color32::from_white_alpha(alpha));
            if n >= 17 && i > 0 {
                mesh.add_triangle(n - 18, n - 1, n - 17);
                mesh.add_triangle(n - 1, n, n - 17);
            }
        }
    };
    for bottom in [false, true] {
        for i in 0..=steps {
            let j = if bottom { steps - i } else { i };
            let angle = std::f32::consts::FRAC_PI_2 * j as f32 / steps.max(1) as f32;
            let dy = radius * (1. - angle.cos());
            let y = if bottom {
                bounds.bottom() - dy
            } else {
                bounds.top() + dy
            };
            row(y, radius * (1. - angle.sin()));
        }
    }
    p.with_clip_rect(clip).add(Shape::mesh(mesh));
    ui.ctx().request_repaint();
}

pub fn skeleton_grid(ui: &mut Ui, reduced: bool) {
    let w = ui.available_width();
    let gap = 8.0;
    let cols = ((w / 196.) as usize).max(1);
    let cell_w = (w + gap) / cols as f32;
    let tile_w = (cell_w - gap).max(40.0);
    let tile_h = tile_w * 0.5625;
    for _ in 0..2 {
        let (_, hdr) = ui.allocate_space(vec2(w, 22.0));
        skeleton_rad(
            ui,
            Rect::from_min_size(hdr.min, vec2((w * 0.22).clamp(110.0, 180.0), 14.0)),
            2.0,
            reduced,
        );
        let (_, row) = ui.allocate_space(vec2(w, tile_h + 18.0));
        for c in 0..cols {
            let r =
                Rect::from_min_size(row.min + vec2(c as f32 * cell_w, 0.), vec2(tile_w, tile_h));
            skeleton_rad(ui, r, 4.0, reduced);
        }
    }
}

pub fn reduced(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::unique("motion_reduced")))
        .unwrap_or(false)
}

pub fn page(ctx: &Context, opacity: f32, reduced: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("motion_reduced"), reduced));
    ctx.data_mut(|d| d.insert_temp(Id::unique("page_reveal"), opacity));
}

/// Dedicated page/tab switch reveal timer (0.0..=1.0) so kinetic text reveals
/// run at their own crisp duration without slowing down smaller opacity cues.
pub fn page_reveal_progress<K: PartialEq + Clone + Send + Sync + 'static>(
    ui: &Ui,
    id: Id,
    key: K,
    duration_secs: f64,
    is_reduced: bool,
) -> f32 {
    if is_reduced {
        ui.ctx().data_mut(|d| d.insert_temp(id, (key, None::<f64>)));
        return 1.0;
    }
    let now = ui.input(|input| input.time);
    let prev = ui.ctx().data(|d| d.get_temp::<(K, Option<f64>)>(id));
    let mut state = match prev {
        Some((k, started)) if k == key => (k, started),
        Some(_) => (key, Some(now)),
        None => (key, None),
    };
    let progress = if let Some(started) = state.1 {
        let elapsed = (now - started).max(0.);
        if elapsed < duration_secs {
            ui.ctx().request_repaint();
            (elapsed / duration_secs).clamp(0.0, 1.0) as f32
        } else {
            state.1 = None;
            1.0
        }
    } else {
        1.0
    };
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    progress
}
pub fn reveal(ui: &Ui, r: Rect) -> Rect {
    let t = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(Id::unique("page_reveal")))
        .unwrap_or(1.);
    if t >= 1. {
        return r;
    }
    let screen = ui.ctx().content_rect();
    let delay = ((r.left() - screen.left()) / screen.width().max(1.) * 0.32
        + (r.top() - screen.top()) / screen.height().max(1.) * 0.25)
        .clamp(0., 0.6);
    let f = 1. - ((t - delay) / (1. - delay)).clamp(0., 1.);
    r.shrink2(r.size() * 0.04 * f).translate(vec2(0., 12. * f))
}

pub fn paint_text_reveal(
    ui: &Ui,
    galley: std::sync::Arc<Galley>,
    pos: Pos2,
    color: Color32,
    delay: f32,
) {
    let t = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(Id::unique("page_reveal")))
        .unwrap_or(1.);
    if t >= 1. || reduced(ui.ctx()) {
        ui.painter().galley(pos, galley, color);
        return;
    }
    let delay = delay.clamp(0., 0.55);
    let raw = ((t - delay) / (1. - delay).max(0.01)).clamp(0., 1.);
    let snap = 1. - (1. - raw).powi(4);
    if snap <= 0.001 {
        return;
    }
    let text = galley.text();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() >= 2 && galley.rows.len() == 1 {
        let font = galley
            .job
            .sections
            .first()
            .map(|s| s.format.font_id.clone())
            .unwrap_or_else(|| FontId::proportional(20.));
        let painter = ui.painter();
        let space_w = painter.layout_no_wrap(" ".into(), font.clone(), color).size().x;
        let stretch = (1. - snap) * (galley.size().x * 0.42).clamp(28., 110.);
        let step_stretch = stretch / (words.len().saturating_sub(1).max(1) as f32);
        let alpha = (raw * 2.2).clamp(0., 1.);
        let fg = color.gamma_multiply(alpha);
        let mut cursor_x = pos.x;
        let clip_rect = painter.clip_rect();
        for (i, word) in words.iter().enumerate() {
            let wg = painter.layout_no_wrap((*word).to_owned(), font.clone(), color);
            let ww = wg.size().x;
            let draw_x = cursor_x + step_stretch * i as f32;
            let draw_pos = pos2(draw_x, pos.y + (1. - snap) * 4.);
            painter
                .with_clip_rect(clip_rect)
                .galley_with_override_text_color(draw_pos, wg, fg);
            cursor_x += ww + space_w;
        }
        return;
    }
    let line_rect = Rect::from_min_size(pos, galley.size());
    let clip = ui
        .painter()
        .clip_rect()
        .intersect(line_rect.expand2(vec2(28., 2.)));
    let slide_x = (1. - snap) * 18.;
    let slide_y = (1. - snap) * (galley.size().y.min(36.) * 0.65 + 3.);
    let alpha = (raw * 2.0).clamp(0., 1.);
    let mut galley = galley;
    if galley.rows.len() == 1 {
        let scale = 0.55 + 0.45 * ease(raw);
        let layout = std::sync::Arc::make_mut(&mut galley);
        let row = std::sync::Arc::make_mut(&mut layout.rows[0].row);
        for vertex in &mut row.visuals.mesh.vertices {
            vertex.pos.x *= scale;
        }
        row.visuals.mesh_bounds.min.x *= scale;
        row.visuals.mesh_bounds.max.x *= scale;
        layout.mesh_bounds = row.visuals.mesh_bounds.translate(layout.rows[0].pos.to_vec2());
    }
    ui.painter().with_clip_rect(clip).galley_with_override_text_color(
        pos + vec2(slide_x, slide_y),
        galley,
        color.gamma_multiply(alpha),
    );
}

pub fn text_reveal(
    ui: &mut Ui,
    text: impl Into<WidgetText>,
    font: FontId,
    color: Color32,
    delay: f32,
) -> Response {
    let galley = text
        .into()
        .into_galley(ui, Some(TextWrapMode::Truncate), ui.available_width().max(1.), font);
    let (rect, resp) = ui.allocate_exact_size(galley.size(), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_text_reveal(ui, galley, rect.min, color, delay);
    }
    resp
}

pub fn popup(ui: &Ui, id: Id, reduced: bool) -> f32 {
    if reduced {
        return 1.;
    }
    let frame = ui.ctx().cumulative_frame_nr();
    let now = ui.input(|i| i.time);
    let start = ui.ctx().data_mut(|d| {
        let start = d
            .get_temp::<(u64, f64)>(id)
            .filter(|(previous, _)| frame <= previous + 1)
            .map_or(now, |(_, t)| t);
        d.insert_temp(id, (frame, start));
        start
    });
    let t = ease(((now - start) / 0.19) as f32);
    if t < 1. {
        ui.ctx().request_repaint();
    }
    t
}

pub fn dropdown(ui: &mut Ui, size: Vec2, t: f32) {
    if t >= 1. {
        return;
    }
    let anchor = ui.cursor().min;
    ui.shrink_clip_rect(Rect::from_min_size(
        anchor,
        vec2(if crate::more::netflix(ui.ctx()) { size.x } else { size.x * (0.78 + 0.22 * t) },
            size.y * (0.12 + 0.88 * t)),
    ));
    ui.multiply_opacity(0.35 + 0.65 * t);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_reveal_slides_inside_clip_and_respects_reduced_motion() {
        let ctx = Context::default();
        let pos = pos2(24., 40.);
        let color = Color32::WHITE;
        let sample = |progress: f32, is_reduced: bool| {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                page(ui.ctx(), progress, is_reduced);
                let galley = ui
                    .painter()
                    .layout_no_wrap("Library".into(), FontId::proportional(24.), color);
                paint_text_reveal(ui, galley, pos, color, 0.);
            });
            out.textures_delta.clear();
            out.shapes.into_iter().find_map(|s| match s.shape {
                Shape::Text(t) => Some((t.pos, t.override_text_color, s.clip_rect, t.galley.mesh_bounds.width())),
                _ => None,
            })
        };
        assert!(sample(0., false).is_none());
        let (mid_pos, mid_col, mid_clip, mid_width) = sample(0.4, false).expect("mid frame text");
        assert!(mid_pos.y > pos.y, "expected downward slide, got {mid_pos:?}");
        assert!(mid_clip.top() <= pos.y && mid_clip.bottom() >= pos.y);
        assert!(mid_col.unwrap_or(color).a() < 255);
        let (done_pos, _, _, done_width) = sample(1., false).expect("settled text");
        assert!(mid_width < done_width);
        assert_eq!(done_pos, pos);
        let (red_pos, _, _, red_width) = sample(0.2, true).expect("reduced text");
        assert_eq!(red_width, done_width);
        assert_eq!(red_pos, pos);
    }

    #[test]
    fn multi_word_reveal_stretches_then_locks() {
        let ctx = Context::default();
        let pos = pos2(24., 40.);
        let color = Color32::WHITE;
        let sample_words = |progress: f32, is_reduced: bool| {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                page(ui.ctx(), progress, is_reduced);
                let galley = ui
                    .painter()
                    .layout_no_wrap("Continue Watching Now".into(), FontId::proportional(24.), color);
                paint_text_reveal(ui, galley, pos, color, 0.);
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos.x)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mid = sample_words(0.25, false);
        let late = sample_words(0.75, false);
        assert_eq!(mid.len(), 3);
        assert_eq!(late.len(), 3);
        assert!(mid[2].1 - mid[0].1 > late[2].1 - late[0].1);
        let done = sample_words(1., false);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].1, pos.x);
        let red = sample_words(0.1, true);
        assert_eq!(red.len(), 1);
        assert_eq!(red[0].1, pos.x);
    }

    #[test]
    fn shimmer_tilts_twenty_degrees_and_reduced_motion_is_static() {
        let ctx = Context::default();
        let rect = Rect::from_min_size(pos2(10., 10.), vec2(200., 100.));
        for reduced in [false, true] {
            let mut output = ctx.run_ui(
                RawInput {
                    time: Some(0.71),
                    ..Default::default()
                },
                |ui| skeleton(ui, rect, reduced),
            );
            output.textures_delta.clear();
            let base = Color32::from_gray(if reduced { 0x22 } else { 0x1e });
            assert!(output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, Shape::Rect(r)
                if r.fill == base && r.corner_radius == CornerRadius::same(4))));
            let mesh = output.shapes.iter().find_map(|s| match &s.shape {
                Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            });
            assert_eq!(mesh.is_none(), reduced);
            if let Some(mesh) = mesh {
                let delta = mesh.vertices[8].pos - mesh.vertices[mesh.vertices.len() - 9].pos;
                assert!((delta.x.atan2(-delta.y).to_degrees() - 20.).abs() < 0.01);
                assert_eq!(mesh.vertices.iter().map(|v| v.color.a()).max(), Some(26));
            }
        }
    }

    #[test]
    fn circular_shimmer_stays_inside_button() {
        let ctx = Context::default();
        let rect = Rect::from_center_size(pos2(50., 50.), Vec2::splat(40.));
        for time in [0.3, 0.7, 1.1] {
            let mut out = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    skeleton_rad(ui, rect, 20., false);
                },
            );
            out.textures_delta.clear();
            let mesh = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(mesh) => Some(mesh),
                    _ => None,
                })
                .unwrap();
            assert!(mesh
                .vertices
                .iter()
                .all(|v| v.pos.distance(rect.center()) <= 19.501));
        }
    }

    #[test]
    fn missing_art_never_draws_an_empty_outline() {
        let ctx = Context::default();
        for (time, ready) in [
            (0., false),
            (0.2, false),
            (0.4, true),
            (0.5, true),
            (0.7, true),
        ] {
            let mut out = ctx.run_ui(
                RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    player(ui, true, ready, false);
                },
            );
            for shape in &out.shapes {
                if let Shape::Rect(rect) = &shape.shape {
                    assert!(rect.stroke.is_empty());
                    assert!(ready && time < 0.7);
                }
            }
            out.textures_delta.clear();
        }
    }

    #[test]
    fn expansion_reaches_bounds_at_different_frame_rates() {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.));
        let tile = Rect::from_min_size(pos2(124., 242.), vec2(220., 124.));
        for fps in [24, 30, 60, 120] {
            let mut last = tile;
            for n in 0..=fps {
                let r = expand(tile, bounds, n as f32 / fps as f32 / 0.32);
                assert!(r.contains_rect(last));
                last = r;
            }
            assert_eq!(last, bounds);
        }
    }
}

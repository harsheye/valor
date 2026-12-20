//! Frame-independent transitions. All timings use egui's frame clock.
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
            // Artwork can expand while decoding. Without artwork, reveal the
            // full-resolution video only once it is available.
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
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    p.rect_filled(r, 9, Color32::from_gray(36));
    if !reduced {
        let phase = ui.input(|i| (i.time as f32 * 0.85 - r.left() * 0.00045).rem_euclid(1.));
        let x = r.left() + r.width() * (phase * 1.7 - 0.35);
        let p = p.with_clip_rect(r.shrink(3.).intersect(p.clip_rect()));
        for n in 1..=6 {
            p.rect_filled(
                Rect::from_center_size(
                    pos2(x, r.center().y),
                    vec2(r.width() * n as f32 * 0.1, r.height()),
                ),
                8,
                Color32::from_white_alpha(4),
            );
        }
        ui.ctx().request_repaint();
    }
}

pub fn skeleton_grid(ui: &mut Ui, reduced: bool) {
    let w = ui.available_width();
    let cols = ((w / 196.) as usize).max(1);
    let width = (w + 12.) / cols as f32;
    let height = width * 0.54;
    for _ in 0..2 {
        let (_, row) = ui.allocate_space(vec2(w, height + 32.));
        for c in 0..cols {
            let r = Rect::from_min_size(
                row.min + vec2(c as f32 * width, 0.),
                vec2(width - 12., height),
            );
            skeleton(ui, r, reduced);
            skeleton(
                ui,
                Rect::from_min_size(r.left_bottom() + vec2(0., 8.), vec2(width * 0.6, 9.)),
                reduced,
            );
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
        vec2(size.x * (0.78 + 0.22 * t), size.y * (0.12 + 0.88 * t)),
    ));
    ui.multiply_opacity(0.35 + 0.65 * t);
}

#[cfg(test)]
mod tests {
    use super::*;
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

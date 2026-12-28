//! Home preview eligibility uses the visible fraction of the actual scrolling billboard.
use egui::{Rect, Shape, Ui};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub trait HeroPreviewSource {
    fn ready_for(&self, _path: &Path) -> bool {
        true
    }
    fn preview(&mut self, ui: &Ui, rect: Rect, path: &Path, start_secs: f64) -> Option<Shape>;
}

/// A paint slot lets the app reuse its preview player without drawing over controls.
#[derive(Clone)]
pub struct OverlayPreview {
    pub rect: Rect,
    pub painter: egui::Painter,
    pub slot: egui::layers::ShapeIdx,
    pub path: PathBuf,
    pub start: f64,
}

pub(crate) fn request_overlay(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    path: &str,
    start: f64,
) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let request = OverlayPreview {
        rect,
        painter: painter.clone(),
        slot: painter.add(Shape::Noop),
        path: path.into(),
        start,
    };
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("nf_video_request"), request));
}

pub fn take_overlay(ctx: &egui::Context) -> Option<OverlayPreview> {
    ctx.data_mut(|d| {
        let id = egui::Id::unique("nf_video_request");
        let request = d.get_temp::<OverlayPreview>(id);
        d.remove::<OverlayPreview>(id);
        request
    })
}

const DELAY: f64 = 3.0;

pub(crate) fn billboard(ui: &mut Ui, available: f32) -> Rect {
    let viewport = ui.ctx().content_rect();
    let height = (viewport.height() * 0.70).min(available / 1.45);
    // Fill regular windows. Limit the crop on ultrawide displays.
    let width = available.min((height * 2.45).max(1920.));
    let (row, _) = ui.allocate_exact_size(egui::vec2(available, height), egui::Sense::hover());
    let mut center = row.center();
    // Center on the window until an expanded sidebar needs the space.
    center.x = viewport
        .center()
        .x
        .max(row.left() + width * 0.5)
        .min(row.right() - width * 0.5);
    Rect::from_center_size(center, egui::vec2(width, height))
}

#[derive(Default)]
pub struct HeroAutoplay {
    target: PathBuf,
    since: Option<f64>,
    active: bool,
    started: bool,
}

impl HeroAutoplay {
    pub fn hidden(&mut self) {
        self.active = false;
        self.since = None;
    }

    pub fn update(&mut self, ui: &Ui, rect: Rect, path: &Path) -> bool {
        let clip = ui.clip_rect().intersect(ui.ctx().content_rect());
        let visible = rect.intersect(clip);
        let fraction = visible.width().max(0.) * visible.height().max(0.) / rect.area().max(1.);
        let now = ui.input(|i| i.time);
        self.tick(path, fraction, now);
        if let Some(since) = self.since.filter(|_| !self.active) {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64((DELAY - (now - since)).max(0.)));
        }
        self.active
    }

    fn tick(&mut self, path: &Path, visible: f32, now: f64) {
        if path != self.target {
            *self = Self {
                target: path.to_owned(),
                ..Self::default()
            };
        }
        if self.active && visible > 0.30 {
            return;
        }
        if visible < 0.50 {
            self.hidden();
            return;
        }
        let since = *self.since.get_or_insert(now);
        self.active = self.started || now - since >= DELAY;
        self.started |= self.active;
    }
}

/// Only draw inside the artwork. A solid corner patch would obscure the page gradient.
pub(crate) fn scrim(ui: &Ui, rect: Rect, radius: f32, horizontal: bool, alpha: f32) {
    use egui::{pos2, Color32, Mesh};
    let span = if horizontal {
        rect.width() * 0.76
    } else {
        rect.height() * 0.64
    };
    let radius = radius.min(span).min(rect.width().min(rect.height()) * 0.5);
    if radius <= 0. {
        return;
    }
    let mut mesh = Mesh::default();
    for i in 0..=40 {
        let (d, inset) = if i <= 16 {
            let angle = i as f32 * std::f32::consts::FRAC_PI_2 / 16.;
            (radius * (1. - angle.cos()), radius * (1. - angle.sin()))
        } else {
            (radius + (span - radius) * (i - 16) as f32 / 24., 0.)
        };
        let color = Color32::from_black_alpha((alpha * (1. - d / span).powi(2)) as u8);
        let points = if horizontal {
            [
                pos2(rect.left() + d, rect.top() + inset),
                pos2(rect.left() + d, rect.bottom() - inset),
            ]
        } else {
            [
                pos2(rect.left() + inset, rect.bottom() - d),
                pos2(rect.right() - inset, rect.bottom() - d),
            ]
        };
        for p in points {
            mesh.colored_vertex(p, color);
        }
        if i > 0 {
            let k = i * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    ui.painter().add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_fills_desktop_and_limits_ultrawide_crop() {
        for (w, h) in [(1280., 620.), (1440., 900.), (3440., 1440.)] {
            let ctx = egui::Context::default();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                    ..Default::default()
                },
                |ui| {
                    let r = billboard(ui, w - 96.);
                    assert!((r.height() - h * 0.7).abs() < 1.);
                    if w < 2000. {
                        assert!((r.width() - (w - 96.)).abs() < 1.);
                    } else {
                        assert!(r.width() < w * 0.8 && (r.center().x - w / 2.).abs() < 1.);
                    }
                },
            );
            out.textures_delta.clear();
        }
    }

    #[test]
    fn waits_for_continuous_visibility_and_rearms_on_scroll_or_title_change() {
        let mut gate = HeroAutoplay::default();
        let path = Path::new("episode");
        gate.tick(path, 0.5, 0.);
        gate.tick(path, 0.49, 4.);
        gate.tick(path, 0.5, 6.);
        gate.tick(path, 1., 8.99);
        assert!(!gate.active);
        gate.tick(path, 0.5, 9.);
        assert!(gate.active);
        gate.tick(path, 0.31, 12.);
        assert!(gate.active);
        gate.tick(path, 0.30, 13.);
        assert!(!gate.active);
        gate.tick(path, 0.49, 14.);
        assert!(!gate.active);
        gate.tick(path, 0.50, 15.);
        assert!(gate.active);
        gate.tick(path, 1., 19.);
        assert!(gate.active);
        gate.tick(Path::new("another"), 1., 20.);
        assert!(!gate.active);
    }
}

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
                .request_repaint_after(Duration::from_secs_f64((5. - (now - since)).max(0.)));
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
        self.active = self.started || now - since >= 5.;
        self.started |= self.active;
    }
}

// OpenGL preview callbacks use a rectangular scissor. Cover only the four
// small wedges outside the rounded artwork after painting the scrim.
pub(crate) fn mask_corners(ui: &Ui, r: Rect, radius: f32, bg: egui::Color32) {
    for (corner, sx, sy) in [
        (r.left_top(), 1., 1.),
        (r.right_top(), -1., 1.),
        (r.left_bottom(), 1., -1.),
        (r.right_bottom(), -1., -1.),
    ] {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner, bg);
        for i in 0..=16 {
            let angle = i as f32 * std::f32::consts::FRAC_PI_2 / 16.;
            mesh.colored_vertex(
                corner + egui::vec2(sx * (1. - angle.cos()), sy * (1. - angle.sin())) * radius,
                bg,
            );
            if i > 0 {
                mesh.add_triangle(0, i, i + 1);
            }
        }
        ui.painter().add(mesh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_continuous_visibility_and_rearms_on_scroll_or_title_change() {
        let mut gate = HeroAutoplay::default();
        let path = Path::new("episode");
        gate.tick(path, 0.5, 0.);
        gate.tick(path, 0.49, 4.);
        gate.tick(path, 0.5, 6.);
        gate.tick(path, 1., 10.99);
        assert!(!gate.active);
        gate.tick(path, 0.5, 11.);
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

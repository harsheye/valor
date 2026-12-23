use egui::{Color32, Pos2, Ui};
use std::f32::consts::PI;

pub fn render_ember_spinner(ui: &mut Ui, center: Pos2, base_radius: f32, time_secs: f64) {
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    let painter = ui.painter();
    let num_particles = 52;

    for i in 0..num_particles {
        let i_f = i as f32;
        let base_angle = (i_f / num_particles as f32) * 2.0 * PI;
        let rotation_speed = 1.6;
        let angle = base_angle + (time_secs as f32 * rotation_speed);

        let noise = ((i_f * 12.9898 + 78.233).sin() * 43_758.547).fract();
        let noise2 = ((i_f * 39.346 + 11.135).cos() * 24634.63).fract();
        let pulse = ((time_secs as f32 * 3.5 + i_f * 0.45).sin() + 1.0) * 0.5;

        let r = base_radius + (noise - 0.5) * 10.0 + (pulse - 0.5) * 5.0;
        let px = center.x + r * angle.cos();
        let py = center.y + r * angle.sin();

        let color_mix = (noise2 + pulse * 0.35).fract();
        let (red, green, blue, alpha) = if color_mix < 0.35 {
            (255, 210, 60, (200.0 + noise * 55.0) as u8)
        } else if color_mix < 0.70 {
            (245, 120, 20, (170.0 + noise * 80.0) as u8)
        } else {
            (225, 40, 25, (140.0 + noise * 90.0) as u8)
        };

        let particle_size = 1.8 + noise * 2.0 + pulse * 1.2;
        let color = Color32::from_rgba_premultiplied(red, green, blue, alpha);

        painter.circle_filled(
            Pos2::new(px, py),
            particle_size * 2.0,
            Color32::from_rgba_premultiplied(red, green, blue, alpha / 4),
        );
        painter.circle_filled(Pos2::new(px, py), particle_size, color);
    }
}

/// Keep startup and in-player buffering at the same logical size on Retina displays.
pub fn cinema_radius(viewport: egui::Rect) -> f32 {
    (viewport.height() / 45.).clamp(13., 18.)
}

// Rotate a single antialiased mask. The clockwise leading end is rounded,
// and the trailing stroke narrows and fades continuously around the circle.
fn ring_mask(radius: usize) -> egui::ColorImage {
    let r = radius as f32;
    let head = (r * 0.10).max(1.5);
    let side = 2 * (radius + head.ceil() as usize + 2);
    let mut pixels = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let p = egui::vec2(x as f32 + 0.5, y as f32 + 0.5) - egui::Vec2::splat(side as f32 * 0.5);
            let behind = (-p.y.atan2(p.x)).rem_euclid(2. * PI);
            let t = (1. - behind / (1.15 * PI)).max(0.);
            let width = head * (2.0 + 2.8 * t) / 4.8;
            let body = (width + 0.5 - (p.length() - r).abs()).clamp(0., 1.);
            let cap = (head + 0.5 - (p - egui::vec2(r, 0.)).length()).clamp(0., 1.);
            let alpha = cap.max(body * t.powf(1.4));
            pixels.push(Color32::from_white_alpha((255. * alpha).round() as u8));
        }
    }
    egui::ColorImage::new([side, side], pixels)
}

fn draw_arc(ui: &Ui, center: Pos2, radius: f32, color: Color32, time_secs: f64) {
    let px = (radius * ui.ctx().pixels_per_point()).round().clamp(12., 256.) as usize;
    let key = egui::Id::unique(("playback_ring", px));
    let texture = ui.data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
        let handle = ui.ctx().load_texture("playback_ring", ring_mask(px), egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(key, handle.clone()));
        handle
    });
    let size = texture.size_vec2() * (radius / px as f32);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(
        egui::Rect::from_center_size(center, size),
        egui::Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
        color,
    );
    let angle = (time_secs * 4.2).rem_euclid(std::f64::consts::TAU) as f32;
    mesh.rotate(egui::emath::Rot2::from_angle(angle), center);
    ui.painter().add(egui::Shape::mesh(mesh));
}

pub fn render_red_arc_spinner(ui: &Ui, center: Pos2, radius: f32, time_secs: f64) {
    ui.ctx().request_repaint();
    draw_arc(ui, center, radius, Color32::from_rgb(229, 9, 20), time_secs);
}

pub fn playback_spinner(ui: &Ui, center: Pos2, radius: f32, color: Color32, reduced: bool) {
    let time = ui.input(|i| i.time);
    if reduced {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
    } else {
        ui.ctx().request_repaint();
    }
    draw_arc(ui, center, radius, color, if reduced { time * 0.25 } else { time });
}

#[test]
fn playback_ring_tapers_continuously_behind_a_round_head() {
    for radius in [12, 13, 16, 18, 26, 32, 36, 54] {
        let mask = ring_mask(radius);
        let c = mask.width() as f32 / 2.;
        let sample = |angle: f32, r: f32| {
            let p = egui::Vec2::angled(angle) * r + egui::Vec2::splat(c);
            mask[(p.x as usize, p.y as usize)].a()
        };
        let r = radius as f32;
        for i in 0..=1050 {
            assert!(sample(-(i as f32) * PI / 1000., r) > 0, "gap at {radius}px, {i}");
        }
        assert_eq!(sample(0., r), 255);
        assert!(sample(-0.5 * PI, r) > sample(-PI, r));
        assert_eq!(sample(-1.2 * PI, r), 0);
        assert_eq!(sample(0.4, r), 0);
        let thickness = |angle| (0..mask.width()/2).filter(|&d| sample(angle, d as f32) > 40).count();
        assert!(thickness(0.) > thickness(-PI));
    }
}

#[test]
fn cinema_spinner_stays_compact_on_large_windows() {
    for (height, radius) in [(400., 13.), (720., 16.), (1080., 18.), (2160., 18.)] {
        let viewport = egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(1920., height));
        assert_eq!(cinema_radius(viewport), radius);
    }
}

#[test]
fn playback_ring_uses_one_rotating_texture() {
    let ctx = egui::Context::default();
    let center = egui::pos2(100., 100.);
    let mut previous = None;
    for time in [0., 0.2, 100000.] {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            render_red_arc_spinner(ui, center, 36., time);
        });
        out.textures_delta.clear();
        let mut meshes = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        });
        let mesh = meshes.next().unwrap();
        assert!(meshes.next().is_none());
        assert_eq!(mesh.vertices.len(), 4);
        let pos = mesh.vertices[0].pos;
        if let Some((id, last)) = previous {
            assert_eq!(mesh.texture_id, id);
            assert_ne!(pos, last);
        }
        previous = Some((mesh.texture_id, pos));
    }
}

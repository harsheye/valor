use egui::{Color32, Pos2, Ui};
use std::f32::consts::PI;

/// Keep startup and in-player buffering at the same logical size on Retina displays.
pub fn cinema_radius(viewport: egui::Rect) -> f32 {
    (viewport.size().min_elem() / 21.).clamp(26., 46.)
}

// Rotate a single antialiased mask. The clockwise leading end is rounded,
// and the trailing stroke narrows and fades continuously around the circle.
fn ring_mask(radius: usize) -> egui::ColorImage {
    let r = radius as f32;
    let head = (r * 0.072).max(1.5);
    let side = 2 * (radius + head.ceil() as usize + 2);
    let mut pixels = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let p = egui::vec2(x as f32 + 0.5, y as f32 + 0.5) - egui::Vec2::splat(side as f32 * 0.5);
            let behind = (-p.y.atan2(p.x)).rem_euclid(2. * PI);
            let t = (1. - behind / (1.56 * PI)).max(0.);
            let width = head * (1.8 + 3.0 * t) / 4.8;
            let body = (width + 0.5 - (p.length() - r).abs()).clamp(0., 1.);
            let cap = (head + 0.5 - (p - egui::vec2(r, 0.)).length()).clamp(0., 1.);
            let alpha = cap.max(body * t.powf(1.45));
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
    let angle = (time_secs * 5.4).rem_euclid(std::f64::consts::TAU) as f32;
    mesh.rotate(egui::emath::Rot2::from_angle(angle), center);
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn resume_percent(snapshot: &valor_player::PlayerSnapshot) -> Option<u8> {
    if snapshot.state != valor_player::PlaybackState::Buffering
        || snapshot.seek_in_progress || snapshot.retry_in_progress {
        return None;
    }
    let (since, percent) = snapshot.cache_pause?;
    percent.filter(|&p| p < 100 && since.elapsed().as_millis() >= 1500)
}

pub fn buffering_loader(ui: &Ui, viewport: egui::Rect, color: Color32, reduced: bool,
                        snapshot: &valor_player::PlayerSnapshot) {
    let center = viewport.center();
    let radius = cinema_radius(viewport);
    playback_spinner(ui, center, radius, color, reduced);
    if let Some(percent) = resume_percent(snapshot) {
        ui.painter().text(center, egui::Align2::CENTER_CENTER, format!("{percent}%"),
            egui::FontId::proportional(radius * 0.48), Color32::WHITE);
    }
}

pub fn playback_spinner(ui: &Ui, center: Pos2, radius: f32, color: Color32, reduced: bool) {
    ui.ctx().request_repaint();
    let raw = ui.input(|i| i.time);
    // Keep buffering/loading visibly alive across all themes even when Reduce motion is on;
    // calm slow spin instead of a frozen static frame.
    let time = if crate::playback_dialog::vlc_theme(ui.ctx()).is_some() {
        raw * if reduced { 0.65 } else { 1.25 }
    } else if reduced { raw * 0.18 } else { raw };
    draw_arc(ui, center, radius, color, time);
}

#[test]
fn only_prolonged_measured_cache_pauses_show_progress() {
    use valor_player::{PlayerSnapshot, PlaybackState};
    let now = std::time::Instant::now();
    let long = now - std::time::Duration::from_secs(2);
    let mut s = PlayerSnapshot { state: PlaybackState::Buffering, ..Default::default() };
    for (since, value, expected) in [
        (now, Some(34), None), (long, None, None), (long, Some(100), None),
        (long, Some(0), Some(0)), (long, Some(57), Some(57)),
    ] {
        s.cache_pause = Some((since, value));
        assert_eq!(resume_percent(&s), expected);
    }
    s.seek_in_progress = true;
    assert_eq!(resume_percent(&s), None);
    s.seek_in_progress = false;
    s.retry_in_progress = true;
    assert_eq!(resume_percent(&s), None);
    s.retry_in_progress = false;
    s.state = PlaybackState::Playing;
    assert_eq!(resume_percent(&s), None);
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
        assert_eq!(sample(-1.9 * PI, r), 0);
        assert_eq!(sample(0.42, r), 0);
        let thickness = |angle| (0..mask.width()/2).filter(|&d| sample(angle, d as f32) > 40).count();
        assert!(thickness(0.) > thickness(-PI));
    }
}

#[test]
fn cinema_spinner_scales_with_a_readable_minimum() {
    for (height, radius) in [(400., 26.), (720., 720./21.), (1080., 46.), (2160., 46.)] {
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
            draw_arc(ui, center, 36., Color32::RED, time);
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

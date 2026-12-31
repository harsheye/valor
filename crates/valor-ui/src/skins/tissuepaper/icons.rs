use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TissuepaperIcon {
    Play,
    Pause,
    Stop,
    Prev,
    Next,
    Back10,
    Fwd10,
    VolumeHigh,
    VolumeLow,
    VolumeMuted,
    Playlist,
    Loop,
    Shuffle,
    Fullscreen,
    FullscreenExit,
    Subtitles,
    Settings,
    Speed,
    Close,
    Menu,
}

pub fn draw_tissuepaper_icon(
    painter: &Painter,
    center: Pos2,
    size: f32,
    stroke_w: f32,
    color: Color32,
    icon: TissuepaperIcon,
) {
    let asset = match icon {
        TissuepaperIcon::Play => "play",
        TissuepaperIcon::Pause => "pause",
        TissuepaperIcon::Prev => "skip-back",
        TissuepaperIcon::Next => "skip-forward",
        TissuepaperIcon::VolumeHigh => "speaker-simple-high",
        TissuepaperIcon::VolumeLow => "speaker-simple-low",
        TissuepaperIcon::VolumeMuted => "speaker-simple-slash",
        TissuepaperIcon::Playlist => "queue",
        TissuepaperIcon::Fullscreen => "corners-out",
        TissuepaperIcon::FullscreenExit => "corners-in",
        TissuepaperIcon::Subtitles => "subtitles",
        TissuepaperIcon::Settings => "gear-six",
        TissuepaperIcon::Close => "x",
        TissuepaperIcon::Menu => "list",
        TissuepaperIcon::Stop => "stop",
        TissuepaperIcon::Back10 => "transport.rewind_10",
        TissuepaperIcon::Fwd10 => "transport.forward_10",
        TissuepaperIcon::Loop => "repeat",
        TissuepaperIcon::Shuffle => "shuffle",
        TissuepaperIcon::Speed => "speedometer",
    };
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    if crate::icons::paint_asset(painter, rect, asset, color) {
        return;
    }
    let r = size * 0.5;
    let stroke = Stroke::new(stroke_w, color);

    match icon {
        TissuepaperIcon::Play => {
            let pts = vec![
                center + Vec2::new(-r * 0.55, -r * 0.72),
                center + Vec2::new(r * 0.72, 0.0),
                center + Vec2::new(-r * 0.55, r * 0.72),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        TissuepaperIcon::Pause => {
            let bar_w = (size * 0.22).max(2.0);
            let bar_h = size * 0.78;
            let gap = size * 0.20;
            painter.rect_filled(
                Rect::from_center_size(center + Vec2::new(-(gap * 0.5 + bar_w * 0.5), 0.0), Vec2::new(bar_w, bar_h)),
                0.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(center + Vec2::new(gap * 0.5 + bar_w * 0.5, 0.0), Vec2::new(bar_w, bar_h)),
                0.0,
                color,
            );
        }
        TissuepaperIcon::Stop => {
            let s = r * 0.85;
            painter.rect_filled(Rect::from_center_size(center, Vec2::splat(s * 2.0)), 1.0, color);
        }
        TissuepaperIcon::Next => {
            let pts = vec![
                center + Vec2::new(-r * 0.75, -r * 0.68),
                center + Vec2::new(r * 0.25, 0.0),
                center + Vec2::new(-r * 0.75, r * 0.68),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.rect_filled(
                Rect::from_center_size(center + Vec2::new(r * 0.62, 0.0), Vec2::new((size * 0.18).max(2.0), size * 0.72)),
                0.0,
                color,
            );
        }
        TissuepaperIcon::Prev => {
            let pts = vec![
                center + Vec2::new(r * 0.75, -r * 0.68),
                center + Vec2::new(-r * 0.25, 0.0),
                center + Vec2::new(r * 0.75, r * 0.68),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            painter.rect_filled(
                Rect::from_center_size(center + Vec2::new(-r * 0.62, 0.0), Vec2::new((size * 0.18).max(2.0), size * 0.72)),
                0.0,
                color,
            );
        }
        TissuepaperIcon::Back10 | TissuepaperIcon::Fwd10 => {
            let forward = icon == TissuepaperIcon::Fwd10;
            let radius = r * 0.72;
            let start = if forward { -PI * 0.35 } else { PI * 0.35 };
            let end = if forward { PI * 1.35 } else { PI * 0.65 };
            let steps = 22;
            let pts: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let t = i as f32 / steps as f32;
                    let a = start + (end - start) * t;
                    Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
            let a_end = end;
            let tip = Pos2::new(center.x + radius * a_end.cos(), center.y + radius * a_end.sin());
            let tangent = Vec2::new(-a_end.sin(), a_end.cos()) * if forward { 1.0 } else { -1.0 };
            let normal = Vec2::new(tangent.y, -tangent.x);
            let head = r * 0.34;
            painter.add(egui::Shape::convex_polygon(
                vec![tip + tangent * head, tip - normal * head * 0.8, tip + normal * head * 0.8],
                color,
                Stroke::NONE,
            ));
            let txt = "10";
            painter.text(
                center + Vec2::new(0.0, r * 0.10),
                egui::Align2::CENTER_CENTER,
                txt,
                egui::FontId::proportional((size * 0.34).max(6.0)),
                color,
            );
        }
        TissuepaperIcon::VolumeHigh | TissuepaperIcon::VolumeLow => {
            let spk = vec![
                center + Vec2::new(-r * 0.75, -r * 0.28),
                center + Vec2::new(-r * 0.38, -r * 0.28),
                center + Vec2::new(0.0, -r * 0.68),
                center + Vec2::new(0.0, r * 0.68),
                center + Vec2::new(-r * 0.38, r * 0.28),
                center + Vec2::new(-r * 0.75, r * 0.28),
            ];
            painter.add(egui::Shape::convex_polygon(spk, color, Stroke::NONE));
            let waves = if icon == TissuepaperIcon::VolumeHigh { 2 } else { 1 };
            for i in 0..waves {
                let rad = r * (0.55 + i as f32 * 0.34);
                let pts: Vec<Pos2> = (0..=10)
                    .map(|k| {
                        let t = k as f32 / 10.0;
                        let a = -PI * 0.28 + PI * 0.56 * t;
                        Pos2::new(center.x + rad * a.cos(), center.y + rad * a.sin())
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
        TissuepaperIcon::VolumeMuted => {
            let spk = vec![
                center + Vec2::new(-r * 0.75, -r * 0.28),
                center + Vec2::new(-r * 0.38, -r * 0.28),
                center + Vec2::new(0.0, -r * 0.68),
                center + Vec2::new(0.0, r * 0.68),
                center + Vec2::new(-r * 0.38, r * 0.28),
                center + Vec2::new(-r * 0.75, r * 0.28),
            ];
            painter.add(egui::Shape::convex_polygon(spk, color, Stroke::NONE));
            painter.line_segment([center + Vec2::new(r * 0.30, -r * 0.30), center + Vec2::new(r * 0.80, r * 0.30)], stroke);
            painter.line_segment([center + Vec2::new(r * 0.80, -r * 0.30), center + Vec2::new(r * 0.30, r * 0.30)], stroke);
        }
        TissuepaperIcon::Playlist => {
            for i in 0..3 {
                let y = center.y + (i as f32 - 1.0) * r * 0.5;
                painter.line_segment([Pos2::new(center.x - r * 0.75, y), Pos2::new(center.x + r * 0.45, y)], stroke);
            }
            let pts = vec![
                center + Vec2::new(r * 0.45, r * 0.25),
                center + Vec2::new(r * 0.80, r * 0.5),
                center + Vec2::new(r * 0.45, r * 0.75),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        TissuepaperIcon::Loop => {
            let rad = r * 0.62;
            let pts: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = PI * 0.25 + (i as f32 / 20.0) * PI * 1.5;
                    Pos2::new(center.x + rad * a.cos(), center.y + rad * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    center + Vec2::new(rad * 0.2, -rad * 1.1),
                    center + Vec2::new(rad * 0.9, -rad * 0.6),
                    center + Vec2::new(rad * 0.1, -rad * 0.15),
                ],
                color,
                Stroke::NONE,
            ));
        }
        TissuepaperIcon::Shuffle => {
            painter.line_segment([center + Vec2::new(-r * 0.7, -r * 0.45), center + Vec2::new(r * 0.25, r * 0.35)], stroke);
            painter.line_segment([center + Vec2::new(-r * 0.7, r * 0.45), center + Vec2::new(r * 0.25, -r * 0.35)], stroke);
            for (dx, dy) in [(-r * 0.45, 0.0), (r * 0.45, 0.0)] {
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        center + Vec2::new(dx + r * 0.25, dy - r * 0.3),
                        center + Vec2::new(dx + r * 0.55, dy),
                        center + Vec2::new(dx + r * 0.25, dy + r * 0.3),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
        }
        TissuepaperIcon::Fullscreen | TissuepaperIcon::FullscreenExit => {
            let c = r * 0.38;
            let e = r * 0.78;
            let corners = [
                (Vec2::new(-e, -e), Vec2::new(-c, -e), Vec2::new(-e, -c)),
                (Vec2::new(e, -e), Vec2::new(c, -e), Vec2::new(e, -c)),
                (Vec2::new(-e, e), Vec2::new(-c, e), Vec2::new(-e, c)),
                (Vec2::new(e, e), Vec2::new(c, e), Vec2::new(e, c)),
            ];
            for (corner, h, v) in corners {
                painter.line_segment([center + corner, center + h], stroke);
                painter.line_segment([center + corner, center + v], stroke);
            }
        }
        TissuepaperIcon::Subtitles => {
            let rect = Rect::from_center_size(center, Vec2::new(r * 1.6, r * 1.1));
            painter.rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Inside);
            for i in 0..2 {
                let y = rect.center().y + (i as f32 - 0.5) * r * 0.35;
                painter.line_segment(
                    [Pos2::new(rect.left() + r * 0.22, y), Pos2::new(rect.right() - r * (0.22 + i as f32 * 0.2), y)],
                    stroke,
                );
            }
        }
        TissuepaperIcon::Settings => {
            for i in 0..3 {
                let y = center.y + (i as f32 - 1.0) * r * 0.5;
                painter.line_segment([Pos2::new(center.x - r * 0.75, y), Pos2::new(center.x + r * 0.75, y)], stroke);
                let knob_x = center.x + if i == 1 { r * 0.3 } else { -r * 0.25 };
                painter.circle_filled(Pos2::new(knob_x, y), stroke_w * 1.4, color);
            }
        }
        TissuepaperIcon::Speed => {
            let rad = r * 0.68;
            let pts: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = PI + (i as f32 / 14.0) * PI;
                    Pos2::new(center.x + rad * a.cos(), center.y + rad * a.sin() + r * 0.25)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
            painter.line_segment([center + Vec2::new(0.0, r * 0.25), center + Vec2::new(r * 0.45, -r * 0.25)], stroke);
        }
        TissuepaperIcon::Close => {
            painter.line_segment([center + Vec2::new(-r * 0.55, -r * 0.55), center + Vec2::new(r * 0.55, r * 0.55)], stroke);
            painter.line_segment([center + Vec2::new(r * 0.55, -r * 0.55), center + Vec2::new(-r * 0.55, r * 0.55)], stroke);
        }
        TissuepaperIcon::Menu => {
            for i in 0..3 {
                let y = center.y + (i as f32 - 1.0) * r * 0.45;
                painter.line_segment([Pos2::new(center.x - r * 0.7, y), Pos2::new(center.x + r * 0.7, y)], stroke);
            }
        }
    }
}

pub fn draw_tissuepaper_cone(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5;
    let body = vec![
        Pos2::new(c.x - r * 0.62, c.y - r * 0.55),
        Pos2::new(c.x + r * 0.62, c.y - r * 0.55),
        Pos2::new(c.x + r * 0.18, c.y + r * 0.62),
        Pos2::new(c.x - r * 0.18, c.y + r * 0.62),
    ];
    painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
    painter.line_segment(
        [Pos2::new(c.x - r * 0.40, c.y - r * 0.05), Pos2::new(c.x + r * 0.40, c.y - r * 0.05)],
        Stroke::new((r * 0.20).max(1.0), Color32::from_black_alpha(90)),
    );
}

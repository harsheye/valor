use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CinemaIcon {
    Back,
    Flag,
    Play,
    Pause,
    SkipBack10,
    SkipFwd10,
    VolumeHigh,
    VolumeLow,
    VolumeZero,
    VolumeMuted,
    Cast,
    ZoomFill,
    ZoomFit,
    NextEpisode,
    Episodes,
    AudioSubs,
    Speed,
    FullscreenEnter,
    FullscreenExit,
    Check,
    Close,
}

fn arc_points(center: Pos2, radius: f32, start_rad: f32, end_rad: f32, steps: usize) -> Vec<Pos2> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start_rad + (end_rad - start_rad) * t;
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

pub fn draw_icon(
    painter: &Painter,
    center: Pos2,
    size: f32,
    stroke_w: f32,
    color: Color32,
    icon: CinemaIcon,
) {
    let asset = match icon {
        CinemaIcon::Play => "play",
        CinemaIcon::Pause => "pause",
        CinemaIcon::Cast => "screencast",
        CinemaIcon::ZoomFill => "frame-corners",
        CinemaIcon::ZoomFit => "arrows-in-simple",
        CinemaIcon::VolumeLow => "speaker-simple-low",
        CinemaIcon::VolumeZero => "speaker-simple-none",
        CinemaIcon::VolumeHigh => "speaker-simple-high",
        CinemaIcon::VolumeMuted => "speaker-simple-slash",
        CinemaIcon::NextEpisode => "skip-forward",
        CinemaIcon::Episodes => "episodes",
        CinemaIcon::AudioSubs => "subtitles",
        CinemaIcon::FullscreenEnter => "corners-out",
        CinemaIcon::FullscreenExit => "corners-in",
        CinemaIcon::Close => "x",
        CinemaIcon::Back => "arrow-left",
        CinemaIcon::Flag => "flag",
        CinemaIcon::SkipBack10 => "transport.rewind_10",
        CinemaIcon::SkipFwd10 => "transport.forward_10",
        CinemaIcon::Speed => "speedometer",
        CinemaIcon::Check => "check",

    };
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    if crate::icons::paint_asset(painter, rect, asset, color) {
        return;
    }
    let r = size * 0.5;
    let stroke = Stroke::new(stroke_w, color);

    match icon {
        CinemaIcon::Back => {
            let left = center + Vec2::new(-r * 0.65, 0.0);
            let right = center + Vec2::new(r * 0.65, 0.0);
            let top = center + Vec2::new(-r * 0.12, -r * 0.55);
            let bot = center + Vec2::new(-r * 0.12, r * 0.55);
            painter.line_segment([right, left], stroke);
            painter.line_segment([top, left], stroke);
            painter.line_segment([bot, left], stroke);
        }
        CinemaIcon::Flag => {
            let pole_top = center + Vec2::new(-r * 0.42, -r * 0.65);
            let pole_bot = center + Vec2::new(-r * 0.42, r * 0.68);
            painter.line_segment([pole_top, pole_bot], stroke);
            let pts = vec![
                pole_top,
                center + Vec2::new(r * 0.55, -r * 0.55),
                center + Vec2::new(r * 0.35, -r * 0.12),
                center + Vec2::new(r * 0.55, r * 0.15),
                center + Vec2::new(-r * 0.42, r * 0.15),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        CinemaIcon::Play => {
            let pts = vec![
                center + Vec2::new(-r * 0.42, -r * 0.58),
                center + Vec2::new(r * 0.62, 0.0),
                center + Vec2::new(-r * 0.42, r * 0.58),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        CinemaIcon::Pause => {
            let bar_w = (size * 0.20).max(3.0);
            let bar_h = size * 0.62;
            let gap = size * 0.16;
            let left_rect = Rect::from_center_size(
                center + Vec2::new(-(gap * 0.5 + bar_w * 0.5), 0.0),
                Vec2::new(bar_w, bar_h),
            );
            let right_rect = Rect::from_center_size(
                center + Vec2::new(gap * 0.5 + bar_w * 0.5, 0.0),
                Vec2::new(bar_w, bar_h),
            );
            painter.rect_filled(left_rect, 1.0, color);
            painter.rect_filled(right_rect, 1.0, color);
        }
        CinemaIcon::SkipBack10 => {
            let rad = r * 0.72;
            let pts = arc_points(center, rad, -PI * 0.62, PI * 1.15, 22);
            painter.add(egui::Shape::line(pts, stroke));
            let tip = center + Vec2::new(rad * (-PI * 0.62).cos(), rad * (-PI * 0.62).sin());
            painter.line_segment([tip, tip + Vec2::new(-r * 0.24, r * 0.06)], stroke);
            painter.line_segment([tip, tip + Vec2::new(r * 0.06, -r * 0.24)], stroke);
            painter.text(
                center + Vec2::new(0.0, r * 0.06),
                Align2::CENTER_CENTER,
                "10",
                FontId::proportional((size * 0.34).max(9.0)),
                color,
            );
        }
        CinemaIcon::SkipFwd10 => {
            let rad = r * 0.72;
            let pts = arc_points(center, rad, -PI * 0.38, -PI * 2.15, 22);
            painter.add(egui::Shape::line(pts, stroke));
            let tip = center + Vec2::new(rad * (-PI * 0.38).cos(), rad * (-PI * 0.38).sin());
            painter.line_segment([tip, tip + Vec2::new(r * 0.24, r * 0.06)], stroke);
            painter.line_segment([tip, tip + Vec2::new(-r * 0.06, -r * 0.24)], stroke);
            painter.text(
                center + Vec2::new(0.0, r * 0.06),
                Align2::CENTER_CENTER,
                "10",
                FontId::proportional((size * 0.34).max(9.0)),
                color,
            );
        }
        CinemaIcon::VolumeHigh | CinemaIcon::VolumeLow | CinemaIcon::VolumeZero => {
            let cone = vec![
                center + Vec2::new(-r * 0.65, -r * 0.24),
                center + Vec2::new(-r * 0.30, -r * 0.24),
                center + Vec2::new(r * 0.08, -r * 0.56),
                center + Vec2::new(r * 0.08, r * 0.56),
                center + Vec2::new(-r * 0.30, r * 0.24),
                center + Vec2::new(-r * 0.65, r * 0.24),
            ];
            painter.add(egui::Shape::closed_line(cone, stroke));
            let w1 = arc_points(center + Vec2::new(r * 0.14, 0.0), r * 0.30, -0.7, 0.7, 8);
            let w2 = arc_points(center + Vec2::new(r * 0.14, 0.0), r * 0.54, -0.75, 0.75, 10);
            painter.add(egui::Shape::line(w1, stroke));
            painter.add(egui::Shape::line(w2, stroke));
        }
        CinemaIcon::VolumeMuted => {
            let cone = vec![
                center + Vec2::new(-r * 0.65, -r * 0.24),
                center + Vec2::new(-r * 0.30, -r * 0.24),
                center + Vec2::new(r * 0.08, -r * 0.56),
                center + Vec2::new(r * 0.08, r * 0.56),
                center + Vec2::new(-r * 0.30, r * 0.24),
                center + Vec2::new(-r * 0.65, r * 0.24),
            ];
            painter.add(egui::Shape::closed_line(cone, stroke));
            let x1 = center + Vec2::new(r * 0.28, -r * 0.26);
            let x2 = center + Vec2::new(r * 0.72, r * 0.26);
            let x3 = center + Vec2::new(r * 0.72, -r * 0.26);
            let x4 = center + Vec2::new(r * 0.28, r * 0.26);
            painter.line_segment([x1, x2], stroke);
            painter.line_segment([x3, x4], stroke);
        }
        CinemaIcon::Cast => {
            let screen = Rect::from_center_size(center + Vec2::new(0.0, -r * 0.10), Vec2::new(r * 1.25, r * 0.82));
            painter.rect_stroke(screen, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([
                center + Vec2::new(-r * 0.22, r * 0.56),
                center + Vec2::new(r * 0.22, r * 0.56),
            ], stroke);
            let arc = arc_points(center + Vec2::new(-r * 0.53, r * 0.48), r * 0.48, -PI * 0.05, -PI * 0.45, 8);
            painter.add(egui::Shape::line(arc, stroke));
            let arc = arc_points(center + Vec2::new(-r * 0.53, r * 0.48), r * 0.29, -PI * 0.05, -PI * 0.45, 8);
            painter.add(egui::Shape::line(arc, stroke));
            painter.circle_filled(center + Vec2::new(-r * 0.52, r * 0.48), stroke_w.max(1.5), color);
        }
        CinemaIcon::NextEpisode => {
            let tri = vec![
                center + Vec2::new(-r * 0.52, -r * 0.48),
                center + Vec2::new(r * 0.22, 0.0),
                center + Vec2::new(-r * 0.52, r * 0.48),
            ];
            painter.add(egui::Shape::closed_line(tri, stroke));
            painter.line_segment(
                [
                    center + Vec2::new(r * 0.44, -r * 0.48),
                    center + Vec2::new(r * 0.44, r * 0.48),
                ],
                stroke,
            );
        }
        CinemaIcon::Episodes => {
            let front = Rect::from_min_max(
                center + Vec2::new(-r * 0.62, -r * 0.22),
                center + Vec2::new(r * 0.36, r * 0.52),
            );
            painter.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.40, -r * 0.44),
                    center + Vec2::new(r * 0.56, -r * 0.44),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(r * 0.56, -r * 0.44),
                    center + Vec2::new(r * 0.56, r * 0.30),
                ],
                stroke,
            );
        }
        CinemaIcon::AudioSubs => {
            let box_rect = Rect::from_center_size(center, Vec2::new(size * 0.78, size * 0.58));
            painter.rect_stroke(box_rect, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.44, -r * 0.08),
                    center + Vec2::new(r * 0.14, -r * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(-r * 0.44, r * 0.18),
                    center + Vec2::new(r * 0.44, r * 0.18),
                ],
                stroke,
            );
        }
        CinemaIcon::Speed => {
            let arc = arc_points(center + Vec2::new(0.0, r * 0.16), r * 0.68, PI * 1.05, PI * 1.95, 18);
            painter.add(egui::Shape::line(arc, stroke));
            let hub = center + Vec2::new(0.0, r * 0.26);
            painter.line_segment([hub, center + Vec2::new(r * 0.38, -r * 0.24)], stroke);
            painter.circle_filled(hub, stroke_w * 0.7, color);
        }
        CinemaIcon::FullscreenEnter | CinemaIcon::ZoomFill => {
            let d = r * 0.62;
            let arm = r * 0.30;
            painter.line_segment([center + Vec2::new(-d, -d + arm), center + Vec2::new(-d, -d)], stroke);
            painter.line_segment([center + Vec2::new(-d, -d), center + Vec2::new(-d + arm, -d)], stroke);
            painter.line_segment([center + Vec2::new(d - arm, -d), center + Vec2::new(d, -d)], stroke);
            painter.line_segment([center + Vec2::new(d, -d), center + Vec2::new(d, -d + arm)], stroke);
            painter.line_segment([center + Vec2::new(-d, d - arm), center + Vec2::new(-d, d)], stroke);
            painter.line_segment([center + Vec2::new(-d, d), center + Vec2::new(-d + arm, d)], stroke);
            painter.line_segment([center + Vec2::new(d - arm, d), center + Vec2::new(d, d)], stroke);
            painter.line_segment([center + Vec2::new(d, d), center + Vec2::new(d, d - arm)], stroke);
        }
        CinemaIcon::FullscreenExit | CinemaIcon::ZoomFit => {
            let d = r * 0.22;
            let arm = r * 0.38;
            painter.line_segment([center + Vec2::new(-d - arm, -d), center + Vec2::new(-d, -d)], stroke);
            painter.line_segment([center + Vec2::new(-d, -d), center + Vec2::new(-d, -d - arm)], stroke);
            painter.line_segment([center + Vec2::new(d + arm, -d), center + Vec2::new(d, -d)], stroke);
            painter.line_segment([center + Vec2::new(d, -d), center + Vec2::new(d, -d - arm)], stroke);
            painter.line_segment([center + Vec2::new(-d - arm, d), center + Vec2::new(-d, d)], stroke);
            painter.line_segment([center + Vec2::new(-d, d), center + Vec2::new(-d, d + arm)], stroke);
            painter.line_segment([center + Vec2::new(d + arm, d), center + Vec2::new(d, d)], stroke);
            painter.line_segment([center + Vec2::new(d, d), center + Vec2::new(d, d + arm)], stroke);
        }
        CinemaIcon::Check => {
            let p1 = center + Vec2::new(-r * 0.50, r * 0.05);
            let p2 = center + Vec2::new(-r * 0.12, r * 0.44);
            let p3 = center + Vec2::new(r * 0.54, -r * 0.42);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        CinemaIcon::Close => {
            let d = r * 0.45;
            painter.line_segment(
                [center + Vec2::new(-d, -d), center + Vec2::new(d, d)],
                stroke,
            );
            painter.line_segment(
                [center + Vec2::new(d, -d), center + Vec2::new(-d, d)],
                stroke,
            );
        }
    }
}

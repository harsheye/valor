use egui::{
    vec2, Align2, Button, Color32, Context, Frame, Id, Modal, Rect, RichText, Sense, Stroke, Ui,
};
use std::time::Duration;

pub(super) const RED: Color32 = Color32::from_rgb(229, 9, 20);
pub(super) const SECONDARY: Color32 = Color32::from_gray(189);
pub(super) const DELAY: Duration = Duration::from_millis(350);

pub(super) fn dialog(id: Id) -> Modal {
    Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(182))
        .frame(
            Frame::new()
                .fill(Color32::from_gray(24))
                .inner_margin(24)
                .stroke(Stroke::new(1., Color32::from_gray(55)))
                .corner_radius(14),
        )
}

pub(super) fn width(ctx: &Context, max: f32) -> f32 {
    (ctx.content_rect().width() - 76.).clamp(200., max)
}

pub(super) fn header(ui: &mut Ui, title: &str, warning: bool) -> bool {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 40.), Sense::hover());
    let center = row.left_center() + vec2(19., 0.);
    let painter = ui.painter();
    painter.circle_filled(center, 19., Color32::from_rgb(65, 24, 28));
    let ink = Stroke::new(1.8, Color32::from_rgb(255, 77, 86));
    painter.circle_stroke(center, 10., ink);
    if warning {
        painter.line_segment([center - vec2(0., 5.), center + vec2(0., 1.)], ink);
        painter.circle_filled(center + vec2(0., 5.), 1.3, ink.color);
    } else {
        painter.add(egui::epaint::EllipseShape::stroke(
            center,
            vec2(4.5, 10.),
            ink,
        ));
        painter.line_segment([center - vec2(10., 0.), center + vec2(10., 0.)], ink);
    }
    let font = egui::FontId::proportional(if width < 310. { 17. } else { 23. });
    let label =
        valor_ui::ui_helpers::truncate_text_exact(painter, title, font.clone(), width - 90.);
    painter.text(
        center + vec2(31., 0.),
        Align2::LEFT_CENTER,
        label,
        font,
        Color32::WHITE,
    );
    close_icon(ui, row)
}

fn close_icon(ui: &Ui, row: Rect) -> bool {
    let painter = ui.painter();
    let close = row.right_center() - vec2(16., 0.);
    let response = ui.interact(
        Rect::from_center_size(close, vec2(34., 34.)),
        ui.scope_id().with("dismiss"),
        Sense::click(),
    );
    painter.circle_filled(
        close,
        16.,
        Color32::from_gray(if response.hovered() || response.has_focus() {
            66
        } else {
            39
        }),
    );
    let xs = Stroke::new(1.7, Color32::WHITE);
    painter.line_segment([close + vec2(-4.5, -4.5), close + vec2(4.5, 4.5)], xs);
    painter.line_segment([close + vec2(4.5, -4.5), close + vec2(-4.5, 4.5)], xs);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Close (Esc)")
        .clicked()
}

pub(super) fn button(label: &str, primary: bool, width: f32) -> Button<'static> {
    Button::new(
        RichText::new(label.to_owned())
            .size(14.)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(if primary { RED } else { Color32::from_gray(49) })
    .stroke(Stroke::NONE)
    .corner_radius(7)
    .min_size(vec2(width, 40.))
}

pub(super) fn pending(ctx: &Context, label: &str, reduced: bool) -> bool {
    let mut cancel = false;
    let t = ctx.input(|i| i.time) as f32;
    let screen = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        Id::unique("stream_check_dim"),
    ))
    .rect_filled(screen, 0., Color32::from_black_alpha(145));

    egui::Area::new(Id::unique("stream_check_status"))
        .anchor(Align2::CENTER_CENTER, [0., 0.])
        .movable(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let w = width(ctx, 420.);
            let frame_resp = Frame::new()
                .fill(Color32::from_rgba_unmultiplied(15, 15, 19, 248))
                .corner_radius(16)
                .inner_margin(egui::Margin::symmetric(20, 18))
                .stroke(Stroke::new(
                    1.,
                    Color32::from_rgba_unmultiplied(229, 9, 20, 95),
                ))
                .shadow(egui::Shadow {
                    offset: [0, 16],
                    blur: 36,
                    spread: 2,
                    color: Color32::from_black_alpha(165),
                })
                .show(ui, |ui| {
                    ui.set_width((w - 40.).max(220.));
                    let (row, _) = ui.allocate_exact_size(vec2((w - 40.).max(220.), 42.), Sense::hover());
                    valor_ui::spinner::playback_spinner(
                        ui,
                        row.left_center() + vec2(18., 0.),
                        15.,
                        RED,
                        reduced,
                    );
                    ui.painter().text(
                        row.left_center() + vec2(46., -9.),
                        Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(16.),
                        Color32::WHITE,
                    );
                    ui.painter().text(
                        row.left_center() + vec2(46., 11.),
                        Align2::LEFT_CENTER,
                        "Resolving mirror and reading archive index · Esc to cancel",
                        egui::FontId::proportional(11.5),
                        Color32::from_gray(165),
                    );
                    cancel = close_icon(ui, row);
                    ui.add_space(12.);
                    let (bar_track, _) = ui.allocate_exact_size(vec2((w - 40.).max(220.), 4.), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(bar_track, 2., Color32::from_white_alpha(22));
                    if !reduced && bar_track.width() > 24. {
                        let phase = (t * 0.78) % 1.0;
                        let seg_w = bar_track.width() * 0.36;
                        let x0 = bar_track.left() + (bar_track.width() + seg_w) * phase - seg_w;
                        let seg = Rect::from_min_max(
                            egui::pos2(x0.max(bar_track.left()), bar_track.top()),
                            egui::pos2((x0 + seg_w).min(bar_track.right()), bar_track.bottom()),
                        );
                        if seg.width() > 1. {
                            p.rect_filled(seg, 2., RED);
                        }
                    }
                });
            let _ = frame_resp;
        });
    if !reduced {
        ctx.request_repaint_after(Duration::from_millis(32));
    }
    cancel || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

pub(super) fn error_actions(ui: &mut Ui, message: &str) -> (bool, bool) {
    ui.label(RichText::new(message).size(15.).color(SECONDARY));
    ui.add_space(8.);
    ui.horizontal_wrapped(|ui| {
        let edit = ui.add(button("Edit links", true, 118.)).clicked();
        let cancel = ui.add(button("Dismiss", false, 100.)).clicked();
        (edit, cancel)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checking_link_close_icon_cancels() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 400.));
        // Top-right anchored pill: close icon sits near right edge - 46, top + 45.
        let pos = egui::pos2(screen.right() - 46., screen.top() + 45.);
        let mut cancelled = false;
        for frame in 0..6 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame >= 4 {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frame == 4,
                    modifiers: Default::default(),
                });
            }
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    cancelled |= pending(ui.ctx(), "Checking link", false);
                },
            );
            out.textures_delta.clear();
            assert_eq!(cancelled, frame == 5);
        }
    }

    #[test]
    fn stream_error_and_pending_controls_fit_compact_windows() {
        for width in [360., 960.] {
            for error in [true, false] {
                let ctx = Context::default();
                let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 400.));
                for frame in 0..4 {
                    let mut out = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            time: Some(frame as f64 * 0.25),
                            ..Default::default()
                        },
                        |ui| {
                            if error {
                                dialog(Id::unique("network_contents")).show(ui.ctx(), |ui| {
                                    ui.set_width(super::width(ui.ctx(), 420.));
                                    header(ui, "Stream unavailable", true);
                                    error_actions(ui, valor_player::remote_zip::ACCESS_DENIED);
                                });
                            } else {
                                pending(ui.ctx(), "Checking link", true);
                            }
                        },
                    );
                    out.textures_delta.clear();
                    if frame == 3 {
                        let expected: &[&str] = if error {
                            &["Edit links", "Dismiss"]
                        } else {
                            assert!(!out.shapes.iter().any(|s| matches!(&s.shape,
                                egui::Shape::Text(t) if t.galley.text() == "Cancel")));
                            assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                                egui::Shape::Mesh(m) if m.calc_bounds().top() < screen.center().y)));
                            &["Checking link"]
                        };
                        for &label in expected {
                            assert!(out.shapes.iter().any(|shape| matches!(&shape.shape,
                                egui::Shape::Text(t) if t.galley.text() == label
                                && screen.contains_rect(Rect::from_min_size(t.pos, t.galley.size()))
                            )), "{label} at {width}");
                        }
                    }
                }
            }
        }
    }
}

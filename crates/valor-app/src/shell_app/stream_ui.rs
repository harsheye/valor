use egui::{
    vec2, Align2, Button, Color32, Context, Frame, Id, Modal, Rect, RichText, Sense, Stroke, Ui,
};


pub(super) const RED: Color32 = Color32::from_rgb(229, 9, 20);
pub(super) const SECONDARY: Color32 = Color32::from_gray(189);


pub(super) fn dialog(id: Id) -> Modal {
    Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(196))
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(16, 16, 20))
                .inner_margin(24)
                .stroke(Stroke::new(1., Color32::from_white_alpha(28)))
                .corner_radius(18)
                .shadow(egui::Shadow {
                    offset: [0, 22],
                    blur: 52,
                    spread: 2,
                    color: Color32::from_black_alpha(180),
                }),
        )
}

pub(super) fn reduced_motion(state: &valor_ui::shell_state::ShellState) -> bool {
    state.settings_reduce_motion || state.settings.prefers_reduced_motion
}

// Loading, selection and recovery share one layer and one opening clock.
// Move the actual modal so the close target travels with the artwork.
pub(super) fn contents<T>(
    parent: &Ui,
    reduced: bool,
    content: impl FnOnce(&mut Ui) -> T,
) -> egui::containers::ModalResponse<T> {
    let id = Id::unique("network_contents");
    let progress = valor_ui::motion::popup(parent, id.with("enter"), reduced);
    let offset = vec2(0., 14. * (1. - progress));
    let mut modal = dialog(id);
    modal.area = modal.area.fade_in(false)
        .anchor(Align2::CENTER_CENTER, offset);
    modal.backdrop_color = modal.backdrop_color.gamma_multiply(progress);
    modal.frame = modal.frame.map(|frame| frame.multiply_with_opacity(progress));
    modal.show(parent.ctx(), |ui| {
        ui.multiply_opacity(progress);
        ui.spacing_mut().item_spacing = vec2(8., 10.);
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        let result = content(ui);
        // An anchored Area starts with its previous size. Measure the new
        // contents before displaying a transition between different heights.
        let ctx = ui.ctx();
        let target = ctx.content_rect().center() + offset;
        if ctx.current_pass_index() == 0 && ui.min_rect().center().distance(target) > 1. {
            ctx.request_discard("Center resized stream dialog");
        }
        result
    })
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
    let close = row.right_center() - vec2(15., 0.);
    let response = ui.interact(
        Rect::from_center_size(close, vec2(30., 30.)),
        ui.scope_id().with("dismiss"),
        Sense::click(),
    );
    painter.circle_filled(
        close,
        14.,
        Color32::from_white_alpha(if response.hovered() || response.has_focus() {
            38
        } else {
            18
        }),
    );
    let xs = Stroke::new(1.6, Color32::from_white_alpha(230));
    painter.line_segment([close + vec2(-4.2, -4.2), close + vec2(4.2, 4.2)], xs);
    painter.line_segment([close + vec2(4.2, -4.2), close + vec2(-4.2, 4.2)], xs);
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

fn issue_body(ui: &mut Ui, message: &str, host: &str, reason: Option<&str>) -> bool {
    let w = ui.available_width();
    let (hdr, _) = ui.allocate_exact_size(vec2(w, 46.), Sense::hover());
    let badge_c = hdr.left_center() + vec2(20., 0.);
    let badge_r = Rect::from_center_size(badge_c, vec2(40., 40.));
    ui.painter().rect_filled(
        badge_r,
        egui::CornerRadius::same(12),
        Color32::from_rgba_unmultiplied(229, 45, 55, 44),
    );
    ui.painter().rect_stroke(
        badge_r,
        egui::CornerRadius::same(12),
        Stroke::new(1., Color32::from_rgba_unmultiplied(255, 110, 90, 95)),
        egui::StrokeKind::Inside,
    );
    let warn_ink = Stroke::new(1.7, Color32::from_rgb(255, 128, 108));
    ui.painter().circle_stroke(badge_c, 9.5, warn_ink);
    ui.painter().line_segment([badge_c - vec2(0., 4.5), badge_c + vec2(0., 1.2)], warn_ink);
    ui.painter().circle_filled(badge_c + vec2(0., 4.6), 1.1, warn_ink.color);

    let close = close_icon(ui, hdr);
    let tx = badge_r.right() + 14.;
    let font = egui::FontId::proportional(if w < 280. { 16. } else { 20. });
    let heading = valor_ui::ui_helpers::truncate_text_exact(
        ui.painter(), "Stream unavailable", font.clone(), (w - 90.).max(50.),
    );
    ui.painter().text(
        egui::pos2(tx, hdr.center().y - 10.),
        Align2::LEFT_CENTER,
        heading,
        font,
        Color32::WHITE,
    );
    use valor_player::remote_zip;
    let status_pill = if let Some(reason) = reason {
        reason
    } else if let Some(title) = ["VAL-117","VAL-118","VAL-119","VAL-120"].into_iter()
        .map(valor_ui::playback_dialog::explain).find(|(_,_,help)| *help == message).map(|(_,title,_)| title) {
        title
    } else if message == remote_zip::UNSUPPORTED {
        "Unsupported file"
    } else if message.contains("ZIP") || message.contains("archive") || message.contains("compression") {
        "Archive issue"
    } else if message == remote_zip::WEB_PAGE {
        "Browser page"
    } else if message == remote_zip::HOTLINK {
        "External playback blocked"
    } else if message == remote_zip::LIMIT {
        "Transfer limit"
    } else if message == remote_zip::LINK_GONE {
        "File unavailable"
    } else if message.to_ascii_lowercase().contains("permission")
        || message.to_ascii_lowercase().contains("sign in")
    {
        "Access denied"
    } else if message.to_ascii_lowercase().contains("expired")
        || message.to_ascii_lowercase().contains("gone")
        || message.to_ascii_lowercase().contains("removed")
    {
        "404 · Link expired"
    } else {
        "Connection error"
    };
    let pf = egui::FontId::proportional(10.5);
    let pcol = Color32::from_rgb(255, 148, 122);
    let status_pill = valor_ui::ui_helpers::truncate_text_exact(
        ui.painter(), status_pill, pf.clone(), (w - 103.).max(48.),
    );
    let pg = ui.painter().layout_no_wrap(status_pill.clone(), pf.clone(), pcol);
    let pr = Rect::from_min_size(
        egui::pos2(tx, hdr.center().y + 4.),
        vec2(pg.size().x + 14., 18.),
    );
    ui.painter().rect_filled(pr, egui::CornerRadius::same(9), Color32::from_rgba_unmultiplied(245, 110, 68, 34));
    ui.painter().rect_stroke(
        pr,
        egui::CornerRadius::same(9),
        Stroke::new(1., Color32::from_rgba_unmultiplied(245, 130, 88, 90)),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(pr.center(), Align2::CENTER_CENTER, status_pill, pf, pcol);

    ui.add_space(10.);
    ui.label(
        RichText::new(message)
            .size(13.5)
            .color(Color32::from_gray(182)),
    );

    if !host.trim().is_empty() {
        ui.add_space(8.);
        let (chip, _) = ui.allocate_exact_size(vec2(w, 38.), Sense::hover());
        let p = ui.painter();
        p.rect_filled(chip, egui::CornerRadius::same(10), Color32::from_rgb(24, 24, 30));
        p.rect_stroke(
            chip,
            egui::CornerRadius::same(10),
            Stroke::new(1., Color32::from_white_alpha(20)),
            egui::StrokeKind::Inside,
        );
        let gc = chip.left_center() + vec2(20., 0.);
        let gs = Stroke::new(1.2, Color32::from_gray(155));
        p.circle_stroke(gc, 6.5, gs);
        p.line_segment([gc - vec2(6.5, 0.), gc + vec2(6.5, 0.)], gs);
        p.add(egui::Shape::ellipse_stroke(gc, vec2(3.1, 6.5), gs));
        let hf = egui::FontId::proportional(12.5);
        let ht = valor_ui::ui_helpers::truncate_text_exact(p, host, hf.clone(), (w - 48.).max(80.));
        p.text(
            chip.left_center() + vec2(36., 0.),
            Align2::LEFT_CENTER,
            ht,
            hf,
            Color32::from_gray(205),
        );
    }

    ui.add_space(14.);
    close
}

pub(super) fn error_dialog(ui: &mut Ui, message: &str, host: &str) -> (bool, bool, bool, bool) {
    let w = width(ui.ctx(), 460.);
    ui.set_width(w);
    let close = issue_body(ui, message, host, None);
    let mut retry = false;
    let mut paste_new = false;
    let mut edit = false;
    ui.allocate_ui_with_layout(vec2(w, 36.), egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true), |ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let retry_btn = Button::new(
            RichText::new("Retry").size(13.5).strong().color(Color32::WHITE),
        )
        .fill(RED)
        .stroke(Stroke::NONE)
        .corner_radius(9)
        .min_size(vec2(72., 36.));
        if ui.add(retry_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            retry = true;
        }
        let edit_btn = Button::new(
            RichText::new("Edit links").size(13.5).color(Color32::WHITE),
        )
        .fill(Color32::from_rgb(38, 38, 46))
        .stroke(Stroke::new(1., Color32::from_white_alpha(26)))
        .corner_radius(9)
        .min_size(vec2(84., 36.));
        if ui.add(edit_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            edit = true;
        }
        let paste_btn = Button::new(
            RichText::new("Paste new link").size(13.5).color(Color32::WHITE),
        )
        .fill(Color32::from_rgb(38, 38, 46))
        .stroke(Stroke::new(1., Color32::from_white_alpha(26)))
        .corner_radius(9)
        .min_size(vec2(104., 36.));
        if ui.add(paste_btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            paste_new = true;
        }
    });
    (retry, paste_new, edit, close)
}

pub(super) enum Recovery<'a> {
    Retry,
    Browser(&'a mut dyn FnMut()),
    Back,
}

/// Only show the public explanation, never a raw backend message or signed URL.
pub(super) fn remote_issue(
    parent: &Ui,
    reduced: bool,
    raw: &str,
    mut recovery: Recovery<'_>,
) -> Option<valor_ui::playback_dialog::Choice> {
    use valor_ui::playback_dialog::{explain, Choice};
    let (code, title, help) = explain(raw);
    let modal = contents(parent, reduced, |ui| {
        ui.set_width(width(ui.ctx(), 540.));
        let close = issue_body(ui, help, "", Some(title));
        let mut choice = close.then_some(Choice::Back);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            match &mut recovery {
                Recovery::Retry => {
                    if ui.add(button("Retry", true, 84.)).clicked() {
                        choice = Some(Choice::Retry);
                    }
                }
                Recovery::Browser(open) => {
                    if ui.add(button("Open in browser", true, 136.)).clicked() {
                        open();
                    }
                }
                Recovery::Back => {}
            }
            if ui.add(button("Go back", matches!(recovery, Recovery::Back), 88.)).clicked() {
                choice = Some(Choice::Back);
            }
            ui.colored_label(SECONDARY, code);
        });
        choice
    });
    if modal.should_close() { Some(Choice::Back) } else { modal.inner }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loading_and_error_share_one_entrance_and_reduced_motion_skips_it() {
        for reduced in [false, true] {
            let ctx = Context::default();
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 720.));
            let mut heights = Vec::new();
            for (frame, time) in [0., 0.03, 0.12, 0.23, 0.32, 0.42].into_iter().enumerate() {
                let mut painted = Rect::NOTHING;
                let mut out = ctx.run_ui(egui::RawInput {
                    time: Some(time), screen_rect: Some(screen), ..Default::default()
                }, |ui| {
                    let modal = contents(ui, reduced, |ui| {
                        match frame {
                            2 | 3 => {
                                error_dialog(ui, valor_player::remote_zip::WEB_PAGE, "example.org");
                                ui.hyperlink_to("Open file page in browser", "https://example.org");
                            }
                            _ => {
                                super::super::network::selector::show_loading(ui, frame != 5, reduced);
                            }
                        }
                        painted = ui.min_rect();
                    });
                    assert_eq!(modal.response.layer_id.id, Id::unique("network_contents"));
                });
                out.textures_delta.clear();
                let delta = painted.center() - screen.center();
                assert!(delta.x.abs() < 1., "{frame}: {painted:?}");
                if reduced || frame >= 3 {
                    assert!(delta.y.abs() < 1., "{frame}: {painted:?}");
                } else {
                    assert!((0.0..=14.5).contains(&delta.y));
                }
                heights.push(painted.height());
            }
            assert!(heights[2] < heights[1] - 80.);
            assert_eq!(heights[2], heights[3]);
            assert_eq!(heights[4], heights[1]);
        }
    }

    #[test]
    fn remote_recovery_dispatches_only_the_selected_action() {
        use valor_ui::playback_dialog::Choice;
        for label in ["Open in browser", "Retry", "Go back"] {
            let ctx = Context::default();
            let mut opened = 0;
            let mut pos = egui::Pos2::ZERO;
            for frame in 0..5 {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 400.))),
                    ..Default::default()
                };
                if frame >= 3 {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: frame == 3,
                        modifiers: Default::default(),
                    });
                }
                let mut choice = None;
                let mut out = ctx.run_ui(input, |ui| {
                    let mut launch = || opened += 1;
                    let recovery = match label {
                        "Retry" => Recovery::Retry,
                        "Open in browser" => Recovery::Browser(&mut launch),
                        _ => Recovery::Back,
                    };
                    choice = remote_issue(ui, true, "VAL-114 https://example.org/?token=secret", recovery);
                });
                out.textures_delta.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        assert!(!t.galley.text().contains("secret"));
                        if t.galley.text() == label {
                            pos = t.pos + t.galley.size() * 0.5;
                        }
                    }
                }
                assert_eq!(opened, i32::from(frame == 4 && label == "Open in browser"));
                assert_eq!(matches!(choice, Some(Choice::Retry)), frame == 4 && label == "Retry");
                assert_eq!(matches!(choice, Some(Choice::Back)), frame == 4 && label == "Go back");
            }
        }
    }

    #[test]
    fn skeleton_close_icon_cancels() {
        let ctx = Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(640., 400.));
        let mut pos = screen.center();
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
                    contents(ui, false, |ui| {
                        cancelled |= super::super::network::selector::show_loading(ui, true, false);
                    });
                },
            );
            out.textures_delta.clear();
            if frame == 2 {
                pos = out.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Circle(c) if c.radius == 14. => Some(c.center),
                    _ => None,
                }).expect("visible close icon");
                assert!(screen.contains(pos));
            }
            assert_eq!(cancelled, frame == 5);
        }
    }

    #[test]
    fn access_denied_centers_on_first_paste_and_retry_for_direct_and_zip() {
        for direct in [true, false] {
            let ctx = Context::default();
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1120., 760.));
            let mut last_error = None;
            for frame in 0..6 {
                let loading = frame % 3 == 0;
                let mut body = Rect::NOTHING;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.3),
                    ..Default::default()
                }, |ui| {
                    contents(ui, false, |ui| {
                        if loading {
                            super::super::network::selector::show_loading(ui, direct, false);
                        } else {
                            error_dialog(ui, valor_player::remote_zip::ACCESS_DENIED,
                                "0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com");
                        }
                        body = ui.min_rect();
                    });
                });
                out.textures_delta.clear();
                if !loading {
                    assert!(body.center().distance(screen.center()) < 1., "{body:?}");
                    assert!(body.height() < 250. && body.width() <= 461., "{body:?}");
                    if let Some(previous) = last_error {
                        assert_eq!(body, previous);
                    }
                    last_error = Some(body);
                    for label in ["Access denied", "Retry", "Edit links", "Paste new link"] {
                        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                            egui::Shape::Text(t) if t.galley.text() == label &&
                            body.expand(1.).contains_rect(Rect::from_min_size(t.pos, t.galley.size()))
                        )), "{label} missing on frame {frame}");
                    }
                }
            }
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
                                contents(ui, false, |ui| {
                                    ui.spacing_mut().item_spacing.y = 10.;
                                    error_dialog(ui, valor_player::remote_zip::ACCESS_DENIED, "example.org");
                                    assert!(ui.min_rect().height() < 260.);
                                });
                            } else {
                                contents(ui, false, |ui| {
                                    super::super::network::selector::show_loading(ui, false, true);
                                });
                            }
                        },
                    );
                    out.textures_delta.clear();
                    if frame == 3 {
                        let expected: &[&str] = if error {
                            &["Retry", "Edit links", "Paste new link"]
                        } else {
                            assert!(!out.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Text(_))));
                            &[]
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

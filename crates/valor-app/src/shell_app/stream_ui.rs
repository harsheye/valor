use egui::{
    vec2, Align2, Button, Color32, Context, Frame, Id, Modal, Rect, RichText, Sense, Stroke, Ui,
};


pub(super) const RED: Color32 = valor_ui::media_pages::NETFLIX_RED;
pub(super) const SECONDARY: Color32 = Color32::from_gray(189);


pub(super) fn dialog(id: Id) -> Modal {
    Modal::new(id)
        .backdrop_color(Color32::from_black_alpha(212))
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(0x14, 0x14, 0x14))
                .inner_margin(24)
                .stroke(Stroke::new(1., Color32::from_white_alpha(30)))
                .corner_radius(6)
                .shadow(egui::Shadow {
                    offset: [0, 22],
                    blur: 52,
                    spread: 2,
                    color: Color32::from_black_alpha(195),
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
    modal.frame = modal.frame.map(|frame| frame.corner_radius(22).multiply_with_opacity(progress));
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
    .fill(if primary { RED } else { Color32::from_rgb(0x26, 0x26, 0x26) })
    .stroke(Stroke::NONE)
    .corner_radius(4)
    .min_size(vec2(width, 40.))
}

pub(super) fn stream_background(ui:&Ui, bg:egui::layers::ShapeIdx) {
    let rect=ui.min_rect().expand(24.);
    ui.painter().set(bg,valor_ui::ui_kit::dialog_surface(ui.ctx(),rect,20.));
}

pub(super) fn stream_header(ui:&mut Ui, title:&str, failed:bool)->bool{
    let w=ui.available_width();
    let compact=ui.ctx().content_rect().height()<if failed {510.}else{640.};
    let h=if compact{48.}else if failed{148.}else{120.};
    if !compact {ui.add_space(14.);}
    let (row,_)=ui.allocate_exact_size(vec2(w,h),Sense::hover());
    let close=close_icon(ui,Rect::from_min_size(row.min,vec2(w,28.)));
    let p=ui.painter();
    let monitor=Rect::from_center_size(row.center()-vec2(0.,5.),vec2(h*1.42,h*0.86));
    let rose=Color32::from_rgb(233,116,139);
    let stroke=Stroke::new(if compact{2.}else{3.},rose);
    p.rect(monitor,10,Color32::from_rgb(14,12,13),Stroke::new(1.,rose),egui::StrokeKind::Inside);
    let c=monitor.center();
    let d=h*0.13;
    p.add(egui::Shape::closed_line(vec![c+vec2(-d*0.7,-d),c+vec2(d,0.),c+vec2(-d*0.7,d)],stroke));
    if failed {p.line_segment([c+vec2(-d,d)*1.7,c+vec2(d,-d)*1.7],stroke);}
    p.rect_filled(Rect::from_center_size(row.center_bottom()-vec2(0.,2.),vec2(h*0.58,4.)),2,rose);
    if !compact {ui.add_space(20.);}
    ui.vertical_centered(|ui|{
        ui.label(RichText::new(title).strong().size(if w<300.{18.}else if compact{22.}else{29.}).color(Color32::WHITE));
    });
    close
}

fn issue_body(ui:&mut Ui,message:&str,host:&str,reason:Option<&str>)->bool{
    ui.spacing_mut().item_spacing.y=6.;
    let denied=message==valor_player::remote_zip::ACCESS_DENIED;
    let close=stream_header(ui,reason.unwrap_or("Can’t play this stream"),true);
    ui.vertical_centered(|ui|{
        let detail=if denied{"The provider denied access to this link."}else{message};
        let msg=ui.label(RichText::new(detail).size(if ui.available_width()>480. {16.} else {13.5}).color(Color32::from_gray(215)));
        if !host.is_empty(){msg.on_hover_text(format!("{host}\n{message}"));}
    });
    ui.add_space(5.);
    close
}

pub(super) fn error_dialog(ui:&mut Ui,message:&str,host:&str)->(bool,bool,bool,bool){
    let w=width(ui.ctx(),if ui.ctx().content_rect().height()<510.{460.}else{610.});
    ui.set_width(w);
    let bg=ui.painter().add(egui::Shape::Noop);
    let close=issue_body(ui,message,host,None);
    let mut retry=false;
    let mut edit=false;
    let paste=ui.vertical_centered(|ui|{
        let wide=ui.ctx().content_rect().height()>=510.;
        if wide { ui.add_space(10.); }
        ui.add(button("Paste new link",true,w.min(256.)).fill(Color32::from_rgb(198,40,34)).corner_radius(26).min_size(vec2(w.min(256.),if wide{52.}else{40.}))).clicked()
    }).inner;
    if ui.ctx().content_rect().height()>=510. {ui.add_space(12.);}
    ui.horizontal(|ui|{
        ui.spacing_mut().item_spacing.x=0.;
        ui.add_space((w-176.)/2.);
        retry=ui.add_sized([88.,32.],Button::new("Retry").frame(false)).clicked();
        edit=ui.add_sized([88.,32.],Button::new("Edit links").frame(false)).clicked();
    });
    stream_background(ui,bg);
    (retry,paste,edit,close)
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
        let bg=ui.painter().add(egui::Shape::Noop);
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
        stream_background(ui,bg);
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
            // The taller error illustration has its own stable, centered layout.
            assert!((310.0..440.0).contains(&heights[2]), "{heights:?}");
            assert_eq!(heights[2], heights[3]);
            assert_eq!(heights[4], heights[1]);
        }
    }

    #[test]
    fn quit_dialog_actions_and_escape() {
        for (label, quit) in [("Keep playing", false), ("Quit Valor", true), ("Escape", false)] {
            let ctx = Context::default();
            let mut pos = egui::Pos2::ZERO;
            for frame in 0..5 {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 400.))),
                    ..Default::default()
                };
                if label == "Escape" && frame == 4 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Escape, physical_key: None, pressed: true,
                        repeat: false, modifiers: Default::default(),
                    });
                } else if label != "Escape" && frame >= 3 {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: frame == 3,
                        modifiers: Default::default(),
                    });
                }
                let mut result = None;
                let mut out = ctx.run_ui(input, |ui| result = confirm_quit(ui.ctx()));
                out.textures_delta.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.text() == label { pos = t.pos + t.galley.size() * 0.5; }
                    }
                }
                assert_eq!(result, (frame == 4).then_some(quit), "{label}");
            }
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
                    assert!(body.height() < 440. && body.width() <= 611. && screen.contains_rect(body), "{body:?}");
                    if let Some(previous) = last_error {
                        assert_eq!(body, previous);
                    }
                    last_error = Some(body);
                    for label in ["Can’t play this stream", "The provider denied access to this link.", "Retry", "Edit links", "Paste new link"] {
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

/// Dismissal always keeps the current playback session.
pub(super) fn confirm_quit(ctx: &Context) -> Option<bool> {
    use valor_ui::cnx_kit::{draw_cnx_icon, CnxIcon};
    let modal = dialog(Id::unique("confirm_quit_playing")).show(ctx, |ui| {
        let w = width(ctx, 384.);
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(10., 8.);
        if header(ui, "Quit Valor?", true) {
            return Some(false);
        }
        ui.add_space(4.);
        ui.label(RichText::new("Playback is still in progress. Quitting will stop playback and close Valor.")
            .size(15.).color(SECONDARY));
        ui.add_space(14.);
        let compact = w < 310.;
        let size = vec2(if compact { w } else { (w - 10.) / 2. }, 46.);
        let mut answer = None;
        let mut actions = |ui: &mut Ui| {
            for (quit, label, glyph) in [(false, "Keep playing", CnxIcon::PlayFilled), (true, "Quit Valor", CnxIcon::StopSquare)] {
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                let hot = response.hovered() || response.has_focus();
                let fill = match (quit, hot) {
                    (true, true) => Color32::from_rgb(248, 30, 41),
                    (true, false) => RED,
                    (false, true) => Color32::from_gray(76),
                    (false, false) => Color32::from_gray(48),
                };
                let painter = ui.painter();
                painter.rect_filled(rect, 8., fill);
                if response.has_focus() {
                    painter.rect_stroke(rect.expand(2.), 10., Stroke::new(2., Color32::WHITE), egui::StrokeKind::Outside);
                }
                let text = painter.layout_no_wrap(label.into(), egui::FontId::proportional(14.), Color32::WHITE);
                let center = rect.center() - vec2(text.size().x * 0.5 + 4., 0.);
                draw_cnx_icon(painter, Rect::from_center_size(center, vec2(17., 17.)), glyph, Color32::WHITE, 1.6);
                painter.galley(rect.center() + vec2(12., 0.) - text.size() * 0.5, text, Color32::WHITE);
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { answer = Some(quit); }
            }
        };
        if compact { actions(ui); } else { ui.horizontal(actions); }
        answer
    });
    modal.inner.or_else(|| modal.should_close().then_some(false))
}

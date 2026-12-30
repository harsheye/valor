use valor_ui::playback_dialog::{vlc_button,vlc_theme};
use valor_ui::dialog_style as style;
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
    modal.backdrop_color = Color32::from_black_alpha(128).gamma_multiply(progress);
    modal.frame = modal.frame.map(|frame| if let Some(tk) = vlc_theme(parent.ctx()) {
        frame.fill(tk.bg_a3).stroke(Stroke::new(1.,tk.divider_bright)).corner_radius(8).inner_margin(24).shadow(egui::Shadow::NONE).multiply_with_opacity(progress)
    } else {frame.fill(style::PANEL).stroke(Stroke::new(1.,Color32::from_rgb(56,59,67))).corner_radius(28).inner_margin(32).shadow(egui::Shadow::NONE).multiply_with_opacity(progress)});
    modal.show(parent.ctx(), |ui| {
        ui.multiply_opacity(progress);
        ui.spacing_mut().item_spacing = vec2(8., 10.);
        if vlc_theme(ui.ctx()).is_none() {
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        }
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
    if let Some(tk) = vlc_theme(ui.ctx()) {
        if response.hovered() {
            painter.rect_filled(Rect::from_center_size(close, vec2(28., 28.)), 4, tk.bg_a1);
        }
        valor_ui::skins::vlc::icons::draw_svg_icon(painter, close, 16., if response.hovered() { tk.fg_1 } else { tk.fg_a2 }, "close");
        return response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Close (Esc)")
            .clicked();
    }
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

pub(super) fn stream_header(ui: &mut Ui, title: &str) -> bool {
    let w = ui.available_width();
    let compact = ui.ctx().content_rect().height() < 510.;
    if let Some(tk) = vlc_theme(ui.ctx()) {
        let (row, _) = ui.allocate_exact_size(vec2(w, 34.), Sense::hover());
        let close = close_icon(ui, row);
        ui.painter().text(
            row.left_center(),
            Align2::LEFT_CENTER,
            title,
            valor_ui::skins::vlc::fonts::inter_medium(16.),
            tk.fg_1,
        );
        ui.painter().hline(row.x_range(), row.bottom(), Stroke::new(1., tk.divider_dim));
        return close;
    }
    let (row, _) = ui.allocate_exact_size(vec2(w, if compact { 38. } else { 54. }), Sense::hover());
    let close = close_icon(ui, Rect::from_min_size(row.min, vec2(w, 30.)));
    let font = egui::FontId::proportional(if compact || w < 350. { 19. } else { 26. });
    let galley = ui
        .painter()
        .layout(title.to_owned(), font, Color32::WHITE, (w - 68.).max(120.));
    let height = galley.size().y.max(row.height());
    let center = row.center() + vec2(0., (height - row.height()) / 2.);
    ui.painter().galley(center - galley.size() / 2., galley, Color32::WHITE);
    ui.add_space(height - row.height());
    let (line, _) = ui.allocate_exact_size(vec2(w, 4.), Sense::hover());
    ui.painter()
        .rect_filled(Rect::from_center_size(line.center(), vec2(40., 4.)), 2, style::LINK);
    close
}

fn issue_body(ui: &mut Ui, message: &str, host: &str, reason: Option<&str>) -> bool {
    use valor_player::remote_zip;
    let compact = ui.ctx().content_rect().height() < 510.;
    ui.spacing_mut().item_spacing.y = if compact { 6. } else { 12. };
    let close = stream_header(ui, reason.unwrap_or("Can’t play this stream"));
    let detail = match message {
        remote_zip::ACCESS_DENIED => "The provider denied access to this link.",
        remote_zip::LINK_GONE => "The file is no longer available. Ask for a fresh link.",
        remote_zip::WEB_PAGE => "This address opens a web page. Paste the direct media link instead.",
        remote_zip::LIMIT => "The provider limited requests. Wait before retrying.",
        remote_zip::HOTLINK => "The provider blocks playback in other apps. Try a different source.",
        _ => message,
    };
    if let Some(tk) = vlc_theme(ui.ctx()) {
        ui.label(RichText::new(detail).size(14.).color(tk.fg_a1)).on_hover_text(host);
        return close;
    }
    ui.vertical_centered(|ui| {
        let g = ui.painter().layout(
            detail.to_owned(),
            egui::FontId::proportional(if compact { 13.5 } else { 15. }),
            style::MUTED,
            ui.available_width(),
        );
        let (r, msg) = ui.allocate_exact_size(g.size(), Sense::hover());
        ui.painter().galley(r.min, g, style::MUTED);
        if !host.is_empty() {
            msg.on_hover_text(host);
        }
    });
    ui.add_space(if compact { 4. } else { 12. });
    close
}

pub(super) fn primary(label: &str, w: f32, h: f32) -> Button<'static> {
    Button::new(RichText::new(label.to_owned()).strong().size(16.).color(Color32::WHITE))
        .fill(style::PRIMARY)
        .stroke(Stroke::NONE)
        .corner_radius(26)
        .min_size(vec2(w, h))
}

fn secondary(label: &str) -> Button<'static> {
    Button::new(RichText::new(label.to_owned()).size(15.).color(style::LINK)).frame(false)
}

pub(super) fn error_dialog(ui: &mut Ui, message: &str, host: &str) -> (bool, bool, bool, bool) {
    let w = width(ui.ctx(), 464.);
    ui.set_width(w);
    let close = issue_body(ui, message, host, None);
    if let Some(tk) = vlc_theme(ui.ctx()) {
        ui.add_space(6.);
        return ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            let paste = ui
                .add(
                    Button::new(
                        RichText::new("Paste new link")
                            .font(valor_ui::skins::vlc::fonts::inter_medium(13.5))
                            .color(Color32::WHITE),
                    )
                    .fill(tk.accent_main)
                    .stroke(Stroke::NONE)
                    .corner_radius(4)
                    .min_size(vec2(124., 34.)),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
            let retry = ui
                .add(vlc_button(tk, "Retry", false))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
            let edit = ui
                .add(vlc_button(tk, "Edit links", false))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked();
            (retry, paste, edit, close)
        }).inner;
    }
    let compact = ui.ctx().content_rect().height() < 510.;
    let paste = ui
        .vertical_centered(|ui| {
            ui.add(primary("Paste new link", w.min(240.), if compact { 40. } else { 52. }))
                .clicked()
        })
        .inner;
    let (retry, edit) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space((w - 192.) / 2.);
            (
                ui.add_sized([88., 34.], secondary("Retry")).clicked(),
                ui.add_sized([104., 34.], secondary("Edit links")).clicked(),
            )
        })
        .inner;
    (retry, paste, edit, close)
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
    use valor_ui::playback_dialog::{self, explain, Choice};
    if vlc_theme(parent.ctx()).is_some() {
        return match recovery {
            Recovery::Retry => playback_dialog::themed(parent.ctx(), raw, false),
            Recovery::Browser(open) => playback_dialog::browser_issue(parent.ctx(), raw, false, open),
            Recovery::Back => playback_dialog::terminal(parent.ctx(), raw, false),
        };
    }
    let (code, title, help) = explain(raw);
    let modal = contents(parent, reduced, |ui| {
        ui.set_width(width(ui.ctx(), 540.));

        let close = issue_body(ui, help, "", Some(title));
        let mut choice = close.then_some(Choice::Back);
        ui.vertical_centered(|ui| {
            let w = ui.available_width().min(240.);
            let label = match recovery {
                Recovery::Retry => "Retry",
                Recovery::Browser(_) => "Open in browser",
                Recovery::Back => "Go back",
            };
            if ui.add(primary(label,w,44.)).clicked() {
                match &mut recovery {
                    Recovery::Retry => choice = Some(Choice::Retry),
                    Recovery::Browser(open) => open(),
                    Recovery::Back => choice = Some(Choice::Back),
                }
            }
            if !matches!(recovery, Recovery::Back) && ui.add(secondary("Go back")).clicked() {
                choice = Some(Choice::Back);
            }
            ui.colored_label(style::MUTED, code);
        });
        choice
    });
    if modal.should_close() {
        Some(Choice::Back)
    } else {
        modal.inner
    }
}

#[cfg(test)]
pub(super) fn assert_translucent_backdrop(out: &egui::FullOutput, screen: Rect) {
    let backdrop = out.shapes.iter().rev().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.rect == screen => Some(r.fill),
        _ => None,
    }).expect("full-screen modal backdrop");
    assert!((1..255).contains(&backdrop.a()), "backdrop: {backdrop:?}");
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
                    assert_translucent_backdrop(&out, screen);
                    assert!(delta.y.abs() < 1., "{frame}: {painted:?}");
                } else {
                    assert!((0.0..=14.5).contains(&delta.y));
                }
                heights.push(painted.height());
            }
            // Recovery stays centered as loading resolves without an illustration.
            assert!((180.0..310.0).contains(&heights[2]), "{heights:?}");
            assert_eq!(heights[2], heights[3]);
            assert_eq!(heights[4], heights[1]);
        }
    }

    #[test]
    fn quit_dialog_actions_and_escape() {
        for vlc in [false,true] {
        for (label, quit) in [("Keep playing", false), ("Quit Valor", true), ("Escape", false)] {
            let ctx = Context::default();
            if vlc {
                ctx.data_mut(|d| d.insert_temp(Id::unique("vlc_dialog_theme"),Some(valor_ui::skins::vlc::tokens::VlcThemeTokens::DARK)));
            }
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
    }

    #[test]
    fn remote_recovery_dispatches_only_the_selected_action() {
        use valor_ui::playback_dialog::Choice;
        for vlc in [false, true] {
        for label in ["Open in browser", "Retry", "Go back"] {
            let ctx = Context::default();
            if vlc {
                let tk = valor_ui::skins::vlc::tokens::VlcThemeTokens::for_dark(true);
                ctx.data_mut(|d| d.insert_temp(Id::unique("vlc_dialog_theme"), Some(tk)));
            }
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
                    egui::Shape::Circle(c) if c.radius == 18. => Some(c.center),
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
    if let Some(tk) = vlc_theme(ctx) {
        return valor_ui::playback_dialog::vlc_confirm_quit(ctx,tk,width(ctx,384.));
    }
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

use super::*;

pub(super) fn palette(base: &ShellTokens) -> ShellTokens {
    let mut t = crate::music_eq::palette(base, true);
    t.window_bg = Color32::from_rgb(20, 18, 21);
    t.card_fill = Color32::from_rgb(28, 25, 29);
    t.field_fill = Color32::from_rgb(36, 32, 37);
    t.card_border = Color32::from_white_alpha(20);
    t.hover_fill = Color32::from_rgb(49, 43, 48);
    t.selected_fill = Color32::from_rgb(65, 20, 28);
    t.control_track = Color32::from_rgb(51, 46, 51);
    t.accent_hover = Color32::from_rgb(255, 42, 53);
    t
}

pub(super) fn empty(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    let scanning = state.cast_snapshot.scanning;
    let compact = r.width() < 465.;
    let c = pos2(r.left() + 45., r.center().y);
    p.rect(
        r,
        16,
        t.card_fill,
        Stroke::new(1., t.card_border),
        StrokeKind::Inside,
    );
    if !compact {
        p.circle_filled(c, 27., t.soft_accent);
        crate::icons::paint_asset(
            p,
            Rect::from_center_size(c, vec2(26., 26.)),
            "screencast",
            Color32::WHITE,
        );
    }
    let x = if compact {
        r.left() + 16.
    } else {
        r.left() + 88.
    };
    let y = r.center().y - if compact { 61. } else { 24. };
    let right = r.right() - if compact { 16. } else { 145. };
    p.text(
        pos2(x, y),
        Align2::LEFT_TOP,
        if scanning {
            "Looking for screens..."
        } else {
            "No screens found"
        },
        font_outfit_semibold(18.),
        t.text_primary,
    );
    let hint = if !state.cast_devices.is_empty() {
        "Choose Nearby to see all available devices."
    } else {
        "Keep your TV on and connected to the same network as this computer."
    };
    let text = p.layout(
        hint.into(),
        font_outfit_regular(13.),
        t.text_secondary,
        right - x,
    );
    p.galley(pos2(x, y + 26.), text, t.text_secondary);
    let center = if compact {
        pos2(x + 55., r.bottom() - 24.)
    } else {
        pos2(r.right() - 75., c.y)
    };
    let button = Rect::from_center_size(center, vec2(110., 34.));
    if scanning {
        if !state.settings_reduce_motion {
            ui.place(
                button.shrink2(vec2(42., 4.)),
                egui::Spinner::new().color(t.accent),
            );
        }
    } else {
        let resp = ui
            .interact(button, ui.id().with("rescan"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            button,
            17,
            if resp.hovered() {
                t.accent_hover
            } else {
                t.accent
            },
        );
        p.text(
            center,
            Align2::CENTER_CENTER,
            "Scan again",
            font_outfit_semibold(13.),
            Color32::WHITE,
        );
        if resp.clicked() {
            state.cast_actions.push(CastUiAction::Rescan);
        }
    }
}

pub(super) fn surface(ui: &Ui, r: Rect, t: &ShellTokens, cinema: bool) {
    let p = ui.painter();
    let wine = if cinema {
        Color32::from_rgb(61, 18, 27)
    } else {
        Color32::from_rgb(73, 22, 50)
    };
    p.rect_filled(r, 24, wine);

    let mut mesh = egui::Mesh::default();
    for (y, color) in [(r.top() + 24., wine), (r.top() + 145., t.window_bg)] {
        mesh.colored_vertex(pos2(r.left(), y), color);
        mesh.colored_vertex(pos2(r.right(), y), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(egui::Shape::mesh(mesh));
    p.rect_filled(
        Rect::from_min_max(pos2(r.left(), r.top() + 145.), r.max),
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 24,
            se: 24,
        },
        t.window_bg,
    );
    p.rect_stroke(
        r,
        24,
        Stroke::new(1., t.text_primary.gamma_multiply(0.19)),
        StrokeKind::Inside,
    );
}

pub(super) fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, live: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let p = ui.painter();
    let center = pos2(r.left() + 24., r.center().y);
    let cinema = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    if cinema {
        p.rect_filled(Rect::from_center_size(center, vec2(46., 46.)), 14, t.accent);
    } else {
        p.circle_filled(center, 24., t.accent);
    }
    draw_cnx_icon(
        p,
        Rect::from_center_size(center, vec2(25., 25.)),
        CnxIcon::Cast,
        if cinema { Color32::WHITE } else { t.window_bg },
        2.,
    );
    let x = r.left() + 62.;
    p.text(
        pos2(x, r.top() + 1.),
        Align2::LEFT_TOP,
        if live {
            "Casting now"
        } else {
            if cinema {
                "Cast to device"
            } else {
                "Cast to a screen"
            }
        },
        font_outfit_semibold(22.),
        t.text_primary,
    );
    let title = state
        .cast_target_path
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| state.cast_snapshot.media_title.clone());
    let subtitle = if title.is_empty() {
        "Choose a device on your network"
    } else {
        &title
    };
    let scan = !state.cast_devices.is_empty() && r.width() > 430.;
    let width = r.right() - x - if scan { 145. } else { 46. };
    let line = layout_single_line_ellipsis(
        ui.ctx(),
        subtitle,
        font_outfit_regular(13.),
        t.text_secondary,
        width,
    );
    p.galley(pos2(x, r.top() + 32.), line, t.text_secondary);
    ui.interact(
        Rect::from_min_size(pos2(x, r.top() + 29.), vec2(width, 22.)),
        Id::new("cast_media_title"),
        Sense::hover(),
    )
    .on_hover_text(subtitle);
    let mut buttons = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(r.right() - 144., r.top()), r.max))
            .layout(Layout::right_to_left(Align::Center)),
    );
    if modal_close_button(&mut buttons, Id::new("cast_modal_close_btn"), t).clicked() {
        state.cast_modal_open = false;
    }
    if scan
        && small_pill_button(
            &mut buttons,
            if state.cast_snapshot.scanning {
                "Scanning..."
            } else {
                "Rescan"
            },
            false,
            t,
        )
        .clicked()
    {
        state.cast_actions.push(CastUiAction::Rescan);
    }
}

pub(super) fn discovery(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h.max(144.)), Sense::hover());
    let p = ui.painter();
    p.rect(
        r,
        18,
        t.field_fill,
        Stroke::new(1., t.divider),
        StrokeKind::Inside,
    );
    let scanning = state.cast_snapshot.scanning;
    let c = pos2(
        r.center().x,
        r.center().y - if scanning { 22. } else { 39. },
    );
    let phase = if scanning && !state.settings_reduce_motion {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        ui.input(|i| (i.time * 0.65).fract() as f32)
    } else {
        0.
    };
    for side in [-1., 1.] {
        for i in 0..3 {
            let k = (i as f32 + phase) / 3.;
            let points = (0..=18)
                .map(|j| {
                    let angle = (j as f32 / 18. - 0.5) * 1.15;
                    c + vec2(side * angle.cos(), angle.sin()) * (36. + k * 28.)
                })
                .collect();
            p.add(egui::Shape::line(
                points,
                Stroke::new(2., t.accent.gamma_multiply(0.85 * (1. - k))),
            ));
        }
    }
    let screen = Rect::from_center_size(c, vec2(52., 34.));
    p.rect(
        screen,
        6,
        t.selected_fill,
        Stroke::new(2., t.text_primary),
        StrokeKind::Inside,
    );
    p.line_segment(
        [c + vec2(-10., 21.), c + vec2(10., 21.)],
        Stroke::new(2., t.text_primary),
    );
    p.add(egui::Shape::convex_polygon(
        vec![c + vec2(-4., -7.), c + vec2(7., 0.), c + vec2(-4., 7.)],
        t.accent,
        Stroke::NONE,
    ));
    let text = if scanning {
        "Looking for screens..."
    } else {
        "No screens found"
    };
    p.text(
        c + vec2(0., 39.),
        Align2::CENTER_CENTER,
        text,
        font_outfit_semibold(16.),
        t.text_primary,
    );
    p.text(
        c + vec2(0., 59.),
        Align2::CENTER_CENTER,
        "Connect your TV and computer to the same Wi-Fi.",
        font_outfit_regular(12.),
        t.text_secondary,
    );
    if !scanning {
        let button = Rect::from_center_size(c + vec2(0., 87.), vec2(124., 30.));
        let resp = ui
            .interact(button, Id::new("cast_empty_rescan_btn"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            button,
            15,
            if resp.hovered() {
                t.accent_hover
            } else {
                t.accent
            },
        );
        p.text(
            button.center(),
            Align2::CENTER_CENTER,
            "Scan again",
            font_outfit_semibold(13.),
            t.window_bg,
        );
        if resp.clicked() {
            state.cast_actions.push(CastUiAction::Rescan);
        }
    }
}

#[test]
fn netflix_cast_states() {
    let ctx = egui::Context::default();
    crate::cnx_theme::install_cnx_fonts(&ctx);
    let mut state = ShellState::new();
    state.settings.skin_id = "netflix".into();
    state.cast_modal_open = true;
    let t = ShellTokens::from_skin_id("netflix");
    assert!(ShellTokens::contrast_ratio(t.accent, t.window_bg) > 4.5);
    for (index, expected) in [
        "No screens found",
        "Looking for screens...",
        "Playback options",
    ]
    .iter()
    .enumerate()
    {
        state.cast_snapshot.scanning = index == 1;
        if index == 2 {
            state.cast_options_expanded = true;
            state.cast_devices.push(valor_cast::manual_device(
                "192.168.1.50",
                Some("TV"),
                CastProtocol::Chromecast,
            ));
        }
        for frame in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 640.))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.ctx().content_rect();
                render_cast_picker_modal(ui, r, &mut state, &t);
            });
            out.textures_delta.clear();
            if frame == 2 {
                if !state.cast_options_expanded {
                    let bottom = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if r.rect.width() == 680. && r.corner_radius.nw == 24 =>
                            {
                                Some(r.rect.bottom())
                            }
                            _ => None,
                        })
                        .unwrap();
                    let options = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Rect(r)
                                if r.rect.width() > 580. && r.rect.height() == 44. =>
                            {
                                Some(r.rect.bottom())
                            }
                            _ => None,
                        })
                        .unwrap();
                    assert!(
                        (19.0..=29.0).contains(&(bottom - options)),
                        "bottom padding {}",
                        bottom - options
                    );
                }
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(text) if text.galley.text() == *expected)), "{expected}");
            }
        }
    }
}

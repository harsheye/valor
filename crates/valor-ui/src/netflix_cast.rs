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
        Color32::from_rgb(35, 20, 24)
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

fn media_title(state: &ShellState) -> String {
    let title = state
        .cast_target_path
        .as_ref()
        .and_then(|path| path.file_stem())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| state.cast_snapshot.media_title.clone());
    display_title(&title)
}

pub(super) fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, live: bool, player: bool) {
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
    let title = media_title(state);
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
    if player {
        buttons.add_space(36.);
    } else if cast_icon(&mut buttons, CnxIcon::CloseX, "Close casting", t.text_primary).clicked() {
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
fn cinema_select<T: PartialEq + Clone>(
    ui: &mut Ui,
    name: &str,
    text: &str,
    value: &mut T,
    items: &[(T, &str)],
    t: &ShellTokens,
) {
    ui.label(
        RichText::new(name)
            .font(FontId::proportional(13.))
            .color(t.text_secondary),
    );
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {text}"))
    });
    let popup = egui::Popup::from_toggle_button_response(&response);
    let expanded = popup.is_open();
    let hot = expanded || response.hovered() || response.has_focus();
    let painter = ui.painter();
    painter.rect_filled(
        r,
        0,
        if hot {
            t.hover_fill
        } else {
            Color32::from_gray(48)
        },
    );
    let selected = layout_single_line_ellipsis(
        ui.ctx(),
        text,
        FontId::proportional(15.),
        t.text_primary,
        (r.width() - 40.).max(1.),
    );
    painter.galley(
        r.left_center() + vec2(10., -selected.size().y / 2.),
        selected,
        t.text_primary,
    );
    let c = r.right_center() - vec2(16., 0.);
    let dy = if expanded { -2.5 } else { 2.5 };
    painter.add(egui::Shape::line(
        vec![c + vec2(-5., -dy), c + vec2(0., dy), c + vec2(5., -dy)],
        Stroke::new(1.6, t.text_primary),
    ));
    popup
        .frame(egui::Frame::new().fill(Color32::from_gray(37)))
        .gap(2.)
        .width(r.width())
        .show(|ui| {
            ui.set_width(r.width());
            ui.spacing_mut().item_spacing.y = 0.;
            egui::ScrollArea::vertical()
                .max_height(288.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (key, label) in items {
                        let checked = key == value;
                        let (row, hit) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click());
                        let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
                        hit.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                true,
                                checked,
                                *label,
                            )
                        });
                        let p = ui.painter();
                        let hot = hit.hovered() || hit.has_focus();
                        if hot {
                            p.rect_filled(row, 0, t.hover_fill);
                        }
                        if checked {
                            p.rect_filled(
                                Rect::from_min_size(row.min, vec2(3., row.height())),
                                0,
                                t.accent,
                            );
                            draw_icon(
                                p,
                                row.left_center() + vec2(17., 0.),
                                16.,
                                1.6,
                                t.text_primary,
                                CinemaIcon::Check,
                            );
                        }
                        let color = if hot || checked {
                            t.text_primary
                        } else {
                            t.text_secondary
                        };
                        let line = layout_single_line_ellipsis(
                            ui.ctx(),
                            label,
                            FontId::proportional(15.),
                            color,
                            (row.width() - 40.).max(1.),
                        );
                        p.galley(
                            row.left_center() + vec2(31., -line.size().y / 2.),
                            line,
                            color,
                        );
                        if hit.clicked() {
                            value.clone_from(key);
                            ui.close();
                        }
                    }
                });
        });
}

fn select<T: PartialEq + Clone>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    items: &[(T, &str)],
    t: &ShellTokens,
) {
    let text = items
        .iter()
        .find(|(k, _)| k == value)
        .map_or("Auto", |(_, s)| *s);
    if t.skin.id == "netflix" {
        return cinema_select(ui, name, text, value, items, t);
    }
    ui.label(
        RichText::new(name)
            .font(font_outfit_medium(12.))
            .color(t.text_secondary),
    );
    ui.spacing_mut().interact_size.y = 30.;
    ui.visuals_mut().widgets.inactive.weak_bg_fill = t.card_fill;
    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., t.card_border);
    ui.visuals_mut().selection.bg_fill = t.soft_accent;
    ui.visuals_mut().override_text_color = Some(t.text_primary);
    egui::ComboBox::from_id_salt(name)
        .selected_text(RichText::new(text).font(font_outfit_medium(13.)))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for (k, label) in items {
                ui.selectable_value(value, k.clone(), *label);
            }
        });
}

fn setting_switch(ui: &mut Ui, name: &str, on: &mut bool, t: &ShellTokens) {
    let (r, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, name));
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if t.skin.id == "netflix" {
        let p = ui.painter();
        if resp.hovered() || resp.has_focus() {
            p.rect_filled(r, 0, t.hover_fill);
        }
        if *on {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3., r.height())), 0, t.accent);
            draw_icon(p, r.left_center() + vec2(17., 0.), 16., 1.6, t.text_primary, CinemaIcon::Check);
        }
        p.text(r.left_center() + vec2(31., 0.), Align2::LEFT_CENTER, name,
            FontId::proportional(14.), if *on { t.text_primary } else { t.text_secondary });
        return;
    }
    let center = pos2(r.right() - 17., r.center().y);
    let color = if *on { t.accent } else { t.control_track };
    ui.painter()
        .rect_filled(Rect::from_center_size(center, vec2(34., 20.)), 10, color);
    ui.painter().circle_filled(
        center + vec2(if *on { 7. } else { -7. }, 0.),
        7.,
        if *on {
            contrast_on_accent(color)
        } else {
            t.text_primary
        },
    );
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        font_outfit_regular(12.),
        t.text_primary,
    );
}

pub(crate) fn options(ui: &mut Ui, c: &mut valor_core::settings::CastPreferences, t: &ShellTokens) {
    ui.spacing_mut().item_spacing = vec2(18., 6.);
    let n = if ui.available_width() < 428. { 1 } else { 2 };
    let mut encoders = vec![
        ("auto".to_string(), "Automatic"),
        ("software".into(), "CPU · x264"),
    ];
    if cfg!(target_os = "macos") {
        encoders.push(("videotoolbox".into(), "VideoToolbox"));
    } else {
        encoders.extend([
            ("nvenc".into(), "NVIDIA NVENC"),
            ("qsv".into(), "Intel QSV"),
            ("amf".into(), "AMD AMF"),
        ]);
        if cfg!(windows) {
            encoders.push(("mf".into(), "Media Foundation"));
        }
    }
    if !encoders.iter().any(|(id,_)|id==&c.preferred_encoder) {
        encoders.push((c.preferred_encoder.clone(),"Saved preference"));
    }
    let previous = c.preferred_encoder.clone();
    for start in (0..4).step_by(n) {
        ui.columns(n, |cols| {
            for (i, col) in cols.iter_mut().enumerate() {
                col.spacing_mut().item_spacing.y = 3.;
                match start + i {
                    0 => select(
                        col,
                        "Resolution",
                        &mut c.max_height,
                        &[
                            (0, "Original"),
                            (2160, "4K"),
                            (1080, "1080p"),
                            (720, "720p"),
                            (480, "480p"),
                        ],
                        t,
                    ),
                    1 => select(
                        col,
                        "Bitrate limit",
                        &mut c.max_bitrate_mbps,
                        &[
                            (0, "Unlimited"),
                            (20, "20 Mbps"),
                            (12, "12 Mbps"),
                            (8, "8 Mbps"),
                            (4, "4 Mbps"),
                        ],
                        t,
                    ),
                    2 => select(col, "Encoder", &mut c.preferred_encoder, &encoders, t),
                    _ => select(
                        col,
                        "Dynamic range",
                        &mut c.force_sdr,
                        &[(false, "Automatic"), (true, "Convert HDR to SDR")],
                        t,
                    ),
                }
            }
        });
    }
    if previous != c.preferred_encoder {
        c.force_software_encode = c.preferred_encoder == "software";
    }
    ui.separator();
    let mut flags = [
        ("Force stereo", &mut c.force_stereo),
        ("Normalize loudness", &mut c.normalize_loudness),
        ("Start with subtitles", &mut c.start_subtitle),
        ("Burn in subtitles", &mut c.always_burn_subtitles),
        ("Subtitle backdrop", &mut c.burned_subtitle_background),
    ];
    for row in flags.chunks_mut(n) {
        ui.columns(n, |cols| {
            for (col, (label, on)) in cols.iter_mut().zip(row.iter_mut()) {
                setting_switch(col, label, on, t);
            }
        });
    }
}

pub(super) fn controls(
    ui: &mut Ui,
    snap: &valor_cast::CastSnapshot,
    actions: &mut Vec<CastUiAction>,
    t: &ShellTokens,
) {
    ui.set_width(252.);
    ui.spacing_mut().item_spacing = vec2(8., 6.);
    ui.visuals_mut().override_text_color = Some(t.text_primary);
    ui.horizontal(|ui| {
        let (icon, label) = if snap.muted {
            (CnxIcon::Mute, "Unmute")
        } else {
            (CnxIcon::Volume, "Mute")
        };
        if cast_icon(ui, icon, label, t.text_primary).clicked() {
            actions.push(CastUiAction::ToggleMute);
        }
        let mut v = snap.volume.clamp(0., 100.);
        ui.spacing_mut().slider_width = 156.;
        if ui
            .add(egui::Slider::new(&mut v, 0.0..=100.0).show_value(false))
            .changed()
        {
            actions.push(CastUiAction::SetVolume(v));
        }
        ui.label(
            RichText::new(format!("{v:.0}%"))
                .font(font_mono(11.))
                .color(t.text_secondary),
        );
    });
    let track_name = |idx: usize, track: &valor_cast::CastTrackInfo| {
        let lang = if track.language.is_empty() {
            "Unknown"
        } else {
            &track.language
        };
        let name = if track.title.is_empty() {
            &track.codec
        } else {
            &track.title
        };
        format!("{} · {lang} · {name}", idx + 1)
    };
    if snap.audio_tracks.len() > 1 {
        let labels = snap
            .audio_tracks
            .iter()
            .enumerate()
            .map(|(i, v)| track_name(i, v))
            .collect::<Vec<_>>();
        let choices = labels
            .iter()
            .enumerate()
            .map(|(i, label)| (i, label.as_str()))
            .collect::<Vec<_>>();
        let mut current = snap.selected_audio;
        select(ui, "Audio", &mut current, &choices, t);
        if current != snap.selected_audio {
            actions.push(CastUiAction::SelectAudio(current));
            ui.close();
        }
    }
    if !snap.subtitle_tracks.is_empty() {
        let labels = snap
            .subtitle_tracks
            .iter()
            .enumerate()
            .map(|(i, v)| track_name(i, v))
            .collect::<Vec<_>>();
        let mut choices = vec![(None, "Off")];
        choices.extend(
            labels
                .iter()
                .enumerate()
                .map(|(i, label)| (Some(i), label.as_str())),
        );
        let mut current = snap.selected_subtitle;
        select(ui, "Subtitles", &mut current, &choices, t);
        if current != snap.selected_subtitle {
            actions.push(CastUiAction::SelectSubtitle(current));
            ui.close();
        }
    }
    let mut looping = snap.loop_enabled;
    setting_switch(ui, "Repeat video", &mut looping, t);
    if looping != snap.loop_enabled {
        actions.push(CastUiAction::ToggleLoop);
    }
    ui.separator();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 8, t.hover_fill);
    }
    crate::icons::paint_asset(
        ui.painter(),
        Rect::from_center_size(rect.left_center() + vec2(16., 0.), vec2(18., 18.)),
        "desktop",
        t.text_primary,
    );
    ui.painter().text(
        rect.left_center() + vec2(34., 0.),
        Align2::LEFT_CENTER,
        "Continue on this device",
        font_outfit_medium(13.),
        t.text_primary,
    );
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        actions.push(CastUiAction::ContinueHere);
        ui.close();
    }
}

use crate::skins::cinema::{
    icons::{draw_icon, CinemaIcon},
    panels::accessible_button,
    tokens::CinemaTokens,
};
use egui::FontId;

pub(super) fn player_header(ui: &mut Ui, state: &mut ShellState, tk: &CinemaTokens, live: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
    let close = Rect::from_center_size(r.right_top() + vec2(-10., 12.), vec2(32., 32.));
    if accessible_button(
        ui,
        close,
        Id::unique("player_cast_close"),
        "Close casting",
        tk,
    )
    .clicked()
    {
        state.cast_modal_open = false;
    }
    draw_icon(
        ui.painter(),
        close.center(),
        tk.px(24.).clamp(16., 24.),
        2.,
        tk.text_secondary,
        CinemaIcon::Close,
    );
    let scan = Rect::from_center_size(close.center() - vec2(66., 0.), vec2(90., 32.));
    let scanning = state.cast_snapshot.scanning;
    let resp = accessible_button(ui, scan, Id::unique("player_cast_rescan"), "Rescan", tk);
    if resp.clicked() && !scanning {
        state.cast_actions.push(CastUiAction::Rescan);
    }
    let p = ui.painter();
    p.text(
        scan.center(),
        Align2::CENTER_CENTER,
        if scanning { "Scanning…" } else { "Rescan" },
        FontId::proportional(16.),
        if resp.hovered() {
            tk.text_primary
        } else {
            tk.text_secondary
        },
    );
    let title = if live {
        "Casting now"
    } else if r.width() < 330. {
        "Cast"
    } else {
        "Cast to device"
    };
    p.text(
        r.left_top() + vec2(0., 12.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(tk.px(34.).clamp(20., 29.)),
        tk.text_primary,
    );
    let line = layout_single_line_ellipsis(
        ui.ctx(),
        &media_title(state),
        FontId::proportional(15.),
        tk.text_secondary,
        r.width(),
    );
    p.galley(r.left_top() + vec2(0., 34.), line, tk.text_secondary);
}

pub(super) fn player_device(
    ui: &Ui,
    row: &egui::Response,
    dev: &valor_cast::CastDevice,
    connected: bool,
    tk: &CinemaTokens,
) {
    let r = row.rect;
    let p = ui.painter();
    let active = row.hovered() || row.has_focus();
    if active {
        p.rect_filled(r, tk.panel_radius, tk.hover_bg);
    }
    if connected {
        p.rect_filled(
            Rect::from_min_size(r.min, vec2(3., r.height())),
            tk.panel_radius,
            tk.accent,
        );
        draw_icon(
            p,
            r.left_center() + vec2(22., 0.),
            20.,
            2.,
            tk.text_primary,
            CinemaIcon::Check,
        );
    }
    let detail = format!("{}  ·  {}", dev.protocol.label(), dev.ip);
    let fg = if active || connected {
        tk.text_primary
    } else {
        tk.text_secondary
    };
    let reserve = if connected && r.width() >= 360. {
        p.text(
            r.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            "Disconnect",
            FontId::proportional(15.),
            fg,
        );
        100.
    } else {
        0.
    };
    for (text, y, size, color) in [
        (&dev.name, -24., tk.px(26.).clamp(17., 23.), fg),
        (&detail, 5., 14., tk.text_secondary),
    ] {
        let line = layout_single_line_ellipsis(
            ui.ctx(),
            text,
            FontId::proportional(size),
            color,
            (r.width() - 52. - reserve).max(1.),
        );
        p.galley(r.left_center() + vec2(40., y), line, color);
    }
}

#[test]
fn cinema_resolution_list_selects_full_width_rows() {
    let ctx = egui::Context::default();
    let tokens = ShellTokens::from_skin_id("netflix");
    let mut quality = 0;
    let mut frame = |events| {
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(580., 480.))),
            events, ..Default::default()
        }, |ui| {
            ui.set_width(240.);
            select(ui, "Resolution", &mut quality, &[(0, "Original"), (2160, "4K"), (1080, "1080p")], &tokens);
        });
        out.textures_delta.clear();
        out.shapes
    };
    let click = |pos, pressed| vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
    }];
    let field = pos2(90., 35.);
    frame(vec![]);
    frame(click(field, true));
    frame(click(field, false));
    frame(vec![]);
    for _ in 0..12 { frame(vec![]); }
    let shapes = frame(vec![]);
    assert!(shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.fill == tokens.accent && r.rect.size() == vec2(3., 36.))));
    let row = shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == "1080p" =>
            Some(pos2(218., text.pos.y + text.galley.size().y / 2.)),
        _ => None,
    }).unwrap();
    frame(click(row, true));
    frame(click(row, false));
    assert_eq!(quality, 1080);
    assert!(!egui::Popup::is_any_open(&ctx));
}

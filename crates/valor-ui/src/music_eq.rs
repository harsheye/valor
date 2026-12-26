use crate::shell_tokens::ShellTokens;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use valor_core::settings::MusicEq;

pub fn palette(tokens: &ShellTokens, netflix: bool) -> ShellTokens {
    let mut t = tokens.clone();
    if netflix {
        t.chrome_bg = Color32::from_rgb(24, 22, 26);
        t.field_fill = Color32::from_rgb(38, 35, 40);
        t.divider = Color32::from_white_alpha(24);
        t.divider_strong = Color32::from_white_alpha(58);
        t.accent = Color32::from_rgb(229, 9, 20);
        t.text_on_accent = Color32::WHITE;
        t.text_primary = Color32::WHITE;
        t.text_secondary = Color32::from_gray(190);
        t.soft_accent = Color32::from_rgb(70, 24, 32);
    }
    t
}

pub fn controls(ui: &mut Ui, eq: &mut MusicEq, t: &ShellTokens) -> bool {
    let mut dragging = false;
    let w = ui.available_width();
    let (presets, _) = ui.allocate_exact_size(vec2(w, 32.), Sense::hover());
    let choices = [
        ("Flat", [0; 10]),
        ("Bass", [5, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
        ("Vocals", [-3, -2, -1, 0, 1, 3, 4, 2, 0, -1]),
        ("Bright", [-2, -1, 0, 0, 0, 1, 2, 3, 4, 4]),
    ];
    let p = ui.painter().clone();
    p.rect_filled(presets, 9, t.field_fill);
    let step = (w - 6.) / choices.len() as f32;
    for (i, (label, bands)) in choices.into_iter().enumerate() {
        let slot = Rect::from_min_size(
            presets.min + vec2(3. + step * i as f32, 3.),
            vec2(step, 26.),
        );
        if ui
            .interact(slot, ui.scope_id().with(("eq_preset", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            eq.bands = bands;
        }
        let selected = eq.bands == bands;
        if selected {
            p.rect_filled(slot, 7, t.accent);
        }
        p.text(
            slot.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(12.),
            if selected {
                t.text_on_accent
            } else {
                t.text_secondary
            },
        );
    }
    ui.add_space(5.);
    let height = (ui.ctx().content_rect().height() * 0.22).clamp(98., 155.);
    let (body, _) = ui.allocate_exact_size(vec2(w, height + 56.), Sense::hover());
    let plot = Rect::from_min_max(body.min + vec2(36., 15.), body.max - vec2(17., 41.));
    let pitch = plot.width() / 9.;
    let zero = plot.center().y;
    let unit = height / 24.;
    for db in [-12, -6, 0, 6, 12] {
        let y = zero - unit * db as f32;
        let c = if db == 0 { t.divider_strong } else { t.divider };
        p.hline(plot.x_range(), y, Stroke::new(1., c));
        p.text(
            pos2(plot.left() - 12., y),
            Align2::RIGHT_CENTER,
            if db == 0 {
                "0".into()
            } else {
                format!("{db:+}")
            },
            FontId::proportional(10.),
            t.text_secondary,
        );
    }
    let mut points = Vec::with_capacity(10);
    let mut selected = None;
    for (i, (value, hz)) in eq.bands.iter_mut().zip(MusicEq::HZ).enumerate() {
        let x = plot.left() + i as f32 * pitch;
        p.vline(x, plot.y_range(), Stroke::new(1., t.divider));
        let slot = Rect::from_center_size(pos2(x, zero), vec2(pitch, height + 14.)).intersect(body);
        let response = ui
            .interact(
                slot,
                ui.scope_id().with(("music_band", i)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        dragging |= response.dragged();
        if response.double_clicked() {
            *value = 0;
        } else if let Some(pt) = response.interact_pointer_pos() {
            *value = ((zero - pt.y) / unit).round().clamp(-12., 12.) as i32;
        }
        if response.dragged() || response.hovered() {
            selected = Some(i);
        }
        let freq = if hz >= 1000 {
            format!("{}k", hz / 1000)
        } else {
            hz.to_string()
        };
        p.text(
            pos2(x, plot.bottom() + 20.),
            Align2::CENTER_CENTER,
            freq,
            FontId::proportional(11.),
            t.text_secondary,
        );
        points.push(pos2(x, zero - *value as f32 * unit));
    }
    // Interpolate the band handles without overshooting the selected gains.
    let mut curve = vec![points[0]];
    for pair in points.windows(2) {
        for n in 1..=18 {
            let f = n as f32 / 18.;
            curve.push(pos2(
                egui::lerp(pair[0].x..=pair[1].x, f),
                egui::lerp(pair[0].y..=pair[1].y, f * f * (3. - 2. * f)),
            ));
        }
    }
    let mut fill = egui::Mesh::default();
    for (i, &point) in curve.iter().enumerate() {
        fill.colored_vertex(point, t.accent.gamma_multiply(0.28));
        fill.colored_vertex(pos2(point.x, plot.bottom()), t.accent.gamma_multiply(0.01));
        if i > 0 {
            let k = i as u32 * 2;
            fill.add_triangle(k - 2, k - 1, k);
            fill.add_triangle(k, k - 1, k + 1);
        }
    }
    p.add(fill);
    p.add(egui::Shape::line(curve, Stroke::new(2., t.accent)));
    for (i, &point) in points.iter().enumerate() {
        if Some(i) == selected {
            p.circle_filled(point, 11., t.accent.gamma_multiply(0.23));
        }
        p.circle_filled(point, 5.5, t.accent);
        p.circle_filled(point, 3.3, Color32::WHITE);
    }
    if let Some(i) = selected {
        let point = points[i];
        let center = pos2(
            point.x.clamp(body.left() + 24., body.right() - 24.),
            point.y
                + if point.y < plot.top() + 18. {
                    22.
                } else {
                    -22.
                },
        );
        p.rect_filled(
            Rect::from_center_size(center, vec2(47., 20.)),
            6,
            t.text_primary,
        );
        p.text(
            center,
            Align2::CENTER_CENTER,
            format!("{:+} dB", eq.bands[i]),
            FontId::proportional(11.),
            t.chrome_bg,
        );
    }
    p.hline(body.x_range(), body.bottom(), Stroke::new(1., t.divider));
    let (row, _) = ui.allocate_exact_size(vec2(w, 32.), Sense::hover());
    let rail = Rect::from_min_max(row.min + vec2(52., 0.), row.max - vec2(135., 0.));
    let resp = ui
        .interact(
            rail.expand2(vec2(6., 0.)),
            ui.scope_id().with("music_boost"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    dragging |= resp.dragged();
    if let Some(pt) = resp.interact_pointer_pos() {
        eq.boost = ((pt.x - rail.left()) / rail.width() * 12.)
            .round()
            .clamp(0., 12.) as i32;
    }
    let knob = rail.left_center() + vec2(rail.width() * eq.boost as f32 / 12., 0.);
    p.line_segment(
        [rail.left_center(), rail.right_center()],
        Stroke::new(3., t.divider_strong),
    );
    p.line_segment([rail.left_center(), knob], Stroke::new(3., t.accent));
    p.circle_filled(knob, 5., t.accent);
    p.text(
        row.left_center(),
        Align2::LEFT_CENTER,
        "Boost",
        FontId::proportional(12.),
        t.text_primary,
    );
    p.text(
        row.right_center() - vec2(80., 0.),
        Align2::RIGHT_CENTER,
        format!("+{} dB", eq.boost),
        FontId::proportional(13.),
        t.text_secondary,
    );
    let reset = Rect::from_min_size(row.right_top() - vec2(64., -3.), vec2(64., 26.));
    p.rect_filled(reset, 9, t.field_fill);
    p.text(
        reset.center(),
        Align2::CENTER_CENTER,
        "Reset",
        FontId::proportional(13.),
        t.text_primary,
    );
    if ui
        .interact(reset, ui.scope_id().with("eq_reset"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *eq = MusicEq::default();
    }
    dragging
}

use super::*;

pub(super) fn button(
    ui: &mut Ui,
    glyph: &'static str,
    label: &str,
    primary: bool,
    busy: bool,
    t: &ShellTokens,
) -> bool {
    let font = FontId::proportional(13.);
    let fg = if primary {
        t.text_on_accent
    } else {
        t.text_primary
    };
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let (r, resp) = ui.allocate_exact_size(
        vec2(text.size().x + 52., 36.),
        if busy { Sense::hover() } else { Sense::click() },
    );
    let fill = if primary {
        t.accent
    } else if resp.hovered() {
        t.hover_fill
    } else {
        t.field_fill
    };
    ui.painter().rect_filled(r, 18, fill);
    let icon = Rect::from_center_size(r.left_center() + vec2(20., 0.), vec2(17., 17.));
    if busy {
        ui.put(icon, egui::Spinner::new().size(15.).color(t.text_primary));
    } else {
        crate::icons::paint_asset(ui.painter(), icon, glyph, fg);
    }
    ui.painter()
        .galley(r.left_center() + vec2(35., -text.size().y / 2.), text, fg);
    !busy && resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, action: &mut ShellAction) {
    let width = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
    let title = ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        "Network",
        FontId::proportional(29.),
        t.text_primary,
    );
    if width > 760. {
        let pos = title.right_center() + vec2(22., 1.);
        let enabled = state.settings.valor_share.enabled;
        ui.painter()
            .circle_filled(pos, 3.5, if enabled { t.success } else { t.text_muted });
        ui.painter().text(
            pos + vec2(10., 0.),
            Align2::LEFT_CENTER,
            if enabled { "Sharing on" } else { "Sharing off" },
            FontId::proportional(12.),
            t.text_secondary,
        );
    }
    let actions = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        if button(ui, "folder-plus", "Share media", true, false, t) {
            state.open_share_modal("folder", "");
        }
        if button(
            ui,
            "arrows-clockwise",
            "Sync all",
            false,
            state.network_syncing_all,
            t,
        ) {
            state.network_syncing_all = true;
            *action = ShellAction::SyncAllServers;
        }
        if button(
            ui,
            "screencast",
            if state.network_scanning_lan {
                "Scanning"
            } else {
                "Scan nearby"
            },
            false,
            state.network_scanning_lan,
            t,
        ) {
            request_lan_scan(state);
            *action = ShellAction::DiscoverValorPeers;
        }
    };
    if width >= 565. {
        let mut toolbar = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(Layout::right_to_left(Align::Center)),
        );
        let mut actions = actions;
        actions(&mut toolbar);
    } else {
        ui.horizontal_wrapped(actions);
    }
}

fn navigation(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens) {
    let w = ui.available_width();
    let sections = [
        (
            0,
            "plugs",
            "Connect",
            format!("{} nearby", state.discovered_valor_peers.len()),
        ),
        (
            4,
            "books",
            "Servers",
            format!(
                "{} saved  ·  {} items",
                state.settings.media_servers.len(),
                state.all_remote_items.len()
            ),
        ),
        (
            1,
            "desktop",
            "This PC",
            format!("{} share rules", state.settings.valor_share.rules.len()),
        ),
        (2, "sliders", "Transcoding", "Quality & codecs".to_owned()),
        (
            3,
            "screencast",
            "Sync Play",
            if state.active_sync_room.is_some() {
                "In a room"
            } else {
                "Watch together"
            }
            .to_owned(),
        ),
    ];
    let cols = if w >= 605. { 5 } else { 3 };
    let gap = 10.;
    let cell = (w + gap) / cols as f32 - gap;
    let height = if cell < 140. { 83. } else { 98. };
    let (area, _) = ui.allocate_exact_size(
        vec2(
            w,
            (height + gap) * sections.len().div_ceil(cols) as f32 - gap,
        ),
        Sense::hover(),
    );
    for (n, (id, glyph, name, sub)) in sections.into_iter().enumerate() {
        let r = Rect::from_min_size(
            area.min
                + vec2(
                    (n % cols) as f32 * (cell + gap),
                    (n / cols) as f32 * (height + gap),
                ),
            vec2(cell, height),
        );
        let response = ui
            .interact(r, ui.id().with(("network_tab", id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            state.network_active_section = id;
            ui.ctx().request_repaint();
        }
        let selected = state.network_active_section == id;
        let p = ui.painter();
        p.rect(
            r,
            14,
            if selected {
                Color32::from_rgb(79, 20, 32)
            } else if response.hovered() {
                t.hover_fill
            } else {
                t.card_fill
            },
            Stroke::new(
                1.,
                if selected {
                    Color32::from_rgb(172, 39, 57)
                } else {
                    t.card_border
                },
            ),
            egui::StrokeKind::Inside,
        );
        let x = r.left() + if cell < 140. { 10. } else { 16. };
        crate::icons::paint_asset(
            p,
            Rect::from_min_size(pos2(x, r.top() + 12.), vec2(20., 20.)),
            glyph,
            if selected {
                Color32::from_rgb(255, 84, 94)
            } else {
                t.text_secondary
            },
        );
        if selected {
            p.circle_filled(
                r.right_top() + vec2(-17., 18.),
                3.5,
                Color32::from_rgb(255, 68, 78),
            );
        }
        p.text(
            pos2(x, r.bottom() - 33.),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(if cell < 140. { 13. } else { 15. }),
            t.text_primary,
        );
        let font = FontId::proportional(11.5);
        let text =
            crate::ui_helpers::truncate_text_exact(p, &sub, font.clone(), r.right() - x - 6.);
        p.text(
            pos2(x, r.bottom() - 15.),
            Align2::LEFT_CENTER,
            text,
            font,
            t.text_secondary,
        );
    }
}

pub(super) fn discovery(
    ui: &mut Ui,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
    message: &str,
) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 112.), Sense::hover());
    let c = r.center();
    let p = ui.painter();
    for (radius, alpha) in [(51., 26), (39., 47), (27., 75)] {
        p.circle_stroke(
            c,
            radius,
            Stroke::new(1., Color32::from_rgba_unmultiplied(255, 58, 80, alpha)),
        );
    }
    p.circle_filled(c, 25., t.soft_accent);
    crate::icons::paint_asset(
        p,
        Rect::from_center_size(c, vec2(24., 24.)),
        "desktop",
        Color32::from_rgb(255, 86, 97),
    );
    let angle = if state.network_scanning_lan && !state.settings_reduce_motion {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(32));
        ui.input(|i| i.time as f32 * 2.)
    } else {
        -0.7
    };
    p.circle_filled(c + vec2(angle.cos(), angle.sin()) * 39., 3., t.accent);
    ui.vertical_centered(|ui| {
        ui.add_space(6.);
        ui.label(RichText::new(message).size(13.).color(t.text_secondary));
        ui.add_space(14.);
        if button(
            ui,
            "arrows-clockwise",
            if state.network_scanning_lan {
                "Scanning"
            } else {
                "Scan nearby"
            },
            false,
            state.network_scanning_lan,
            t,
        ) {
            request_lan_scan(state);
            *action = ShellAction::DiscoverValorPeers;
        }
    });
}

pub(super) fn render(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    let mut t = crate::music_eq::palette(tokens, true);
    t.card_fill = Color32::from_rgb(26, 24, 29);
    t.card_border = Color32::from_white_alpha(18);
    t.field_fill = Color32::from_rgb(41, 39, 45);
    t.field_border = Color32::from_white_alpha(22);
    t.control_track = Color32::from_rgb(46, 43, 49);
    t.hover_fill = Color32::from_rgb(50, 46, 53);
    t.text_muted = Color32::from_gray(160);
    t.text_tertiary = Color32::from_gray(167);
    t.accent_hover = Color32::from_rgb(249, 31, 42);
    let bounds = ui.max_rect().shrink2(vec2(26., 14.));
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    page.shrink_clip_rect(bounds);
    let ui = &mut page;
    ui.spacing_mut().item_spacing.y = 0.;
    header(ui, state, &t, action);
    ui.add_space(13.);
    navigation(ui, state, &t);
    ui.add_space(22.);
    let active = state.network_active_section;
    crate::ui_helpers::slim_vscroll(ui, ("network_content", active), |ui| {
        ui.spacing_mut().item_spacing.y = 5.;
        ui.set_width((ui.available_width() - 16.).max(240.));
        section(ui, state, &t, textures, action, active);
        ui.add_space(20.);
    });
}

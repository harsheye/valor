use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn button_with_state(
    ui: &mut Ui,
    id: egui::Id,
    glyph: &'static str,
    idle_label: &str,
    busy_label: &str,
    done_label: &str,
    primary: bool,
    busy: bool,
    failed: bool,
    t: &ShellTokens,
) -> bool {
    let variant = if primary {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Default
    };
    let resp = net_button(
        ui,
        id,
        Some(glyph),
        idle_label,
        busy_label,
        done_label,
        variant,
        busy,
        failed,
        t,
        crate::motion::reduced(ui.ctx()),
    );
    !busy && resp.clicked()
}

fn header(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, action: &mut ShellAction) {
    let width = ui.available_width();
    let enabled = state.settings.valor_share.enabled;
    let status_label = if enabled { "Sharing on" } else { "Sharing off" };
    let status_tone = if enabled {
        StatusTone::Success
    } else {
        StatusTone::Neutral
    };
    let has_sync_err = state
        .server_status
        .as_deref()
        .is_some_and(|s| s.to_lowercase().contains("fail") || s.to_lowercase().contains("error"));

    let mut actions = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        if button_with_state(
            ui,
            ui.scope_id().with("nf_hdr_share"),
            "folder-plus",
            "Share media",
            "Share media",
            "Shared",
            true,
            false,
            false,
            t,
        ) {
            state.open_share_modal("folder", "");
        }
        if button_with_state(
            ui,
            ui.scope_id().with("nf_hdr_sync_all"),
            "arrows-clockwise",
            "Sync all",
            "Syncing",
            "Synced",
            false,
            state.network_syncing_all,
            has_sync_err,
            t,
        ) {
            state.network_syncing_all = true;
            *action = ShellAction::SyncAllServers;
        }
        if button_with_state(
            ui,
            ui.scope_id().with("nf_hdr_scan"),
            "screencast",
            "Scan nearby",
            "Scanning LAN",
            "Scan done",
            false,
            state.network_scanning_lan,
            false,
            t,
        ) {
            request_lan_scan(state);
            *action = ShellAction::DiscoverValorPeers;
        }
        if button_with_state(
            ui,
            ui.scope_id().with("nf_hdr_stream"),
            "cloud",
            "Open stream",
            "Open stream",
            "Open stream",
            false,
            false,
            false,
            t,
        ) {
            *action = ShellAction::OpenNetworkStreamDialog;
        }
    };

    if width >= 840. {
        let (r, _) = ui.allocate_exact_size(vec2(width, 46.), Sense::hover());
        let title = ui.painter().text(
            r.left_center(),
            Align2::LEFT_CENTER,
            "Network",
            FontId::proportional(28.),
            t.text_primary,
        );
        paint_status_badge_at(
            ui.painter(),
            title.right_center() + vec2(14., 1.),
            Align2::LEFT_CENTER,
            status_label,
            status_tone,
            t,
        );
        let mut toolbar = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(Layout::right_to_left(Align::Center)),
        );
        actions(&mut toolbar);
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            ui.label(
                RichText::new("Network")
                    .size(26.)
                    .strong()
                    .color(t.text_primary),
            );
            status_badge(ui, status_label, status_tone, t);
        });
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8., 8.);
            if button_with_state(
                ui,
                ui.scope_id().with("nf_hdr_stream_wrap"),
                "cloud",
                "Open stream",
                "Open stream",
                "Open stream",
                false,
                false,
                false,
                t,
            ) {
                *action = ShellAction::OpenNetworkStreamDialog;
            }
            if button_with_state(
                ui,
                ui.scope_id().with("nf_hdr_scan_wrap"),
                "screencast",
                "Scan nearby",
                "Scanning LAN",
                "Scan done",
                false,
                state.network_scanning_lan,
                false,
                t,
            ) {
                request_lan_scan(state);
                *action = ShellAction::DiscoverValorPeers;
            }
            if button_with_state(
                ui,
                ui.scope_id().with("nf_hdr_sync_all_wrap"),
                "arrows-clockwise",
                "Sync all",
                "Syncing",
                "Synced",
                false,
                state.network_syncing_all,
                has_sync_err,
                t,
            ) {
                state.network_syncing_all = true;
                *action = ShellAction::SyncAllServers;
            }
            if button_with_state(
                ui,
                ui.scope_id().with("nf_hdr_share_wrap"),
                "folder-plus",
                "Share media",
                "Share media",
                "Shared",
                true,
                false,
                false,
                t,
            ) {
                state.open_share_modal("folder", "");
            }
        });
    }
}

fn section_order(id: usize) -> i32 {
    match id {
        0 => 0,
        4 => 1,
        1 => 2,
        2 => 3,
        3 => 4,
        _ => 0,
    }
}

fn order_to_section(order: i32) -> usize {
    match order {
        0 => 0,
        1 => 4,
        2 => 1,
        3 => 2,
        4 => 3,
        _ => 0,
    }
}

fn navigation(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens) {
    let sections: [(usize, &str, Option<usize>); 5] = [
        (0, "Connect", Some(state.discovered_valor_peers.len()).filter(|&n| n > 0)),
        (4, "Servers", Some(state.settings.media_servers.len()).filter(|&n| n > 0)),
        (1, "This PC", None),
        (2, "Transcoding", None),
        (3, "Sync Play", None),
    ];

    let full_w = ui.available_width().max(220.);
    let bar_h = 40.0;
    let (bar_rect, _) = ui.allocate_exact_size(vec2(full_w, bar_h), Sense::hover());
    ui.painter().hline(
        bar_rect.x_range(),
        bar_rect.bottom(),
        Stroke::new(1., t.divider),
    );
    let slot = (full_w / sections.len() as f32).clamp(72.0, 128.0);
    let total_w = slot * sections.len() as f32;
    let first = bar_rect.left();
    let _ = total_w;

    let mut active_key = None;
    let mut active_rect = None;

    for (idx, (id, name, count)) in sections.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(first + idx as f32 * slot, bar_rect.top()), vec2(slot, bar_h));
        let resp = ui
            .interact(r, ui.scope_id().with(("nf_net_tab", id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            state.network_active_section = id;
            ui.ctx().request_repaint();
        }
        let selected = state.network_active_section == id;
        let text_col = if selected || resp.hovered() {
            t.text_primary
        } else {
            t.text_secondary
        };
        let p = ui.painter();
        let label_galley = p.layout_no_wrap(
            name.to_owned(),
            FontId::proportional(if slot < 92.0 { 12.5 } else { 14.0 }),
            text_col,
        );
        let underline_w = if let Some(c) = count {
            let c_str = c.to_string();
            let c_galley = p.layout_no_wrap(
                c_str,
                FontId::proportional(11.),
                if selected { t.text_primary } else { t.text_secondary },
            );
            let badge_w = (c_galley.size().x + 12.).max(20.);
            let total_inner = label_galley.size().x + 6. + badge_w;
            let start_x = r.center().x - total_inner * 0.5;
            p.galley(
                pos2(start_x, r.center().y - label_galley.size().y * 0.5),
                label_galley,
                text_col,
            );
            let badge_rect = Rect::from_center_size(
                pos2(start_x + total_inner - badge_w * 0.5, r.center().y),
                vec2(badge_w, 18.),
            );
            p.rect_filled(
                badge_rect,
                CornerRadius::same(6),
                if selected {
                    t.accent.gamma_multiply(0.24)
                } else {
                    t.field_fill
                },
            );
            p.galley(
                badge_rect.center() - c_galley.size() * 0.5,
                c_galley,
                if selected { t.text_primary } else { t.text_secondary },
            );
            total_inner + 14.0
        } else {
            let w = label_galley.size().x + 14.0;
            p.galley(r.center() - label_galley.size() * 0.5, label_galley, text_col);
            w
        };
        if selected {
            active_key = Some(idx);
            active_rect = Some(Rect::from_center_size(
                pos2(r.center().x, bar_rect.bottom() - 1.5),
                vec2(underline_w.min(slot - 4.0), 3.0),
            ));
        }
    }

    if let Some(glide_r) = crate::ui_helpers::arke_glide_rect(
        ui,
        egui::Id::unique("valor_network_tabs_glide"),
        active_key,
        active_rect,
        state.settings_reduce_motion,
    ) {
        ui.painter().rect_filled(glide_r, CornerRadius::same(2), t.accent);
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
    for (radius, alpha) in [(51., 28), (39., 48), (27., 78)] {
        p.circle_stroke(
            c,
            radius,
            Stroke::new(1., Color32::from_rgba_unmultiplied(255, 58, 80, alpha)),
        );
    }

    // Color-only sweeping radar wedge (zero circular dots).
    let angle = if state.network_scanning_lan && !state.settings_reduce_motion {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(24));
        ui.input(|i| i.time as f32 * 2.4)
    } else {
        -0.75
    };
    let span = 0.65_f32;
    let mut wedge_pts = Vec::with_capacity(10);
    wedge_pts.push(c);
    for step in 0..=8 {
        let a = angle - span * (step as f32 / 8.0);
        wedge_pts.push(c + vec2(a.cos(), a.sin()) * 50.0);
    }
    p.add(egui::Shape::convex_polygon(
        wedge_pts,
        Color32::from_rgba_unmultiplied(
            t.accent.r(),
            t.accent.g(),
            t.accent.b(),
            if state.network_scanning_lan { 42 } else { 20 },
        ),
        Stroke::NONE,
    ));

    p.circle_filled(c, 25., t.soft_accent);
    crate::icons::paint_asset(
        p,
        Rect::from_center_size(c, vec2(24., 24.)),
        "desktop",
        Color32::from_rgb(255, 86, 97),
    );
    ui.vertical_centered(|ui| {
        ui.add_space(6.);
        ui.label(RichText::new(message).size(13.).color(t.text_secondary));
        ui.add_space(14.);
        if button_with_state(
            ui,
            ui.scope_id().with("nf_discovery_scan"),
            "screencast",
            "Scan nearby",
            "Scanning LAN",
            "Scan done",
            false,
            state.network_scanning_lan,
            false,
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
    t.card_fill = Color32::from_rgb(22, 20, 26);
    t.card_border = Color32::from_white_alpha(20);
    t.field_fill = Color32::from_rgb(33, 31, 38);
    t.field_border = Color32::from_white_alpha(24);
    t.control_track = Color32::from_rgb(30, 28, 35);
    t.hover_fill = Color32::from_rgb(44, 41, 50);
    t.text_muted = Color32::from_gray(160);
    t.text_tertiary = Color32::from_gray(167);
    t.accent_hover = Color32::from_rgb(249, 31, 42);
    let bounds = ui.max_rect().shrink2(vec2(26., 14.));
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
    page.shrink_clip_rect(bounds);
    let ui = &mut page;
    ui.spacing_mut().item_spacing.y = 0.;
    header(ui, state, &t, action);
    ui.add_space(14.);
    navigation(ui, state, &t);
    ui.add_space(18.);
    let active = state.network_active_section;
    let slide = crate::netflix_library::tab_slide_transition(
        ui,
        egui::Id::unique("valor_network_tab_slide"),
        section_order(active),
        state.settings_reduce_motion,
    );
    let body_rect = ui.available_rect_before_wrap();
    let render_net_layer =
        |ui: &mut Ui,
         state: &mut ShellState,
         textures: &mut LruTextureCache,
         layer_action: &mut ShellAction,
         sec: usize,
         dx: f32,
         opacity: f32| {
            let mut layer_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("nf_net_layer", sec))
                    .max_rect(body_rect.translate(vec2(dx, 0.0))),
            );
            layer_ui.set_clip_rect(body_rect);
            if opacity < 0.999 {
                layer_ui.set_opacity(opacity);
            }
            crate::ui_helpers::slim_vscroll(&mut layer_ui, ("network_content", sec), |ui| {
                ui.spacing_mut().item_spacing.y = 5.;
                ui.set_width((ui.available_width() - 16.).max(240.));
                section(ui, state, &t, textures, layer_action, sec);
                ui.add_space(20.);
            });
        };
    if let Some(out) = slide.outgoing {
        let mut dummy = ShellAction::None;
        render_net_layer(
            ui,
            state,
            textures,
            &mut dummy,
            order_to_section(out.tab),
            out.dx,
            out.opacity,
        );
    }
    let inc = slide.incoming;
    render_net_layer(
        ui,
        state,
        textures,
        action,
        order_to_section(inc.tab),
        inc.dx,
        inc.opacity,
    );
}

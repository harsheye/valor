use super::*;

fn heading(ui: &mut Ui, t: &ShellTokens, name: &str, count: usize, cta: &str) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let title = ui.painter().text(
        row.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(20.),
        t.text_primary,
    );
    let badge = Rect::from_center_size(title.right_center() + vec2(23., 0.), vec2(30., 22.));
    ui.painter().rect_filled(badge, 11, t.field_fill);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        count.to_string(),
        FontId::proportional(12.),
        t.text_secondary,
    );
    let mut controls = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row)
            .layout(Layout::right_to_left(Align::Center)),
    );
    netflix::button(&mut controls, "plus", cta, true, false, t)
}

struct Card<'a> {
    key: &'a str,
    glyph: &'static str,
    name: &'a str,
    detail: String,
    status: String,
    color: Color32,
    note: Option<&'a str>,
}

impl Card<'_> {
    fn show(&self, ui: &mut Ui, t: &ShellTokens, actions: impl FnOnce(&mut Ui)) {
        let (rect, _) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                if self.note.is_some() { 112. } else { 82. },
            ),
            Sense::hover(),
        );
        let p = ui.painter();
        p.rect(
            rect,
            14,
            t.card_fill,
            Stroke::new(1., t.card_border),
            egui::StrokeKind::Inside,
        );
        let row = Rect::from_min_size(rect.min, vec2(rect.width(), 82.));
        let tile = Rect::from_center_size(row.left_center() + vec2(42., 0.), vec2(48., 48.));
        p.rect_filled(tile, 14, t.soft_accent);
        crate::icons::paint_asset(p, tile.shrink(12.), self.glyph, t.accent);
        let label = row.left_center() + vec2(82., 0.);
        let controls = Rect::from_min_max(
            pos2(row.right() - 254., row.top()),
            row.right_bottom() - vec2(14., 0.),
        );
        let max = (controls.left() - label.x - 12.).max(48.);
        let font = FontId::proportional(16.);
        let name = crate::ui_helpers::truncate_text_exact(p, self.name, font.clone(), max - 110.);
        let title = p.text(
            label - vec2(0., 11.),
            Align2::LEFT_CENTER,
            name,
            font,
            t.text_primary,
        );
        let point = title.right_center() + vec2(16., 0.);
        p.circle_filled(point, 3., self.color);
        p.text(
            point + vec2(9., 0.),
            Align2::LEFT_CENTER,
            &self.status,
            FontId::proportional(12.),
            self.color,
        );
        let font = FontId::proportional(12.5);
        p.text(
            label + vec2(0., 13.),
            Align2::LEFT_CENTER,
            crate::ui_helpers::truncate_text_exact(p, &self.detail, font.clone(), max),
            font,
            t.text_secondary,
        );
        if let Some(note) = self.note {
            let font = FontId::proportional(12.);
            let text =
                crate::ui_helpers::truncate_text_exact(p, note, font.clone(), rect.width() - 104.);
            p.text(
                label + vec2(0., 44.),
                Align2::LEFT_CENTER,
                text,
                font,
                t.warning,
            );
        }
        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(self.key)
                .max_rect(controls)
                .layout(Layout::right_to_left(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 8.;
        actions(&mut tools);
        ui.add_space(5.);
    }
}

fn empty(ui: &mut Ui, t: &ShellTokens, glyph: &'static str, title: &str, help: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 108.), Sense::hover());
    let p = ui.painter();
    p.rect(
        row,
        14,
        t.card_fill,
        Stroke::new(1., t.card_border),
        egui::StrokeKind::Inside,
    );
    let tile = Rect::from_center_size(row.left_center() + vec2(47., 0.), vec2(52., 52.));
    p.rect_filled(tile, 16, t.soft_accent);
    crate::icons::paint_asset(p, tile.shrink(12.), glyph, t.accent);
    p.text(
        row.left_center() + vec2(90., -12.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(16.),
        t.text_primary,
    );
    p.text(
        row.left_center() + vec2(90., 13.),
        Align2::LEFT_CENTER,
        help,
        FontId::proportional(13.),
        t.text_secondary,
    );
}

pub(super) fn servers(
    ui: &mut Ui,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
) {
    let servers = &state.settings.media_servers;
    if heading(ui, t, "Connected servers", servers.len(), "Add server") {
        state.network_active_section = 0;
        state.network_scroll_target = Some(0);
    }
    ui.add_space(7.);
    if servers.is_empty() {
        empty(
            ui,
            t,
            "plugs",
            "No servers connected",
            "Add a Valor, Jellyfin or Plex server to browse its library.",
        );
        return;
    }
    let mut counts = std::collections::HashMap::new();
    for item in &state.all_remote_items {
        *counts.entry(item.server_id.as_str()).or_insert(0usize) += 1;
    }
    let message = state.server_status.as_deref().unwrap_or_default();
    let belongs = |name: &str| {
        message
            .strip_prefix(name)
            .and_then(|m| m.strip_prefix(": "))
    };
    if !message.is_empty() && !servers.iter().any(|s| belongs(&s.name).is_some()) {
        ui.label(RichText::new(message).size(13.).color(t.text_secondary));
        ui.add_space(4.);
    }
    let mut edit = None;
    for srv in servers {
        let syncing = state.network_syncing_server_id.as_deref() == Some(&srv.id);
        let note = belongs(&srv.name);
        let failed = note.is_some_and(|s| {
            s.to_lowercase().contains("fail") || s.to_lowercase().contains("error")
        });
        let (status, color) = if syncing {
            ("Syncing", t.accent)
        } else if failed {
            ("Unavailable", t.warning)
        } else {
            ("Saved", t.text_secondary)
        };
        let count = counts.get(srv.id.as_str()).copied().unwrap_or_default();
        Card {
            key: &srv.id,
            glyph: "desktop",
            name: &srv.name,
            status: status.into(),
            color,
            note,
            detail: format!(
                "{}   ·   {}   ·   {count} cached items",
                srv.kind.to_uppercase(),
                srv.base_url
            ),
        }
        .show(ui, t, |ui| {
            let id = egui::Id::new("net_server_row_menu");
            let (r, clicked) = dots_menu_button(ui, t);
            if clicked {
                net_row_menu_toggle(ui, id, &srv.id, r);
            }
            let options: &[&str] = if srv.kind == "valor" {
                &["Update access", "Delete"]
            } else {
                &["Delete"]
            };
            match net_row_menu_popover(ui, t, id, &srv.id, r, options, None).as_deref() {
                Some("Update access") => edit = Some(srv.clone()),
                Some("Delete") => *action = ShellAction::DeleteServer(srv.id.clone()),
                _ => {}
            }
            if netflix::button(ui, "folder-open", "Open", false, false, t) {
                state.network_folder.clear();
                state.network_browsing_server_id = Some(srv.id.clone());
                state.network_selected_remote_ids.clear();
            }
            if netflix::button(ui, "arrows-clockwise", "Sync", false, syncing, t) {
                state.network_syncing_server_id = Some(srv.id.clone());
                *action = ShellAction::BrowseServer(srv.id.clone());
            }
        });
    }
    if let Some(srv) = edit {
        state.edit_peer_access(&srv);
    }
}

pub(super) fn rules(
    ui: &mut Ui,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
) {
    if heading(
        ui,
        t,
        "Share rules",
        state.settings.valor_share.rules.len(),
        "Add rule",
    ) {
        state.open_share_modal("folder", "");
    }
    ui.add_space(7.);
    if state.settings.valor_share.rules.is_empty() {
        empty(
            ui,
            t,
            "folder-plus",
            "No sharing rules yet",
            "Choose a folder, file or library and set who can access it.",
        );
        return;
    }
    let now = chrono::Utc::now().timestamp();
    for rule in &state.settings.valor_share.rules {
        let (kind, glyph) = match rule.scope_kind.as_str() {
            "folder" => ("Folder", "folder"),
            "item" => ("File", "film-strip"),
            _ => ("Library", "books"),
        };
        let access = if rule.access_mode == "password" {
            "Password protected"
        } else {
            "Open LAN"
        };
        let used = rule.one_play_only && rule.plays_completed >= 1;
        let expired = rule.expires_at_unix.is_some_and(|v| v <= now);
        let status = if used {
            "Used"
        } else if expired {
            "Expired"
        } else if !rule.enabled {
            "Paused"
        } else if !rule.is_active_at(now) {
            "Scheduled"
        } else {
            "Active"
        };
        let limit = if used {
            "Play used".into()
        } else if expired {
            "Time limit reached".into()
        } else if rule.one_play_only {
            "One play".into()
        } else if let Some(end) = rule.expires_at_unix {
            format!("{} min left", ((end - now) + 59) / 60)
        } else {
            "No expiry".into()
        };
        Card {
            key: &rule.id,
            glyph,
            name: &rule.label,
            status: status.into(),
            note: None,
            color: if status == "Active" {
                t.success
            } else {
                t.text_secondary
            },
            detail: format!("{kind}   ·   {access}   ·   {limit}"),
        }
        .show(ui, t, |ui| {
            let id = egui::Id::new("net_share_row_menu");
            let (r, clicked) = dots_menu_button(ui, t);
            if clicked {
                net_row_menu_toggle(ui, id, &rule.id, r);
            }
            if net_row_menu_popover(ui, t, id, &rule.id, r, &["Remove"], None).is_some() {
                *action = ShellAction::DeleteValorShareRule(rule.id.clone());
            }
            if !used && !expired {
                let (glyph, label) = if rule.enabled {
                    ("pause", "Pause")
                } else {
                    ("play", "Resume")
                };
                if netflix::button(ui, glyph, label, false, false, t) {
                    *action = ShellAction::ToggleValorShareRule(rule.id.clone());
                }
            }
        });
    }
}

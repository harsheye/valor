use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CardSlot {
    HeaderActions,
    ErrorFooter,
}

struct CardContent<'a> {
    glyph: &'static str,
    name: &'a str,
    detail: &'a str,
    status: &'a str,
    tone: StatusTone,
    note: Option<&'a str>,
}

fn card_row(
    ui: &mut Ui,
    t: &ShellTokens,
    key: &str,
    CardContent { glyph, name, detail, status, tone, note }: CardContent<'_>,
    mut render_slot: impl FnMut(&mut Ui, CardSlot),
) {
    let has_note = note.is_some();
    let row_h = if has_note { 126. } else { 74. };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
    {
        let p = ui.painter();
        let top_row = Rect::from_min_size(rect.min, vec2(rect.width(), 74.));
        let tile = Rect::from_center_size(top_row.left_center() + vec2(34., 0.), vec2(42., 42.));
        p.rect_filled(tile, 10, t.soft_accent);
        crate::icons::paint_asset(p, tile.shrink(11.), glyph, t.accent);

        let label_x = top_row.left() + 68.;
        let actions_w = (top_row.width() * 0.44).clamp(150., 250.);
        let controls = Rect::from_min_max(
            pos2(top_row.right() - actions_w, top_row.top()),
            top_row.right_bottom() - vec2(12., 0.),
        );
        let max_text_w = (controls.left() - label_x - 10.).max(48.);
        let font = FontId::proportional(14.5);
        let name_txt = crate::ui_helpers::truncate_text_exact(
            p,
            name,
            font.clone(),
            (max_text_w - 104.).max(48.),
        );
        let title = p.text(
            pos2(label_x, top_row.center().y - 10.),
            Align2::LEFT_CENTER,
            name_txt,
            font,
            t.text_primary,
        );
        paint_status_badge_at(
            p,
            title.right_center() + vec2(10., 0.),
            Align2::LEFT_CENTER,
            status,
            tone,
            t,
        );
        let detail_font = FontId::proportional(12.);
        p.text(
            pos2(label_x, top_row.center().y + 12.),
            Align2::LEFT_CENTER,
            crate::ui_helpers::truncate_text_exact(p, detail, detail_font.clone(), max_text_w),
            detail_font,
            t.text_secondary,
        );

        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(key)
                .max_rect(controls)
                .layout(Layout::right_to_left(Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 6.;
        render_slot(&mut tools, CardSlot::HeaderActions);
    }

    if let Some(note_txt) = note {
        let err_rect = Rect::from_min_max(
            pos2(rect.left() + 14., rect.top() + 72.),
            pos2(rect.right() - 14., rect.bottom() - 8.),
        );
        ui.painter().rect(
            err_rect,
            CornerRadius::same(NET_INPUT_RADIUS),
            t.danger_bg,
            Stroke::new(1., t.danger_border),
            egui::StrokeKind::Inside,
        );
        let mut err_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("card_note", key))
                .max_rect(err_rect.shrink2(vec2(12., 4.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        err_ui.spacing_mut().item_spacing.x = 8.;
        let avail_text = (err_rect.width() - 210.).max(80.);
        let msg = crate::ui_helpers::truncate_text_exact(
            err_ui.painter(),
            note_txt,
            FontId::proportional(12.),
            avail_text,
        );
        err_ui.label(RichText::new(msg).size(12.).color(t.danger_text));
        err_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            render_slot(ui, CardSlot::ErrorFooter);
        });
    }
}

fn empty_row(ui: &mut Ui, t: &ShellTokens, glyph: &'static str, title: &str, help: &str) {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(18, 18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.;
                let (tile, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
                ui.painter().rect_filled(tile, CornerRadius::same(10), t.soft_accent);
                crate::icons::paint_asset(ui.painter(), tile.shrink(11.), glyph, t.accent);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(14.5).strong().color(t.text_primary));
                    ui.add_space(2.);
                    ui.label(RichText::new(help).size(12.5).color(t.text_secondary));
                });
            });
        });
}

pub(super) fn servers(
    ui: &mut Ui,
    state: &mut ShellState,
    t: &ShellTokens,
    action: &mut ShellAction,
) {
    let servers = state.settings.media_servers.clone();
    let mut counts = std::collections::HashMap::new();
    for item in &state.all_remote_items {
        *counts.entry(item.server_id.as_str()).or_insert(0usize) += 1;
    }
    let message = state.server_status.as_deref().unwrap_or_default().to_owned();
    let belongs = |name: &str| {
        message
            .strip_prefix(name)
            .and_then(|m| m.strip_prefix(": "))
    };
    let mut edit = None;

    section_card(ui, t, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(20, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.label(
                        RichText::new("Connected servers")
                            .size(16.)
                            .strong()
                            .color(t.text_primary),
                    );
                    status_badge(ui, &servers.len().to_string(), StatusTone::Neutral, t);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if net_action_button(
                            ui,
                            "srv_card_add_server",
                            Some("plus"),
                            "Add server",
                            ButtonVariant::Default,
                            t,
                        )
                        .clicked()
                        {
                            state.network_active_section = 0;
                            state.network_scroll_target = Some(0);
                        }
                    });
                });
            });

        if !message.is_empty() && !servers.iter().any(|s| belongs(&s.name).is_some()) {
            let low = message.to_lowercase();
            if low.contains("fail") || low.contains("error") || low.contains("denied") {
                row_divider(ui, t);
                Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        net_error_banner(ui, "Server sync issue", &message, t, |ui| {
                            if net_action_button(
                                ui,
                                "srv_banner_retry",
                                Some("arrows-clockwise"),
                                "Retry all",
                                ButtonVariant::Primary,
                                t,
                            )
                            .clicked()
                            {
                                state.network_syncing_all = true;
                                *action = ShellAction::SyncAllServers;
                            }
                        });
                    });
            }
        }

        row_divider(ui, t);
        if servers.is_empty() {
            empty_row(
                ui,
                t,
                "plugs",
                "No servers connected",
                "Add a Valor, Jellyfin or Plex server to browse its library.",
            );
            return;
        }

        for (idx, srv) in servers.iter().enumerate() {
            if idx > 0 {
                row_divider(ui, t);
            }
            let syncing = state.network_syncing_server_id.as_deref() == Some(&srv.id);
            let note = belongs(&srv.name);
            let failed = note.is_some_and(|s| {
                let l = s.to_lowercase();
                l.contains("fail")
                    || l.contains("error")
                    || l.contains("denied")
                    || l.contains("unavail")
            });
            let count = counts.get(srv.id.as_str()).copied().unwrap_or_default();
            let (status, tone) = if syncing {
                ("Syncing", StatusTone::Active)
            } else if failed {
                ("Unavailable", StatusTone::Danger)
            } else if count > 0 || srv.last_seen_at > 0 {
                ("Online", StatusTone::Success)
            } else {
                ("Saved", StatusTone::Neutral)
            };
            let detail = format!(
                "{}  |  {}  |  {} cached items",
                srv.kind.to_uppercase(),
                srv.base_url,
                count
            );
            card_row(
                ui,
                t,
                &srv.id,
                CardContent { glyph: "desktop", name: &srv.name, detail: &detail, status, tone, note },
                |ui, slot| match slot {
                    CardSlot::HeaderActions => {
                        let id = egui::Id::unique("net_server_row_menu");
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
                        if net_action_button(
                            ui,
                            ("srv_open", &srv.id),
                            Some("folder-open"),
                            "Open",
                            ButtonVariant::Default,
                            t,
                        )
                        .clicked()
                        {
                            state.network_folder.clear();
                            state.network_browsing_server_id = Some(srv.id.clone());
                            state.network_selected_remote_ids.clear();
                        }
                        if netflix::button_with_state(
                            ui,
                            ui.scope_id().with(("srv_sync", &srv.id)),
                            "arrows-clockwise",
                            "Sync",
                            "Syncing",
                            "Synced",
                            false,
                            syncing,
                            failed,
                            t,
                        ) {
                            state.network_syncing_server_id = Some(srv.id.clone());
                            *action = ShellAction::BrowseServer(srv.id.clone());
                        }
                    }
                    CardSlot::ErrorFooter => {
                        if net_action_button(
                            ui,
                            ("srv_err_retry", &srv.id),
                            Some("arrows-clockwise"),
                            "Retry",
                            ButtonVariant::Primary,
                            t,
                        )
                        .clicked()
                        {
                            state.network_syncing_server_id = Some(srv.id.clone());
                            *action = ShellAction::BrowseServer(srv.id.clone());
                        }
                        if srv.kind == "valor"
                            && net_action_button(
                                ui,
                                ("srv_err_auth", &srv.id),
                                Some("lock-simple"),
                                "Update access",
                                ButtonVariant::Default,
                                t,
                            )
                            .clicked()
                        {
                            edit = Some(srv.clone());
                        }
                    }
                },
            );
        }
    });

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
    let rules = state.settings.valor_share.rules.clone();
    section_card(ui, t, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.label(
                        RichText::new("Share rules")
                            .size(15.5)
                            .strong()
                            .color(t.text_primary),
                    );
                    status_badge(ui, &rules.len().to_string(), StatusTone::Neutral, t);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if net_action_button(
                            ui,
                            "rules_card_add",
                            Some("plus"),
                            "Add rule",
                            ButtonVariant::Default,
                            t,
                        )
                        .clicked()
                        {
                            state.open_share_modal("folder", "");
                        }
                    });
                });
            });

        row_divider(ui, t);
        if rules.is_empty() {
            empty_row(
                ui,
                t,
                "folder-plus",
                "No sharing rules yet",
                "Choose a folder, file or library and set who can access it.",
            );
            return;
        }

        let now = chrono::Utc::now().timestamp();
        for (idx, rule) in rules.iter().enumerate() {
            if idx > 0 {
                row_divider(ui, t);
            }
            let (kind, glyph) = match rule.scope_kind.as_str() {
                "folder" => ("Folder", "folder"),
                "item" => ("File", "film-strip"),
                _ => ("Library", "books"),
            };
            let access = if rule.access_mode == "password" {
                "Password"
            } else {
                "Open LAN"
            };
            let used = rule.one_play_only && rule.plays_completed >= 1;
            let expired = rule.expires_at_unix.is_some_and(|v| v <= now);
            let (status, tone) = if used {
                ("Used", StatusTone::Neutral)
            } else if expired {
                ("Expired", StatusTone::Danger)
            } else if !rule.enabled {
                ("Paused", StatusTone::Warning)
            } else if !rule.is_active_at(now) {
                ("Scheduled", StatusTone::Warning)
            } else {
                ("Active", StatusTone::Success)
            };
            let limit = if used {
                "Play used".into()
            } else if expired {
                "Expired".into()
            } else if rule.one_play_only {
                "One play".into()
            } else if let Some(end) = rule.expires_at_unix {
                format!("{} min left", ((end - now) + 59) / 60)
            } else {
                "No expiry".into()
            };
            let detail = format!("{kind}  |  {access}  |  {limit}");
            card_row(
                ui,
                t,
                &rule.id,
                CardContent { glyph, name: &rule.label, detail: &detail, status, tone, note: None },
                |ui, slot| {
                    if slot != CardSlot::HeaderActions {
                        return;
                    }
                    let id = egui::Id::unique("net_share_row_menu");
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
                        if net_action_button(
                            ui,
                            ("rule_toggle", &rule.id),
                            Some(glyph),
                            label,
                            ButtonVariant::Default,
                            t,
                        )
                        .clicked()
                        {
                            *action = ShellAction::ToggleValorShareRule(rule.id.clone());
                        }
                    }
                },
            );
        }
    });
}

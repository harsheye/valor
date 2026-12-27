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
    let compact = ui.available_width() < 540.;
    let header_h = if compact { 118. } else { 74. };
    let row_h = header_h + if has_note { 52. } else { 0. };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
    {
        let p = ui.painter();
        let top_row = Rect::from_min_size(rect.min, vec2(rect.width(), 74.));
        let tile = Rect::from_center_size(top_row.left_center() + vec2(34., 0.), vec2(42., 42.));

        crate::icons::paint_asset(p, tile.shrink(11.), glyph, t.text_secondary);

        let label_x = top_row.left() + 68.;
        let controls = if compact {
            Rect::from_min_max(rect.min + vec2(12., 70.), rect.right_top() + vec2(-12., header_h))
        } else {
            Rect::from_min_max(top_row.right_top() - vec2(244., 0.), top_row.right_bottom() - vec2(12., 0.))
        };
        let text_end = if compact { rect.right() - 14. } else { controls.left() - 10. };
        let max_text_w = (text_end - label_x).max(48.);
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
            pos2(rect.left() + 14., rect.top() + header_h - 2.),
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
                crate::icons::paint_asset(ui.painter(), tile.shrink(11.), glyph, t.text_secondary);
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
) -> Panel {
    let servers = state.settings.media_servers.clone();
    let mut counts = std::collections::HashMap::new();
    for item in &state.all_remote_items {
        *counts.entry(item.server_id.as_str()).or_insert(0usize) += 1;
    }
    let batch_failed=state.sync_outcome()==Some(false);
    let message = if batch_failed {
        "Sync failed for one or more servers. Check access and retry.".to_owned()
    } else { state.server_status.as_deref().unwrap_or_default().to_owned() };
    let belongs = |name: &str| {
        message
            .strip_prefix(name)
            .and_then(|m| m.strip_prefix(": "))
    };
    let mut edit = None;

    let panel = pending_panel(ui, t, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(20, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.label(
                        RichText::new("Saved servers")
                            .size(16.)
                            .strong()
                            .color(t.text_primary),
                    );
                    status_badge(ui, &servers.len().to_string(), StatusTone::Neutral, t);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} cached items", state.all_remote_items.len()))
                            .size(12.).color(t.text_secondary));
                    });
                });
            });

        if !message.is_empty() && !servers.iter().any(|s| belongs(&s.name).is_some()) {
            let low = message.to_lowercase();
            if batch_failed || low.contains("fail") || low.contains("error") || low.contains("denied") {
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
            let syncing = state.sync_results.get(&srv.id) == Some(&None);
            let note = belongs(&srv.name);
            let failed = state.sync_results.get(&srv.id) == Some(&Some(false)) || note.is_some_and(|s| {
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
            } else if state.connected_server_ids.contains(&srv.id) {
                ("Online", StatusTone::Success)
            } else if count > 0 {
                ("Cached", StatusTone::Neutral)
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
                        let options: &[&str] = &["Edit server", "Delete"];
                        match net_row_menu_popover(ui, t, id, &srv.id, r, options, None).as_deref() {
                            Some("Edit server") => edit = Some(srv.clone()),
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
                            state.sync_results.get(&srv.id).copied().flatten(),
                            t,
                        ) {
                            state.sync_results.insert(srv.id.clone(), None);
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
                            state.sync_results.insert(srv.id.clone(), None);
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
    panel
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
                        RichText::new("Sharing rules")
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
            } else if state.settings.valor_share.private_sharing {
                "Direct requests"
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
            if rule.scope_kind == "item" && rule.is_active_at(now) {
                ui.push_id(("file_links", &rule.id), |ui| {
                    Frame::new().inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 14 })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.;
                            let base = state.share_server_urls.first()
                                .filter(|_| state.settings.valor_share.enabled);
                            if let Some(base) = base {
                                let path = valor_player::download::lan_link::watch_path(
                                    &rule.id, state.settings.skin_id.eq_ignore_ascii_case("netflix"),
                                );
                                let url = format!("{}{path}", base.trim_end_matches('/'));
                                if file_link(ui, t, "Copy link", &url) {
                                    ui.ctx().copy_text(url);
                                    state.status_toast = Some(("Link copied".into(), std::time::Instant::now()));
                                }
                            } else {
                                let message = if state.settings.valor_share.enabled {
                                    "Connect to a local network to get this file’s link."
                                } else { "Start the server to get this file’s link." };
                                ui.label(RichText::new(message).size(13.).color(t.text_secondary));
                            }
                        });
                });
            }
        }
    });
}

fn file_link(ui: &mut Ui, t: &ShellTokens, label: &'static str, url: &str) -> bool {
    let mut copied = false;
    Frame::new().fill(t.control_track).stroke(Stroke::new(1., t.card_border))
        .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
        .inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            let width = ui.available_width();
            let compact = width < 460.;
            let text = RichText::new(url).font(FontId::new(12., FontFamily::Monospace)).color(t.text_primary);
            let button = |ui: &mut Ui| net_action_button(ui, label, None, label, ButtonVariant::Default, t).clicked();
            if compact {
                ui.set_width(width);
                ui.add(egui::Label::new(text).wrap().selectable(true));
                copied = button(ui);
            } else {
                ui.allocate_ui_with_layout(vec2(width, NET_BTN_H), Layout::right_to_left(Align::Center), |ui| {
                    copied = button(ui);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.), Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(text).wrap().selectable(true));
                    });
                });
            }
        });
    copied
}

#[test]
fn file_rule_displays_and_copies_one_watch_link() {
    for width in [360., 980.] {
        {
            let label = "Copy link";
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.settings.valor_share.enabled = true;
            state.share_server_urls.push("http://192.168.0.10:9472".into());
            state.settings.valor_share.rules.clear();
            state.settings.valor_share.rules.push(valor_core::settings::ValorShareRule {
                id: "abc".into(), scope_kind: "item".into(), enabled: true,
                label: "Movie".into(), ..Default::default()
            });
            let url = format!("http://192.168.0.10:9472{}", valor_player::download::lan_link::watch_path("abc", true));
            assert!(url.starts_with("http://192.168.0.10:9472/watch/"));
            state.settings.skin_id = "netflix".into();
            let mut pos = Pos2::ZERO;
            for frame in 0..5 {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                    ..Default::default()
                };
                if frame >= 3 {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: frame == 3,
                        modifiers: Default::default(),
                    });
                }
                let mut out = ctx.run_ui(input, |ui| {
                    rules(ui, &mut state, &ShellTokens::from_skin_id("netflix"), &mut ShellAction::None);
                });
                out.textures_delta.clear();
                let mut visible = false;
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.text() == label { pos = t.pos + t.galley.size() * 0.5; }
                        visible |= t.galley.text() == url;
                    }
                }
                if frame == 4 {
                    assert!(visible);
                    assert!(out.platform_output.commands.iter().any(|cmd| matches!(cmd,
                        egui::OutputCommand::CopyText(s) if s == &url)), "{width} {label} {pos:?}");
                }
            }
        }
    }
}

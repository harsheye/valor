use crate::cnx_kit::cnx_select;
use crate::settings_components::{
    action_button, paint_focus_ring, row_divider, section_card, segmented_control,
    setting_row, toggle, ButtonVariant, CARD_RADIUS,
};
use crate::shell::ShellAction;
use crate::shell_state::ShellState;
use crate::shell_tokens::ShellTokens;
use crate::texture_cache::LruTextureCache;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Key,
    Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
};
use valor_cast::CastPrepStage;
use valor_core::models::MediaItem;

const SECTIONS: [(&str, &str); 6] = [
    ("Connect", "connect new media server scan lan peers url username password token plex jellyfin valor"),
    ("Server", "server host ip port background sign-in quit encrypt x25519 chacha20"),
    ("Transcoding", "transcode resolution 4k 1080p 720p 480p bitrate encoder nvenc qsv amf x264 hdr sdr tone-mapping"),
    ("Sync Play", "sync play watch together room code join create leave participants"),
    ("Servers", "connected media servers library poster grid open sync delete"),
    ("Share rules", "share rules library folder file pause resume remove password open lan"),
];

fn paint_copy_icon_btn(ui: &mut Ui, id: egui::Id, tip: &str, tokens: &ShellTokens) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), tokens.hover_fill);
    }
    let col = if resp.hovered() {
        tokens.accent
    } else {
        tokens.text_secondary
    };
    let front = Rect::from_min_size(pos2(rect.min.x + 6.0, rect.min.y + 6.0), vec2(8.0, 9.0));
    let back = Rect::from_min_size(pos2(rect.min.x + 4.0, rect.min.y + 4.0), vec2(8.0, 9.0));
    ui.painter()
        .rect_stroke(back, CornerRadius::same(1), Stroke::new(1.1, col), StrokeKind::Inside);
    ui.painter()
        .rect_filled(front, CornerRadius::same(1), tokens.control_track);
    ui.painter()
        .rect_stroke(front, CornerRadius::same(1), Stroke::new(1.1, col), StrokeKind::Inside);
    let _ = id;
    resp.on_hover_text(tip).clicked()
}

fn teal_color(tokens: &ShellTokens) -> Color32 {
    if tokens.is_light_mode {
        Color32::from_rgb(0x0D, 0x94, 0x88)
    } else {
        Color32::from_rgb(0x2D, 0xD4, 0xBF)
    }
}

fn section_header(
    ui: &mut Ui,
    title: &str,
    description: &str,
    tokens: &ShellTokens,
    right_action: Option<(&str, &mut bool)>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(title)
                    .size(18.0)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(3.0);
            ui.label(
                RichText::new(description)
                    .size(13.0)
                    .color(tokens.text_secondary),
            );
        });
        if let Some((btn_label, clicked)) = right_action {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if action_button(ui, btn_label, ButtonVariant::Default, tokens).clicked() {
                    *clicked = true;
                }
            });
        }
    });
    ui.add_space(10.0);
}

fn styled_input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    password: bool,
    tokens: &ShellTokens,
    error: bool,
) -> egui::Response {
    let mut inner_resp: Option<egui::Response> = None;
    let stroke_col = if error {
        tokens.danger
    } else {
        tokens.field_border
    };
    Frame::new()
        .fill(tokens.field_fill)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let iw = (width - 24.0).max(40.0);
            let te = egui::TextEdit::singleline(value)
                .frame(egui::Frame::NONE)
                .hint_text(hint)
                .password(password)
                .text_color(tokens.text_primary)
                .desired_width(iw);
            let r = ui.add(te);
            if r.has_focus() {
                paint_focus_ring(ui, r.rect.expand2(vec2(10.0, 6.0)), 8, tokens.accent);
            }
            inner_resp = Some(r);
        });
    inner_resp.expect("styled_input inner frame always runs")
}

fn tag_chip(ui: &mut Ui, label: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.15))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.32)))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(10.0).strong().color(color));
        });
}

fn format_clock(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn validate_port(raw: &str) -> Result<u16, String> {
    let trimmed = raw.trim();
    let parsed = trimmed
        .parse::<u32>()
        .map_err(|_| "Enter a valid port number (1024–65535).".to_string())?;
    if !(1024..=65535).contains(&parsed) {
        return Err("Port must be between 1024 and 65535.".to_string());
    }
    Ok(parsed as u16)
}

fn validate_server_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Server URL is required.".to_string());
    }
    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let after_scheme = normalized
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or("");
    let host_part = after_scheme.split('/').next().unwrap_or("");
    if host_part.is_empty() || host_part.contains(' ') {
        return Err("Enter a valid host or IP address (e.g. http://192.168.1.50:9472).".to_string());
    }
    Ok(normalized)
}

fn validate_room_code(raw: &str) -> Result<String, String> {
    let code = raw.trim().to_ascii_uppercase();
    if !(4..=8).contains(&code.len()) || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Room code must be 4–8 letters or numbers.".to_string());
    }
    Ok(code)
}

fn match_search_section(query: &str) -> Option<usize> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    SECTIONS
        .iter()
        .position(|(title, keywords)| {
            title.to_ascii_lowercase().contains(&q) || keywords.contains(&q)
        })
}

pub fn render_servers_page(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    _local_and_remote_items: &[MediaItem],
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    if ui.input(|i| i.modifiers.ctrl && i.key_pressed(Key::K)) {
        state.network_search_open = !state.network_search_open;
        if state.network_search_open {
            state.network_search_query.clear();
        }
    }

    let avail_w = ui.available_width().max(320.0);
    let pad_x = if avail_w < 760.0 { 16.0 } else { 28.0 };
    let content_w = (avail_w - pad_x * 2.0).clamp(288.0, 960.0);
    let side_margin = ((avail_w - content_w) * 0.5).max(pad_x);

    let scroll_id = egui::Id::new("network_servers_scroll");
    let anim_y_id = egui::Id::new("network_scroll_anim_y");
    let section_y_id = egui::Id::new("network_section_offsets");

    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    let set_y_id = ui.make_persistent_id(&scroll_id).with("arke_set_y");
    if let Some(y) = ui.ctx().data_mut(|d| d.remove_temp::<f32>(set_y_id)) {
        scroll_area = scroll_area.vertical_scroll_offset(y);
    }

    if let Some(target_idx) = state.network_scroll_target {
        let offsets: [f32; 6] = ui
            .ctx()
            .data(|d| d.get_temp(section_y_id))
            .unwrap_or([0.0; 6]);
        let target_y = offsets[target_idx].max(0.0);
        let reduced_motion = ui.style().animation_time == 0.0;
        if reduced_motion {
            scroll_area = scroll_area.vertical_scroll_offset(target_y);
            state.network_scroll_target = None;
        } else {
            let cur_y: f32 = ui
                .ctx()
                .data(|d| d.get_temp(anim_y_id))
                .unwrap_or(target_y);
            let next_y = cur_y + (target_y - cur_y) * 0.28;
            if (target_y - next_y).abs() < 2.0 {
                scroll_area = scroll_area.vertical_scroll_offset(target_y);
                state.network_scroll_target = None;
            } else {
                scroll_area = scroll_area.vertical_scroll_offset(next_y);
                ui.ctx().request_repaint();
            }
        }
    }

    let mut scroll_out = scroll_area.show(ui, |ui| {
        let viewport_top = ui.clip_rect().top();
        let mut section_tops = [0.0_f32; 6];

        Frame::new()
            .inner_margin(egui::Margin {
                left: 0,
                right: 0,
                top: 24,
                bottom: 48,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(side_margin);
                    ui.vertical(|ui| {
                        ui.set_width(content_w);

                let wide_hdr = content_w >= 680.0;
                if wide_hdr {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((content_w - 310.0).max(200.0));
                            ui.label(
                                RichText::new("Network & Media Server")
                                    .size(26.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Share local media on your LAN, tune transcoding, and connect remote servers.")
                                    .size(13.5)
                                    .color(tokens.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let sync_lbl = if state.network_syncing_all {
                                "Syncing…"
                            } else {
                                "Sync all"
                            };
                            if action_button(ui, sync_lbl, ButtonVariant::Default, tokens).clicked()
                                && !state.network_syncing_all
                            {
                                state.network_syncing_all = true;
                                *action = ShellAction::SyncAllServers;
                            }
                            let scan_lbl = if state.network_scanning_lan {
                                "Scanning…"
                            } else {
                                "Scan LAN"
                            };
                            if action_button(ui, scan_lbl, ButtonVariant::Default, tokens).clicked()
                                && !state.network_scanning_lan
                            {
                                state.network_scanning_lan = true;
                                state.network_lan_scan_done = false;
                                *action = ShellAction::DiscoverValorPeers;
                            }
                            if action_button(ui, "+ Share media", ButtonVariant::Primary, tokens).clicked() {
                                state.open_share_modal("all", "");
                            }
                        });
                    });
                } else {
                    ui.label(
                        RichText::new("Network & Media Server")
                            .size(26.0)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Share local media on your LAN, tune transcoding, and connect remote servers.")
                            .size(13.5)
                            .color(tokens.text_secondary),
                    );
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        if action_button(ui, "+ Share media", ButtonVariant::Primary, tokens).clicked() {
                            state.open_share_modal("all", "");
                        }
                        let scan_lbl = if state.network_scanning_lan {
                            "Scanning…"
                        } else {
                            "Scan LAN"
                        };
                        if action_button(ui, scan_lbl, ButtonVariant::Default, tokens).clicked()
                            && !state.network_scanning_lan
                        {
                            state.network_scanning_lan = true;
                            state.network_lan_scan_done = false;
                            *action = ShellAction::DiscoverValorPeers;
                        }
                        let sync_lbl = if state.network_syncing_all {
                            "Syncing…"
                        } else {
                            "Sync all"
                        };
                        if action_button(ui, sync_lbl, ButtonVariant::Default, tokens).clicked()
                            && !state.network_syncing_all
                        {
                            state.network_syncing_all = true;
                            *action = ShellAction::SyncAllServers;
                        }
                    });
                }

                ui.add_space(28.0);

                section_tops[0] = ui.cursor().top();
                render_connect_server_section(ui, state, tokens, action);

                ui.add_space(32.0);

                let two_col = ui.available_width() >= 740.0;
                section_tops[4] = ui.cursor().top();
                section_tops[5] = ui.cursor().top();
                if two_col {
                    let total_w = ui.available_width().max(320.0);
                    let col_gap = 16.0;
                    let col_w = ((total_w - col_gap) * 0.5).max(260.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = col_gap;
                        ui.vertical(|ui| {
                            ui.set_width(col_w);
                            render_connected_servers_section(ui, state, tokens, textures, action);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(col_w);
                            render_share_rules_section(ui, state, tokens, action);
                        });
                    });
                } else {
                    render_connected_servers_section(ui, state, tokens, textures, action);
                    ui.add_space(28.0);
                    section_tops[5] = ui.cursor().top();
                    render_share_rules_section(ui, state, tokens, action);
                }

                ui.add_space(32.0);

                section_tops[1] = ui.cursor().top();
                render_this_pc_server_section(ui, state, tokens, action);

                ui.add_space(32.0);

                section_tops[2] = ui.cursor().top();
                render_transcoding_section(ui, state, tokens, action);

                ui.add_space(32.0);

                section_tops[3] = ui.cursor().top();
                render_sync_play_section(ui, state, tokens, action);
                    });
                });
            });

        (viewport_top, section_tops)
    });

    crate::ui_helpers::paint_arke_vscrollbar(ui, &mut scroll_out);
    let (viewport_top, section_tops) = scroll_out.inner;
    let content_origin_y = scroll_out.inner_rect.top();
    let scroll_y = (viewport_top - content_origin_y).max(0.0);
    if state.network_scroll_target.is_some() {
        ui.ctx().data_mut(|d| d.insert_temp(anim_y_id, scroll_y));
    }
    let rel_offsets: [f32; 6] = [
        (section_tops[0] - content_origin_y).max(0.0),
        (section_tops[1] - content_origin_y).max(0.0),
        (section_tops[2] - content_origin_y).max(0.0),
        (section_tops[3] - content_origin_y).max(0.0),
        (section_tops[4] - content_origin_y).max(0.0),
        (section_tops[5] - content_origin_y).max(0.0),
    ];
    let prev_offsets: Option<[f32; 6]> = ui.ctx().data(|d| d.get_temp(section_y_id));
    if prev_offsets.as_ref() != Some(&rel_offsets) {
        ui.ctx().data_mut(|d| d.insert_temp(section_y_id, rel_offsets));
    }

    if state.network_scroll_target.is_none() {
        let mut active_idx = 0usize;
        for (idx, &top_y) in section_tops.iter().enumerate() {
            if top_y <= viewport_top + 90.0 {
                active_idx = idx;
            }
        }
        state.network_active_section = active_idx;
    }
}

fn render_this_pc_server_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let is_on = state.settings.valor_share.enabled;
    let cast_active = !matches!(
        state.cast_snapshot.stage,
        CastPrepStage::Idle | CastPrepStage::Error
    ) && state.cast_snapshot.device.is_some();
    let total_streams = state.share_active_streams + usize::from(cast_active);

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("This PC server")
                    .size(16.5)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("X25519 + ChaCha20-Poly1305, end-to-end encryption on shared streams")
                    .size(12.5)
                    .color(tokens.text_tertiary),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if is_on {
                if action_button(ui, "Stop server", ButtonVariant::Danger, tokens).clicked() {
                    if state.share_clients_connected > 0 || total_streams > 0 {
                        state.network_confirm_stop_open = true;
                    } else {
                        state.settings.valor_share.enabled = false;
                        *action = ShellAction::SaveValorShareSettings;
                    }
                }
            } else if action_button(ui, "Start server", ButtonVariant::Primary, tokens).clicked() {
                state.settings.valor_share.enabled = true;
                *action = ShellAction::SaveValorShareSettings;
            }
        });
    });
    ui.add_space(10.0);

    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let stat_primary = if is_on {
                    tokens.text_primary
                } else {
                    tokens.text_primary.gamma_multiply(0.45)
                };
                let stat_secondary = if is_on {
                    tokens.text_secondary
                } else {
                    tokens.text_secondary.gamma_multiply(0.45)
                };

                if is_on {
                    let mut preferred_lan = Vec::new();
                    let mut fallback_172 = Vec::new();
                    for u in &state.share_server_urls {
                        let host = u
                            .strip_prefix("http://")
                            .or_else(|| u.strip_prefix("https://"))
                            .unwrap_or(u)
                            .split(':')
                            .next()
                            .unwrap_or("");
                        if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
                            let o = ip.octets();
                            if (o[0] == 192 && o[1] == 168) || o[0] == 10 {
                                preferred_lan.push(u.clone());
                            } else if o[0] == 172 && (16..=31).contains(&o[1]) {
                                fallback_172.push(u.clone());
                            }
                        }
                    }
                    let lan_urls = if !preferred_lan.is_empty() {
                        preferred_lan
                    } else {
                        fallback_172
                    };
                    if !lan_urls.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("LAN addresses")
                                .size(11.5)
                                .color(tokens.text_tertiary),
                        );
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for (idx, url) in lan_urls.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(
                                        RichText::new("•")
                                            .size(11.5)
                                            .color(tokens.accent),
                                    );
                                    ui.label(
                                        RichText::new(url)
                                            .font(FontId::new(11.5, FontFamily::Monospace))
                                            .color(tokens.text_secondary),
                                    );
                                    if paint_copy_icon_btn(
                                        ui,
                                        egui::Id::new(("net_iface_copy", idx)),
                                        "Copy LAN URL",
                                        tokens,
                                    ) {
                                        ui.ctx().copy_text(url.clone());
                                        state.status_toast = Some((
                                            format!("Copied {url}"),
                                            std::time::Instant::now(),
                                        ));
                                    }
                                });
                            }
                        });
                    }
                }

                ui.add_space(16.0);

                let avail = ui.available_width().max(200.0);
                let stacked = avail < 520.0;
                let tile_w = if stacked {
                    avail
                } else {
                    ((avail - 24.0) / 3.0).max(120.0)
                };
                let stats = [
                    ("Clients connected", state.share_clients_connected.to_string()),
                    ("Active streams", total_streams.to_string()),
                    ("Outgoing Mbps", format!("{:.1}", state.share_outgoing_mbps)),
                ];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                    for (lbl, val) in stats {
                        Frame::new()
                            .fill(tokens.control_track)
                            .stroke(Stroke::new(1.0, tokens.card_border))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width((tile_w - 30.0).max(90.0));
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(lbl).size(12.0).color(stat_secondary));
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(val).size(20.0).strong().color(stat_primary));
                                });
                            });
                    }
                });

                if state.network_confirm_stop_open {
                    ui.add_space(16.0);
                    Frame::new()
                        .fill(tokens.danger_bg)
                        .stroke(Stroke::new(1.0, tokens.danger_border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} client(s) / {} active stream(s) will be disconnected. Stop server?",
                                        state.share_clients_connected, total_streams
                                    ))
                                    .size(13.0)
                                    .color(tokens.danger_text),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if action_button(ui, "Confirm stop", ButtonVariant::Danger, tokens)
                                        .clicked()
                                    {
                                        state.network_confirm_stop_open = false;
                                        state.settings.valor_share.enabled = false;
                                        *action = ShellAction::SaveValorShareSettings;
                                    }
                                    if action_button(ui, "Cancel", ButtonVariant::Default, tokens)
                                        .clicked()
                                    {
                                        state.network_confirm_stop_open = false;
                                    }
                                });
                            });
                        });
                }
            });

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Server name",
            "Friendly name shown to other Valor devices on your network",
            "",
            true,
            |ui| {
                let r = styled_input(
                    ui,
                    &mut state.settings.valor_share.server_name,
                    "My PC",
                    210.0,
                    false,
                    tokens,
                    false,
                );
                if r.lost_focus() {
                    *action = ShellAction::SaveValorShareSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Port",
            "HTTP port for LAN discovery and streaming (1024–65535)",
            "",
            true,
            |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let has_err = state.network_port_error.is_some();
                        styled_input(
                            ui,
                            &mut state.network_port_input,
                            "9472",
                            92.0,
                            false,
                            tokens,
                            has_err,
                        );
                        if action_button(ui, "Save", ButtonVariant::Default, tokens).clicked() {
                            match validate_port(&state.network_port_input) {
                                Ok(port) => {
                                    state.network_port_error = None;
                                    state.settings.valor_share.port = port;
                                    *action = ShellAction::SaveValorShareSettings;
                                    state.status_toast = Some((
                                        format!("Server settings saved (port {port})"),
                                        std::time::Instant::now(),
                                    ));
                                }
                                Err(err) => {
                                    state.network_port_error = Some(err);
                                }
                            }
                        }
                    });
                    if let Some(ref err) = state.network_port_error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).size(12.0).color(tokens.danger_text));
                    }
                });
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Private sharing",
            "Hide this device from LAN discovery; only accept direct connection requests",
            "",
            false,
            |ui| {
                let mut priv_share = state.settings.valor_share.private_sharing;
                if toggle(
                    ui,
                    egui::Id::new("net_private_sharing"),
                    &mut priv_share,
                    "Private sharing",
                    tokens,
                )
                .changed()
                {
                    state.settings.valor_share.private_sharing = priv_share;
                    *action = ShellAction::SaveValorShareSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Run in background",
            "Keep Valor Share Server active when you close the window",
            "",
            false,
            |ui| {
                let mut bg = state.settings.valor_share.run_in_background;
                if toggle(
                    ui,
                    egui::Id::new("net_run_in_background"),
                    &mut bg,
                    "Run in background",
                    tokens,
                )
                .changed()
                {
                    state.settings.valor_share.run_in_background = bg;
                    *action = ShellAction::SaveValorShareSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Start at sign-in",
            "Launch Valor silently in background when you sign in to Windows",
            "",
            false,
            |ui| {
                let mut autostart = state.settings.valor_share.start_at_sign_in;
                if toggle(
                    ui,
                    egui::Id::new("net_start_at_sign_in"),
                    &mut autostart,
                    "Start at sign-in",
                    tokens,
                )
                .changed()
                {
                    state.settings.valor_share.start_at_sign_in = autostart;
                    *action = ShellAction::SaveValorShareSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Quit Valor",
            "Shut down the background server and exit the application",
            "",
            false,
            |ui| {
                if action_button(ui, "Quit Valor", ButtonVariant::Danger, tokens).clicked() {
                    *action = ShellAction::QuitApplication;
                }
            },
        );
    });
}

fn render_transcoding_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    section_header(
        ui,
        "Transcoding",
        "Applies to the next cast or remote stream",
        tokens,
        None,
    );

    section_card(ui, tokens, |ui| {
        let stack = true;

        setting_row(
            ui,
            tokens,
            "Max resolution",
            "Upper resolution cap for cast and remote streams",
            "",
            stack,
            |ui| {
                let vals = [0u32, 2160, 1080, 720, 480];
                let mut idx = vals
                    .iter()
                    .position(|v| *v == state.settings.cast.max_height)
                    .unwrap_or(0);
                if segmented_control(
                    ui,
                    egui::Id::new("net_tx_max_res"),
                    &["Original", "4K", "1080p", "720p", "480p"],
                    &mut idx,
                    tokens,
                ) {
                    state.settings.cast.max_height = vals[idx];
                    state.settings.valor_share.max_stream_height = vals[idx];
                    *action = ShellAction::SaveTranscodeSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Max bitrate",
            "Target video bitrate cap when transcoding",
            "",
            stack,
            |ui| {
                let vals = [0u32, 20, 12, 8, 4];
                let mut idx = vals
                    .iter()
                    .position(|v| *v == state.settings.cast.max_bitrate_mbps)
                    .unwrap_or(0);
                if segmented_control(
                    ui,
                    egui::Id::new("net_tx_max_br"),
                    &["Auto", "20M", "12M", "8M", "4M"],
                    &mut idx,
                    tokens,
                ) {
                    state.settings.cast.max_bitrate_mbps = vals[idx];
                    state.settings.valor_share.max_stream_bitrate_mbps = vals[idx];
                    *action = ShellAction::SaveTranscodeSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Video encoder",
            "Hardware or software H.264 encoder detected on this machine",
            "",
            stack,
            |ui| {
                let mut opts: Vec<(&'static str, &'static str)> = vec![("auto", "Auto")];
                if state.available_encoders.nvenc {
                    opts.push(("nvenc", "NVENC"));
                }
                if state.available_encoders.qsv {
                    opts.push(("qsv", "Quick Sync"));
                }
                if state.available_encoders.amf {
                    opts.push(("amf", "AMF"));
                }
                if state.available_encoders.mf {
                    opts.push(("mf", "Win MF"));
                }
                if state.available_encoders.x264 || opts.len() == 1 {
                    opts.push(("software", "Software x264"));
                }
                let cur = opts
                    .iter()
                    .find(|(code, _)| {
                        code.eq_ignore_ascii_case(&state.settings.cast.preferred_encoder)
                    })
                    .map(|(_, lbl)| *lbl)
                    .unwrap_or("Auto");
                let labels: Vec<&str> = opts.iter().map(|(_, lbl)| *lbl).collect();
                let w = ui.available_width().clamp(160.0, 220.0);
                if let Some(i) = cnx_select(
                    ui,
                    egui::Id::new("net_tx_encoder"),
                    w,
                    34.0,
                    cur,
                    &labels,
                    false,
                ) {
                    let chosen = opts[i].0;
                    state.settings.cast.preferred_encoder = chosen.to_string();
                    state.settings.cast.force_software_encode = chosen == "software";
                    state.settings.valor_share.stream_encoder = chosen.to_string();
                    *action = ShellAction::SaveTranscodeSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Force SDR tone-mapping",
            "Convert 10-bit HDR (PQ/HLG) to BT.709 SDR during transcodes",
            "",
            false,
            |ui| {
                let mut force_sdr = state.settings.cast.force_sdr;
                if toggle(
                    ui,
                    egui::Id::new("net_tx_force_sdr"),
                    &mut force_sdr,
                    "Force SDR tone-mapping",
                    tokens,
                )
                .changed()
                {
                    state.settings.cast.force_sdr = force_sdr;
                    state.settings.valor_share.stream_force_sdr = force_sdr;
                    *action = ShellAction::SaveTranscodeSettings;
                }
            },
        );

        row_divider(ui, tokens);

        Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let snap = &state.cast_snapshot;
                let active = !matches!(snap.stage, CastPrepStage::Idle)
                    && (snap.device.is_some() || !snap.media_title.is_empty());

                if !active {
                    if let Some((ref title, ref client, height, ref mode)) = state.share_stream_detail {
                        let res_lbl = if height >= 2160 {
                            "4K".to_string()
                        } else if height > 0 {
                            format!("{height}p")
                        } else {
                            "Original".to_string()
                        };
                        Frame::new()
                            .fill(tokens.control_track)
                            .stroke(Stroke::new(1.0, tokens.accent.gamma_multiply(0.55)))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(16, 14))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    tag_chip(ui, "LIVE STREAM", tokens.accent);
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(title)
                                            .size(13.5)
                                            .strong()
                                            .color(tokens.text_primary),
                                    );
                                });
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Client: {client}  ·  {res_lbl}  ·  {mode}  ·  {:.1} Mbps sent",
                                        state.share_outgoing_mbps
                                    ))
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                                );
                            });
                    } else {
                        Frame::new()
                            .fill(tokens.control_track)
                            .stroke(Stroke::new(1.0, tokens.card_border))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(16, 16))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new("No active outgoing stream")
                                        .size(13.5)
                                        .strong()
                                        .color(tokens.text_secondary),
                                );
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new("Start casting or streaming to a device to inspect live codec, resolution, and encoder metrics.")
                                        .size(12.5)
                                        .color(tokens.text_muted),
                                );
                            });
                    }
                } else {
                    let target_name = snap
                        .device
                        .as_ref()
                        .map(|d| d.name.as_str())
                        .unwrap_or("Remote device");
                    let src_codec = if snap.source_codec.is_empty() {
                        "SOURCE".to_string()
                    } else {
                        snap.source_codec.clone()
                    };
                    let out_res = if snap.output_height == 0 {
                        "Original".to_string()
                    } else if snap.output_height >= 2160 {
                        "4K".to_string()
                    } else {
                        format!("{}p", snap.output_height)
                    };
                    let out_codec = if snap.output_codec.is_empty() {
                        "H.264".to_string()
                    } else {
                        snap.output_codec.clone()
                    };
                    let out_range = if snap.output_is_hdr { "HDR" } else { "SDR" };
                    let out_br = if snap.output_bitrate_mbps == 0 {
                        "Auto".to_string()
                    } else {
                        format!("{} Mbps", snap.output_bitrate_mbps)
                    };
                    let encoder_txt = if snap.encoder_label.is_empty() {
                        "Direct Play".to_string()
                    } else {
                        snap.encoder_label.clone()
                    };

                    Frame::new()
                        .fill(tokens.control_track)
                        .stroke(Stroke::new(1.0, tokens.card_border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(16, 14))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(&snap.media_title)
                                        .size(14.5)
                                        .strong()
                                        .color(tokens.text_primary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("→ {target_name}"))
                                            .size(12.5)
                                            .color(tokens.accent),
                                    );
                                });
                            });
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "{src_codec} → {out_res} · {out_codec} · {out_range} · {out_br}"
                                ))
                                .size(13.0)
                                .color(tokens.text_secondary),
                            );
                            ui.add_space(10.0);

                            let dur = snap.duration_secs.max(1.0);
                            let frac = (snap.position_secs / dur).clamp(0.0, 1.0) as f32;
                            let bar_w = ui.available_width().max(80.0);
                            let (bar_r, _) = ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::hover());
                            ui.painter().rect_filled(
                                bar_r,
                                CornerRadius::same(3),
                                tokens.divider_strong,
                            );
                            if frac > 0.0 {
                                let fill_r = Rect::from_min_size(
                                    bar_r.min,
                                    vec2((bar_r.width() * frac).max(6.0), bar_r.height()),
                                );
                                ui.painter().rect_filled(
                                    fill_r,
                                    CornerRadius::same(3),
                                    tokens.accent,
                                );
                            }

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} / {}",
                                        format_clock(snap.position_secs),
                                        format_clock(snap.duration_secs)
                                    ))
                                    .size(12.0)
                                    .color(tokens.text_secondary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("Encoder: {encoder_txt}"))
                                            .size(12.0)
                                            .color(tokens.text_secondary),
                                    );
                                });
                            });

                            if snap.source_is_hdr
                                && !snap.tone_mapped_sdr
                                && !state.settings.cast.force_sdr
                            {
                                ui.add_space(10.0);
                                Frame::new()
                                    .fill(tokens.soft_accent)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::symmetric(10, 7))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new("HDR source is going out without SDR tone-mapping — enable Force SDR tone-mapping if colors look washed out.")
                                                .size(12.0)
                                                .color(tokens.accent),
                                        );
                                    });
                            }
                        });
                }
            });
    });
}

fn render_sync_play_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let teal = teal_color(tokens);
    section_header(
        ui,
        "Sync Play · Watch together",
        "Stay in frame-accurate sync with friends on your LAN",
        tokens,
        None,
    );

    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(22, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(room) = state.active_sync_room.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                tag_chip(ui, "ROOM", teal);
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(&room.room_code)
                                        .font(FontId::new(18.0, FontFamily::Monospace))
                                        .strong()
                                        .color(teal),
                                );
                                ui.add_space(6.0);
                                if action_button(ui, "Copy", ButtonVariant::Default, tokens)
                                    .clicked()
                                {
                                    ui.ctx().copy_text(room.room_code.clone());
                                    state.status_toast = Some((
                                        format!("Room code {} copied", room.room_code),
                                        std::time::Instant::now(),
                                    ));
                                }
                            });
                            ui.add_space(6.0);
                            if !room.title.is_empty() {
                                ui.label(
                                    RichText::new(&room.title)
                                        .size(13.0)
                                        .color(tokens.text_secondary),
                                );
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if action_button(ui, "Leave", ButtonVariant::Danger, tokens).clicked() {
                                *action = ShellAction::LeaveSyncPlay;
                            }
                        });
                    });

                    ui.add_space(14.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                        for (idx, participant) in room.participants.iter().enumerate() {
                            let avatar_col =
                                tokens.avatar_palette[idx % tokens.avatar_palette.len()];
                            let initial = participant
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_ascii_uppercase()
                                .to_string();
                            ui.horizontal(|ui| {
                                let (av_r, _) =
                                    ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(av_r.center(), 14.0, avatar_col);
                                ui.painter().text(
                                    av_r.center(),
                                    Align2::CENTER_CENTER,
                                    initial,
                                    FontId::new(12.5, FontFamily::Proportional),
                                    Color32::WHITE,
                                );
                                ui.label(
                                    RichText::new(participant)
                                        .size(13.0)
                                        .color(tokens.text_primary),
                                );
                            });
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                        let has_err = state.network_sync_room_error.is_some();
                        styled_input(
                            ui,
                            &mut state.sync_room_join_code,
                            "Room code (4–8 chars)",
                            180.0,
                            false,
                            tokens,
                            has_err,
                        );
                        let join_resp = ui.add(
                            egui::Button::new(
                                RichText::new("Join room")
                                    .size(13.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(teal)
                            .corner_radius(CornerRadius::same(10))
                            .min_size(vec2(104.0, 38.0)),
                        );
                        if join_resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if join_resp.has_focus() {
                            paint_focus_ring(ui, join_resp.rect, 10, teal);
                        }
                        if join_resp.clicked() {
                            match validate_room_code(&state.sync_room_join_code) {
                                Ok(code) => {
                                    let target_url = state
                                        .discovered_valor_peers
                                        .first()
                                        .map(|p| p.base_url.clone())
                                        .or_else(|| {
                                            state
                                                .settings
                                                .media_servers
                                                .iter()
                                                .find(|s| s.kind == "valor")
                                                .map(|s| s.base_url.clone())
                                        })
                                        .or_else(|| state.share_server_url.clone());
                                    if let Some(host_base_url) = target_url {
                                        state.network_sync_room_error = None;
                                        *action = ShellAction::JoinSyncPlay {
                                            host_base_url,
                                            room_code: code,
                                        };
                                    } else {
                                        state.network_sync_room_error = Some(
                                            "No Valor peer or local server available. Scan LAN or start server first."
                                                .to_string(),
                                        );
                                    }
                                }
                                Err(err) => {
                                    state.network_sync_room_error = Some(err);
                                }
                            }
                        }

                        if action_button(ui, "Create room", ButtonVariant::Default, tokens)
                            .clicked()
                        {
                            state.network_sync_room_error = None;
                            *action = ShellAction::CreateSyncPlayRoom;
                        }
                    });
                    if let Some(ref err) = state.network_sync_room_error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(err).size(12.0).color(tokens.danger_text));
                    }
                }
            });
    });
}

fn render_connected_servers_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    if let Some(browsing_id) = state.network_browsing_server_id.clone() {
        let srv_name = state
            .settings
            .media_servers
            .iter()
            .find(|s| s.id == browsing_id)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Media server".to_string());
        section_header(
            ui,
            &srv_name,
            "Select items to add to your local Valor library",
            tokens,
            None,
        );
        section_card(ui, tokens, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(20, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        if action_button(ui, "← Back", ButtonVariant::Default, tokens).clicked() {
                            state.network_browsing_server_id = None;
                            state.network_selected_remote_ids.clear();
                        }
                        let sel_count = state.network_selected_remote_ids.len();
                        let add_lbl = if sel_count == 0 {
                            "Add to my library".to_string()
                        } else {
                            format!("Add to my library ({sel_count})")
                        };
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let add_resp = ui.add_enabled(
                                sel_count > 0,
                                egui::Button::new(
                                    RichText::new(add_lbl)
                                        .size(13.0)
                                        .strong()
                                        .color(tokens.text_on_accent),
                                )
                                .fill(tokens.accent)
                                .corner_radius(CornerRadius::same(10))
                                .min_size(vec2(140.0, 36.0)),
                            );
                            if sel_count > 0 && add_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            }
                            if add_resp.clicked() {
                                let item_ids: Vec<String> =
                                    state.network_selected_remote_ids.iter().cloned().collect();
                                *action = ShellAction::AddRemoteItemsToLibrary {
                                    server_id: browsing_id.clone(),
                                    item_ids,
                                };
                                state.network_selected_remote_ids.clear();
                            }
                        });
                    });
                });
            row_divider(ui, tokens);

            let items: Vec<_> = state
                .all_remote_items
                .iter()
                .filter(|r| r.server_id == browsing_id)
                .cloned()
                .collect();

            Frame::new()
                .inner_margin(egui::Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if items.is_empty() {
                        ui.label(
                            RichText::new("No cached items yet. Click Sync on this server to load its library.")
                                .size(13.0)
                                .color(tokens.text_secondary),
                        );
                    } else {
                        let avail = ui.available_width().max(240.0);
                        let card_w = 152.0_f32;
                        let gap = 14.0_f32;
                        let cols = ((avail + gap) / (card_w + gap)).floor().max(1.0) as usize;
                        for row in items.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for item in row {
                                    let selected =
                                        state.network_selected_remote_ids.contains(&item.id);
                                    let border_col = if selected {
                                        tokens.accent
                                    } else {
                                        tokens.card_border
                                    };
                                    let (card_r, resp) = ui.allocate_exact_size(
                                        vec2(card_w, 224.0),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    ui.painter().rect(
                                        card_r,
                                        CornerRadius::same(12),
                                        tokens.control_track,
                                        Stroke::new(if selected { 2.0 } else { 1.0 }, border_col),
                                        StrokeKind::Inside,
                                    );
                                    if resp.has_focus() {
                                        paint_focus_ring(ui, card_r, 12, tokens.accent);
                                    }
                                    let poster_r = Rect::from_min_size(
                                        card_r.min,
                                        vec2(card_w, 176.0),
                                    );
                                    let thumb_path = item
                                        .thumb_url
                                        .as_deref()
                                        .and_then(|_| crate::media_pages::thumbnail_path(&item.fingerprint));
                                    if let Some(tex) = textures.get_or_request(
                                        ui.ctx(),
                                        &item.fingerprint,
                                        thumb_path.as_ref(),
                                    ) {
                                        ui.painter().image(
                                            tex.id(),
                                            poster_r,
                                            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        ui.painter().rect_filled(
                                            poster_r,
                                            CornerRadius {
                                                nw: 12,
                                                ne: 12,
                                                sw: 0,
                                                se: 0,
                                            },
                                            tokens.hover_fill,
                                        );
                                    }
                                    let chk_r = Rect::from_min_size(
                                        pos2(card_r.right() - 28.0, card_r.top() + 8.0),
                                        vec2(20.0, 20.0),
                                    );
                                    ui.painter().rect(
                                        chk_r,
                                        CornerRadius::same(6),
                                        if selected {
                                            tokens.accent
                                        } else {
                                            Color32::from_black_alpha(150)
                                        },
                                        Stroke::new(1.5, Color32::WHITE),
                                        StrokeKind::Inside,
                                    );
                                    if selected {
                                        ui.painter().text(
                                            chk_r.center(),
                                            Align2::CENTER_CENTER,
                                            "✓",
                                            FontId::new(12.0, FontFamily::Proportional),
                                            tokens.text_on_accent,
                                        );
                                    }
                                    let title_txt = crate::ui_helpers::truncate_text_exact(
                                        ui.painter(),
                                        &item.title,
                                        FontId::new(12.5, FontFamily::Proportional),
                                        card_w - 16.0,
                                    );
                                    ui.painter().text(
                                        pos2(card_r.left() + 8.0, poster_r.bottom() + 14.0),
                                        Align2::LEFT_CENTER,
                                        title_txt,
                                        FontId::new(12.5, FontFamily::Proportional),
                                        tokens.text_primary,
                                    );
                                    if resp.clicked() {
                                        if selected {
                                            state.network_selected_remote_ids.remove(&item.id);
                                        } else {
                                            state
                                                .network_selected_remote_ids
                                                .insert(item.id.clone());
                                        }
                                    }
                                }
                            });
                            ui.add_space(12.0);
                        }
                    }
                });
        });
        return;
    }

    section_header(
        ui,
        "Connected media servers",
        "Valor peers, Jellyfin, and Plex servers linked to your library",
        tokens,
        None,
    );

    section_card(ui, tokens, |ui| {
        if let Some(ref status) = state.server_status {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(22, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(status).size(12.5).color(tokens.text_secondary));
                });
            row_divider(ui, tokens);
        }

        if state.settings.media_servers.is_empty() {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(22, 22))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("No media servers connected yet. Connect a Valor Peer, Jellyfin, or Plex server below.")
                            .size(13.0)
                            .color(tokens.text_muted),
                    );
                });
            return;
        }

        let mut open_id: Option<String> = None;
        let mut sync_id: Option<String> = None;
        let mut delete_id: Option<String> = None;
        let servers = state.settings.media_servers.clone();
        for (idx, srv) in servers.iter().enumerate() {
            if idx > 0 {
                row_divider(ui, tokens);
            }
            let cached_count = state
                .all_remote_items
                .iter()
                .filter(|r| r.server_id == srv.id)
                .count();
            let syncing_this = state.network_syncing_server_id.as_deref() == Some(srv.id.as_str());

            Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let narrow = ui.available_width() < 520.0;
                    let draw_info = |ui: &mut Ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                tag_chip(ui, &srv.kind.to_ascii_uppercase(), tokens.accent);
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(&srv.name)
                                        .size(14.5)
                                        .strong()
                                        .color(tokens.text_primary),
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} · {cached_count} cached items",
                                    srv.base_url
                                ))
                                .size(12.5)
                                .color(tokens.text_secondary),
                            );
                        });
                    };
                    if narrow {
                        draw_info(ui);
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if action_button(ui, "Open", ButtonVariant::Primary, tokens).clicked() {
                                open_id = Some(srv.id.clone());
                            }
                            let sync_lbl = if syncing_this { "Syncing…" } else { "Sync" };
                            if action_button(ui, sync_lbl, ButtonVariant::Default, tokens).clicked()
                                && !syncing_this
                            {
                                sync_id = Some(srv.id.clone());
                            }
                            if action_button(ui, "Delete", ButtonVariant::Danger, tokens).clicked()
                            {
                                delete_id = Some(srv.id.clone());
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            draw_info(ui);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if action_button(ui, "Delete", ButtonVariant::Danger, tokens)
                                    .clicked()
                                {
                                    delete_id = Some(srv.id.clone());
                                }
                                let sync_lbl = if syncing_this { "Syncing…" } else { "Sync" };
                                if action_button(ui, sync_lbl, ButtonVariant::Default, tokens)
                                    .clicked()
                                    && !syncing_this
                                {
                                    sync_id = Some(srv.id.clone());
                                }
                                if action_button(ui, "Open", ButtonVariant::Primary, tokens)
                                    .clicked()
                                {
                                    open_id = Some(srv.id.clone());
                                }
                            });
                        });
                    }
                });
        }

        if let Some(id) = open_id {
            state.network_browsing_server_id = Some(id);
            state.network_selected_remote_ids.clear();
        } else if let Some(id) = sync_id {
            state.network_syncing_server_id = Some(id.clone());
            *action = ShellAction::BrowseServer(id);
        } else if let Some(id) = delete_id {
            *action = ShellAction::DeleteServer(id);
            state.status_toast = Some((
                "Media server removed".to_string(),
                std::time::Instant::now(),
            ));
        }
    });
}

fn render_share_rules_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let mut open_add = false;
    section_header(
        ui,
        "Share rules",
        "Control which libraries, folders, or files are visible on your LAN",
        tokens,
        Some(("+ Add rule", &mut open_add)),
    );
    if open_add {
        state.open_share_modal("all", "");
    }

    let now_unix = chrono::Utc::now().timestamp();
    section_card(ui, tokens, |ui| {
        if state.settings.valor_share.rules.is_empty() {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(22, 22))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("No share rules configured yet. Click + Add rule to share a library, folder, or file.")
                            .size(13.0)
                            .color(tokens.text_muted),
                    );
                });
            return;
        }

        let mut toggle_id: Option<String> = None;
        let mut delete_id: Option<String> = None;
        for (idx, rule) in state.settings.valor_share.rules.iter().enumerate() {
            if idx > 0 {
                row_divider(ui, tokens);
            }
            let active = rule.is_active_at(now_unix);
            let scope_lbl = match rule.scope_kind.as_str() {
                "item" => "FILE",
                "folder" => "FOLDER",
                _ => "LIBRARY",
            };
            let access_txt = if rule.access_mode == "password" {
                "Password protected"
            } else {
                "Open LAN"
            };
            let exp_txt = if rule.one_play_only && rule.plays_completed >= 1 {
                "1 play used".to_string()
            } else if rule.one_play_only {
                "1 play".to_string()
            } else if let Some(exp) = rule.expires_at_unix {
                if now_unix >= exp {
                    "Expired".to_string()
                } else {
                    format!("{}m left", ((exp - now_unix) / 60).max(1))
                }
            } else {
                "Always active".to_string()
            };

            Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let narrow = ui.available_width() < 520.0;
                    let draw_info = |ui: &mut Ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                tag_chip(ui, scope_lbl, tokens.accent);
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(&rule.label)
                                        .size(14.0)
                                        .strong()
                                        .color(if active {
                                            tokens.text_primary
                                        } else {
                                            tokens.text_muted
                                        }),
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("{access_txt} · {exp_txt}"))
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                            );
                        });
                    };
                    let pause_lbl = if rule.enabled { "Pause" } else { "Resume" };
                    if narrow {
                        draw_info(ui);
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if action_button(ui, pause_lbl, ButtonVariant::Default, tokens)
                                .clicked()
                            {
                                toggle_id = Some(rule.id.clone());
                            }
                            if action_button(ui, "Remove", ButtonVariant::Danger, tokens).clicked()
                            {
                                delete_id = Some(rule.id.clone());
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            draw_info(ui);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if action_button(ui, "Remove", ButtonVariant::Danger, tokens)
                                    .clicked()
                                {
                                    delete_id = Some(rule.id.clone());
                                }
                                if action_button(ui, pause_lbl, ButtonVariant::Default, tokens)
                                    .clicked()
                                {
                                    toggle_id = Some(rule.id.clone());
                                }
                            });
                        });
                    }
                });
        }

        if let Some(id) = toggle_id {
            *action = ShellAction::ToggleValorShareRule(id);
        } else if let Some(id) = delete_id {
            *action = ShellAction::DeleteValorShareRule(id);
        }
    });
}

fn render_connect_server_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    section_header(
        ui,
        "Connect new media server",
        "Link a Valor Peer, Jellyfin, or Plex server — credentials are stored securely",
        tokens,
        None,
    );

    let total_w = ui.available_width().max(260.0);
    let two_col = total_w >= 740.0;
    let col_gap = 16.0;
    let left_w = if two_col {
        ((total_w - col_gap) * 0.56).max(320.0)
    } else {
        total_w
    };
    let right_w = if two_col {
        (total_w - col_gap - left_w).max(240.0)
    } else {
        total_w
    };

    let render_connect_form = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        section_card(ui, tokens, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let kinds = ["valor", "jellyfin", "plex"];
                    let mut kind_idx = kinds
                        .iter()
                        .position(|k| *k == state.server_form_kind)
                        .unwrap_or(0);
                    if ui.available_width() >= 420.0 {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Connect to host")
                                    .size(14.5)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if segmented_control(
                                    ui,
                                    egui::Id::new("net_connect_kind"),
                                    &["Valor Peer", "Jellyfin", "Plex"],
                                    &mut kind_idx,
                                    tokens,
                                ) {
                                    state.server_form_kind = kinds[kind_idx].to_string();
                                    state.network_connect_error = None;
                                }
                            });
                        });
                    } else {
                        ui.label(
                            RichText::new("Connect to host")
                                .size(14.5)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(10.0);
                        if segmented_control(
                            ui,
                            egui::Id::new("net_connect_kind"),
                            &["Valor Peer", "Jellyfin", "Plex"],
                            &mut kind_idx,
                            tokens,
                        ) {
                            state.server_form_kind = kinds[kind_idx].to_string();
                            state.network_connect_error = None;
                        }
                    }

                    ui.add_space(14.0);

                    let fw = ui.available_width().max(180.0);
                    let stacked = fw < 400.0;
                    let half_w = if stacked {
                        fw
                    } else {
                        ((fw - 12.0) * 0.5).max(120.0)
                    };
                    let url_hint = match state.server_form_kind.as_str() {
                        "jellyfin" => "http://192.168.1.50:8096",
                        "plex" => "http://192.168.1.50:32400",
                        _ => "http://192.168.1.50:9472",
                    };

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                        ui.vertical(|ui| {
                            ui.set_width(half_w);
                            ui.label(
                                RichText::new("Display name (optional)")
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                            );
                            ui.add_space(4.0);
                            styled_input(
                                ui,
                                &mut state.server_form_name,
                                "Auto-named if blank",
                                half_w,
                                false,
                                tokens,
                                false,
                            );
                        });
                        ui.vertical(|ui| {
                            ui.set_width(half_w);
                            ui.label(
                                RichText::new("Server URL *")
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                            );
                            ui.add_space(4.0);
                            let has_err = state.network_connect_error.is_some();
                            styled_input(
                                ui,
                                &mut state.server_form_url,
                                url_hint,
                                half_w,
                                false,
                                tokens,
                                has_err,
                            );
                        });
                    });

                    ui.add_space(12.0);

                    if state.server_form_kind == "plex" {
                        ui.label(
                            RichText::new("X-Plex-Token *")
                                .size(12.5)
                                .color(tokens.text_secondary),
                        );
                        ui.add_space(4.0);
                        styled_input(
                            ui,
                            &mut state.server_form_token,
                            "Paste Plex token",
                            fw,
                            true,
                            tokens,
                            false,
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                            ui.vertical(|ui| {
                                ui.set_width(half_w);
                                ui.label(
                                    RichText::new("Username")
                                        .size(12.5)
                                        .color(tokens.text_secondary),
                                );
                                ui.add_space(4.0);
                                styled_input(
                                    ui,
                                    &mut state.server_form_user,
                                    "Optional",
                                    half_w,
                                    false,
                                    tokens,
                                    false,
                                );
                            });
                            ui.vertical(|ui| {
                                ui.set_width(half_w);
                                ui.label(
                                    RichText::new("Password")
                                        .size(12.5)
                                        .color(tokens.text_secondary),
                                );
                                ui.add_space(4.0);
                                styled_input(
                                    ui,
                                    &mut state.server_form_pass,
                                    "Optional",
                                    half_w,
                                    true,
                                    tokens,
                                    false,
                                );
                            });
                        });
                    }

                    if let Some(err) = state.network_connect_error.clone() {
                        ui.add_space(12.0);
                        Frame::new()
                            .fill(tokens.danger_bg)
                            .stroke(Stroke::new(1.0, tokens.danger_border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_max_width((ui.available_width() - 96.0).max(120.0));
                                        ui.label(
                                            RichText::new("Connection failed")
                                                .size(12.5)
                                                .strong()
                                                .color(tokens.danger_text),
                                        );
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new(&err)
                                                .size(12.0)
                                                .color(tokens.text_secondary),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if action_button(ui, "Retry", ButtonVariant::Default, tokens)
                                            .clicked()
                                        {
                                            if let Ok(url) = validate_server_url(&state.server_form_url)
                                            {
                                                state.server_form_url = url;
                                                state.network_connect_error = None;
                                                state.network_connecting_server = true;
                                                *action = ShellAction::ConnectNewServer;
                                            }
                                        }
                                    });
                                });
                            });
                    } else if let Some(ref st) = state.server_status {
                        if !st.starts_with("Error:") {
                            let is_ok = st == "Connected!";
                            ui.add_space(12.0);
                            Frame::new()
                                .fill(if is_ok {
                                    Color32::from_rgba_unmultiplied(16, 185, 129, 26)
                                } else {
                                    tokens.control_track
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if is_ok {
                                        Color32::from_rgba_unmultiplied(16, 185, 129, 110)
                                    } else {
                                        tokens.card_border
                                    },
                                ))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new(st)
                                            .size(12.5)
                                            .strong()
                                            .color(if is_ok {
                                                Color32::from_rgb(52, 211, 153)
                                            } else {
                                                tokens.text_secondary
                                            }),
                                    );
                                });
                        }
                    }

                    ui.add_space(14.0);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let btn_lbl = if state.network_connecting_server {
                            "Connecting…"
                        } else {
                            "Connect & sync server"
                        };
                        if action_button(ui, btn_lbl, ButtonVariant::Primary, tokens).clicked()
                            && !state.network_connecting_server
                        {
                            match validate_server_url(&state.server_form_url) {
                                Ok(url) => {
                                    state.server_form_url = url;
                                    state.network_connect_error = None;
                                    state.network_connecting_server = true;
                                    *action = ShellAction::ConnectNewServer;
                                }
                                Err(err) => {
                                    state.network_connect_error = Some(err);
                                }
                            }
                        }
                    });
                });
        });
    };

    let render_discovered_panel = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        section_card(ui, tokens, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if two_col {
                        ui.set_min_height(240.0);
                    }
                    let unconnected_peers: Vec<_> = state
                        .discovered_valor_peers
                        .iter()
                        .filter(|p| {
                            !state.settings.media_servers.iter().any(|s| {
                                (!p.device_id.is_empty() && s.device_id == p.device_id)
                                    || s.base_url.trim_end_matches('/')
                                        == p.base_url.trim_end_matches('/')
                            })
                        })
                        .cloned()
                        .collect();

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Discovered devices")
                                .size(14.5)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        if !unconnected_peers.is_empty() || state.network_scanning_lan {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let scan_lbl = if state.network_scanning_lan {
                                    "Scanning…"
                                } else {
                                    "Scan LAN"
                                };
                                if action_button(ui, scan_lbl, ButtonVariant::Default, tokens)
                                    .clicked()
                                    && !state.network_scanning_lan
                                {
                                    state.network_scanning_lan = true;
                                    *action = ShellAction::DiscoverValorPeers;
                                }
                            });
                        }
                    });

                    ui.add_space(12.0);

                    if state.network_scanning_lan {
                        ui.add_space(48.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Scanning local network for Valor peers…")
                                    .size(12.5)
                                    .color(tokens.text_muted),
                            );
                        });
                    } else if unconnected_peers.is_empty() {
                        ui.add_space(44.0);
                        ui.vertical_centered(|ui| {
                            let empty_msg = if state.discovered_valor_peers.is_empty() {
                                "No Valor peers discovered on LAN"
                            } else {
                                "All discovered peers are already connected"
                            };
                            ui.label(
                                RichText::new(empty_msg)
                                    .size(12.5)
                                    .color(tokens.text_muted),
                            );
                            ui.add_space(12.0);
                            if action_button(ui, "Scan LAN", ButtonVariant::Default, tokens)
                                .clicked()
                            {
                                state.network_scanning_lan = true;
                                *action = ShellAction::DiscoverValorPeers;
                            }
                        });
                    } else {
                        let peers = unconnected_peers;
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            for (p_idx, peer) in peers.into_iter().enumerate() {
                                let selected = state.server_form_url.trim_end_matches('/')
                                    == peer.base_url.trim_end_matches('/');
                                let border_col = if selected {
                                    tokens.accent
                                } else {
                                    tokens.card_border
                                };
                                let fill_col = if selected {
                                    tokens.accent.gamma_multiply(0.10)
                                } else {
                                    tokens.control_track
                                };
                                Frame::new()
                                    .fill(fill_col)
                                    .stroke(Stroke::new(1.0, border_col))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    ui.label(
                                                        RichText::new(&peer.name)
                                                            .size(13.5)
                                                            .strong()
                                                            .color(tokens.text_primary),
                                                    );
                                                    tag_chip(ui, "PEER", tokens.accent);
                                                });
                                                ui.add_space(2.0);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    ui.label(
                                                        RichText::new(&peer.base_url)
                                                            .font(FontId::new(11.5, FontFamily::Monospace))
                                                            .color(tokens.text_secondary),
                                                    );
                                                    if paint_copy_icon_btn(
                                                        ui,
                                                        egui::Id::new(("net_peer_copy", p_idx)),
                                                        "Copy peer URL",
                                                        tokens,
                                                    ) {
                                                        ui.ctx().copy_text(peer.base_url.clone());
                                                        state.status_toast = Some((
                                                            format!("Copied {}", peer.base_url),
                                                            std::time::Instant::now(),
                                                        ));
                                                    }
                                                });
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} open · {} protected",
                                                        peer.open_count, peer.protected_count
                                                    ))
                                                    .size(11.5)
                                                    .color(tokens.text_muted),
                                                );
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                let btn_lbl = if selected { "Selected" } else { "Use" };
                                                let variant = if selected {
                                                    ButtonVariant::Primary
                                                } else {
                                                    ButtonVariant::Default
                                                };
                                                if action_button(ui, btn_lbl, variant, tokens).clicked() {
                                                    state.server_form_kind = "valor".to_string();
                                                    state.server_form_name = peer.name.clone();
                                                    state.server_form_url = peer.base_url.clone();
                                                    state.network_connect_error = None;
                                                }
                                            });
                                        });
                                    });
                            }
                        });
                    }
                });
        });
    };

    if two_col {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = col_gap;
            ui.vertical(|ui| {
                ui.set_width(left_w);
                render_connect_form(ui, state, action);
            });
            ui.vertical(|ui| {
                ui.set_width(right_w);
                render_discovered_panel(ui, state, action);
            });
        });
    } else {
        render_connect_form(ui, state, action);
        ui.add_space(14.0);
        render_discovered_panel(ui, state, action);
    }

    let _ = CARD_RADIUS;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture_cache::LruTextureCache;
    use valor_cast::CastProtocol;

    #[test]
    fn validators_and_search_keywords_behave_correctly() {
        assert_eq!(validate_port("9472"), Ok(9472));
        assert!(validate_port("80").is_err());
        assert!(validate_port("70000").is_err());
        assert!(validate_port("abc").is_err());

        assert_eq!(validate_room_code("ab12"), Ok("AB12".to_string()));
        assert!(validate_room_code("ab").is_err());
        assert!(validate_room_code("toolong123").is_err());
        assert!(validate_room_code("ab-12").is_err());

        assert_eq!(
            validate_server_url("192.168.1.10:8096/"),
            Ok("http://192.168.1.10:8096".to_string())
        );
        assert!(validate_server_url("").is_err());

        assert_eq!(match_search_section("tone"), Some(1));
        assert_eq!(match_search_section("port"), Some(0));
        assert_eq!(match_search_section("plex"), Some(5));
        assert_eq!(match_search_section("room"), Some(2));
    }

    #[test]
    fn network_page_renders_in_dark_and_light_at_720p_1080p_and_narrow() {
        for (light, (w, h)) in [
            (false, (1280.0, 720.0)),
            (false, (1920.0, 1080.0)),
            (true, (1280.0, 720.0)),
            (false, (680.0, 720.0)),
        ] {
            let ctx = egui::Context::default();
            let mut state = ShellState::new();
            state.available_encoders = valor_cast::AvailableEncoders {
                nvenc: true,
                qsv: false,
                amf: false,
                mf: true,
                x264: true,
            };
            state.cast_snapshot.stage = CastPrepStage::Playing;
            state.cast_snapshot.media_title = "Sample HDR Movie".to_string();
            state.cast_snapshot.source_codec = "HEVC".to_string();
            state.cast_snapshot.source_is_hdr = true;
            state.cast_snapshot.output_height = 1080;
            state.cast_snapshot.output_codec = "H.264".to_string();
            state.cast_snapshot.output_is_hdr = true;
            state.cast_snapshot.encoder_label = "NVIDIA (NVENC)".to_string();
            state.cast_snapshot.duration_secs = 120.0;
            state.cast_snapshot.position_secs = 30.0;
            state.cast_snapshot.device = Some(valor_cast::manual_device(
                "192.168.1.25",
                Some("Living Room TV"),
                CastProtocol::Chromecast,
            ));
            let tokens = ShellTokens::from_accent_and_mode("ember", if light { "light" } else { "dark" }, light);
            let mut textures = LruTextureCache::default();
            let mut action = ShellAction::None;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                render_servers_page(ui, &mut state, &tokens, &[], &mut textures, &mut action);
            });
            out.textures_delta.clear();
        }
    }
}

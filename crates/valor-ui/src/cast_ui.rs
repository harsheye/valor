
use crate::{
    cnx_kit::{draw_cnx_icon, CnxIcon},
    cnx_theme::{font_mono, font_outfit_medium, font_outfit_regular, font_outfit_semibold},
    shell_state::ShellState,
    shell_tokens::ShellTokens,
    ui_helpers::{modal_checkbox_pill, modal_close_button, modal_text_input, paint_modal_card},
    ui_kit::{contrast_on_accent, layout_single_line_ellipsis},
};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Order, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui,
};
use std::path::PathBuf;
use valor_cast::{CastPrepStage, CastProtocol};

#[derive(Debug, Clone, PartialEq)]
pub enum CastUiAction {
    Rescan,
    AddManual {
        ip: String,
        name: String,
        protocol: CastProtocol,
    },
    StartCast {
        device_id: String,
        path: PathBuf,
        start_secs: f64,
    },
    SwitchDevice {
        device_id: String,
    },
    TogglePlayPause,
    Seek(f64),
    SetVolume(f64),
    ToggleMute,
    ToggleLoop,
    SelectAudio(usize),
    SelectSubtitle(Option<usize>),
    ContinueHere,
    Disconnect,
    SavePrefs,
}

fn fmt_hms(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".into();
    }
    let total = secs as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn render_cast_picker_modal(
    ui: &mut Ui,
    window_rect: Rect,
    state: &mut ShellState,
    tokens: &ShellTokens,
) {
    if !state.cast_modal_open {
        return;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.cast_modal_open = false;
        return;
    }

    let filters: &[(&str, Option<CastProtocol>)] = &[
        ("All", None),
        ("Chromecast", Some(CastProtocol::Chromecast)),
        ("DLNA", Some(CastProtocol::Dlna)),
        ("Roku", Some(CastProtocol::Roku)),
        ("AirPlay", Some(CastProtocol::AirPlay)),
        ("Web / TV", Some(CastProtocol::WebReceiver)),
    ];
    let proto_filter = filters.get(state.cast_filter_proto).and_then(|f| f.1);
    let filtered_devices: Vec<_> = state
        .cast_devices
        .iter()
        .filter(|d| proto_filter.is_none_or(|p| d.protocol == p))
        .cloned()
        .collect();

    // Per-protocol counts for the filter rail (All = every discovered device).
    let filter_counts: Vec<usize> = filters
        .iter()
        .map(|f| match f.1 {
            None => state.cast_devices.len(),
            Some(p) => state
                .cast_devices
                .iter()
                .filter(|d| d.protocol == p)
                .count(),
        })
        .collect();

    let is_casting = state.cast_snapshot.stage != CastPrepStage::Idle
        && state.cast_snapshot.device.is_some();

    let modal_w = (window_rect.width() - 48.0).clamp(400.0, 680.0);
    let list_h = if filtered_devices.is_empty() {
        176.0
    } else {
        (filtered_devices.len() as f32 * 70.0 - 8.0).clamp(132.0, 250.0)
    };
    let error_h = if state.cast_snapshot.error.is_some() {
        52.0
    } else {
        0.0
    };
    let options_h = if state.cast_options_expanded { 248.0 } else { 0.0 };
    // header + source strip + filter rail + gaps + list + manual-add + options toggle.
    let desired_h = 356.0 + error_h + list_h + options_h;
    let modal_h = desired_h.min((window_rect.height() - 40.0).max(360.0));
    let modal_rect = Rect::from_center_size(window_rect.center(), vec2(modal_w, modal_h));

    // Entrance: fade/slide the card in over ~180ms (UI Pro Max: exit faster than enter).
    let open_t = ui
        .ctx()
        .animate_bool_with_time(Id::new("valor_cast_picker_open"), true, 0.18);
    let modal_rect = modal_rect.translate(vec2(0.0, (1.0 - open_t) * 10.0));

    egui::Area::new(Id::new("valor_cast_picker_modal"))
        .order(Order::Foreground)
        .fixed_pos(window_rect.min)
        .show(ui.ctx(), |ui| {
            let backdrop = ui.allocate_rect(window_rect, Sense::click());
            let scrim_alpha = ((if tokens.is_light_mode { 110 } else { 185 }) as f32 * open_t) as u8;
            ui.painter().rect_filled(
                window_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, scrim_alpha),
            );
            if backdrop.clicked() {
                let inside = backdrop
                    .interact_pointer_pos()
                    .is_some_and(|p| modal_rect.contains(p));
                if !inside {
                    state.cast_modal_open = false;
                    return;
                }
            }

            ui.allocate_rect(modal_rect, Sense::click());
            paint_modal_card(ui, modal_rect, 20, tokens);

            // Accent wash along the top edge of the card (dark mode only).
            if !tokens.is_light_mode {
                let wash = Rect::from_min_max(
                    modal_rect.min + vec2(24.0, 0.0),
                    pos2(modal_rect.right() - 24.0, modal_rect.top() + 44.0),
                );
                let fade = |c: Color32, a: f32| {
                    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * open_t) as u8)
                };
                let a = tokens.accent;
                let alpha = if tokens.is_light_mode { 26.0 } else { 44.0 };
                let mut mesh = egui::Mesh::default();
                mesh.colored_vertex(wash.left_top(), fade(a, alpha));
                mesh.colored_vertex(wash.right_top(), fade(a, alpha));
                mesh.colored_vertex(wash.right_bottom(), fade(a, 0.0));
                mesh.colored_vertex(wash.left_bottom(), fade(a, 0.0));
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                ui.painter().add(egui::Shape::mesh(mesh));
            }

            let inner = modal_rect.shrink(24.0);
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            cui.set_clip_rect(inner);

            cui.horizontal(|ui| {
                // Solid accent badge with a dark cast glyph (44px touch target).
                let (badge_r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                ui.painter().rect_filled(badge_r, CornerRadius::same(13), tokens.accent);
                let ico_r = Rect::from_center_size(badge_r.center(), vec2(20.0, 20.0));
                draw_cnx_icon(
                    ui.painter(),
                    ico_r,
                    CnxIcon::Cast,
                    contrast_on_accent(tokens.accent),
                    1.9,
                );
                ui.add_space(8.0);

                let target_name = state
                    .cast_target_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .or_else(|| {
                        (!state.cast_snapshot.media_title.is_empty())
                            .then(|| state.cast_snapshot.media_title.clone())
                    })
                    .unwrap_or_else(|| "Select a video or choose a receiver".into());

                let title_max_w = (inner.width() - 176.0).max(120.0);
                ui.allocate_ui_with_layout(
                    vec2(title_max_w, 44.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let title_txt = if is_casting { "Casting now" } else { "Cast to device" };
                        ui.label(
                            RichText::new(title_txt)
                                .font(font_outfit_semibold(18.0))
                                .color(tokens.text_primary),
                        );
                        let sub_g = layout_single_line_ellipsis(
                            ui.ctx(),
                            &target_name,
                            font_outfit_regular(12.0),
                            tokens.text_secondary,
                            title_max_w,
                        );
                        let sub_r = ui.add(egui::Label::new(sub_g).sense(Sense::hover()));
                        if target_name != "Select a video or choose a receiver" {
                            sub_r.on_hover_text(&target_name);
                        }
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if modal_close_button(ui, ui.make_persistent_id("cast_modal_close_btn"), tokens).clicked() {
                        state.cast_modal_open = false;
                    }
                    ui.add_space(6.0);
                    // Status pill: live "on air" while casting, else discovery state.
                    let (status_txt, status_col) = if is_casting {
                        ("● LIVE", tokens.accent)
                    } else if state.cast_snapshot.scanning {
                        ("Scanning…", tokens.accent)
                    } else {
                        ("Ready", tokens.text_secondary)
                    };
                    let sfont = font_outfit_semibold(10.5);
                    let sg = ui
                        .painter()
                        .layout_no_wrap(status_txt.to_string(), sfont.clone(), status_col);
                    let (sr, _) = ui.allocate_exact_size(vec2(sg.size().x + 16.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(sr, CornerRadius::same(12), tokens.soft_accent);
                    ui.painter()
                        .text(sr.center(), Align2::CENTER_CENTER, status_txt, sfont, status_col);
                    ui.add_space(6.0);
                    let scan_lbl = if state.cast_snapshot.scanning {
                        "Scanning…"
                    } else {
                        "Rescan"
                    };
                    if small_pill_button(ui, scan_lbl, state.cast_snapshot.scanning, tokens).clicked()
                    {
                        state.cast_actions.push(CastUiAction::Rescan);
                    }
                });
            });

            // "NOW CASTING" source strip — what is being sent, where, and how.
            if is_casting {
                cui.add_space(10.0);
                let snap = &state.cast_snapshot;
                let dev_txt = snap
                    .device
                    .as_ref()
                    .map(|d| format!("{} · {}", d.name, d.protocol.label()))
                    .unwrap_or_else(|| "Receiver".into());
                let enc_txt = if snap.encoder_label.is_empty() {
                    String::new()
                } else if snap.stage == CastPrepStage::Transcoding {
                    format!(" · {} {:.0}%", snap.encoder_label, snap.transcode_percent)
                } else {
                    format!(" · {}", snap.encoder_label)
                };
                let strip = format!("NOW CASTING  {}  →  {}{}", snap.media_title, dev_txt, enc_txt);
                let (strip_r, _) =
                    cui.allocate_exact_size(vec2(cui.available_width(), 28.0), Sense::hover());
                ui.painter()
                    .rect_filled(strip_r, CornerRadius::same(8), tokens.soft_accent);
                ui.painter().text(
                    pos2(strip_r.left() + 12.0, strip_r.center().y),
                    Align2::LEFT_CENTER,
                    strip,
                    font_outfit_semibold(11.0),
                    tokens.accent,
                );
            }

            cui.add_space(14.0);

            // Filter rail: sliding accent indicator + per-protocol device counts.
            let (track_r, _) = cui.allocate_exact_size(vec2(cui.available_width(), 38.0), Sense::hover());
            ui.painter().rect(
                track_r,
                CornerRadius::same(12),
                tokens.field_fill,
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );
            let pad = 4.0_f32;
            let gap = 4.0_f32;
            let seg_h = track_r.height() - pad * 2.0;
            let seg_w = (track_r.width() - pad * 2.0 - gap * (filters.len() as f32 - 1.0))
                / filters.len() as f32;
            let sel = state.cast_filter_proto.min(filters.len().saturating_sub(1));
            let anim_x = ui.ctx().animate_value_with_time(
                cui.make_persistent_id("cast_proto_seg_x"),
                track_r.left() + pad + sel as f32 * (seg_w + gap),
                0.18,
            );
            let ind_r = Rect::from_min_size(pos2(anim_x, track_r.top() + pad), vec2(seg_w, seg_h));
            ui.painter().rect_filled(ind_r, CornerRadius::same(9), tokens.accent);
            for (idx, (lbl, _)) in filters.iter().enumerate() {
                let seg_r = Rect::from_min_size(
                    pos2(track_r.left() + pad + idx as f32 * (seg_w + gap), track_r.top() + pad),
                    vec2(seg_w, seg_h),
                );
                let resp = ui.interact(seg_r, cui.make_persistent_id(("cast_proto_seg", idx)), Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let active = sel == idx;
                if !active && resp.hovered() {
                    ui.painter()
                        .rect_filled(seg_r, CornerRadius::same(9), tokens.hover_fill);
                }
                let fg = if active {
                    contrast_on_accent(tokens.accent)
                } else if resp.hovered() {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                };
                let count = filter_counts.get(idx).copied().unwrap_or(0);
                let txt = format!("{lbl} · {count}");
                ui.painter().text(
                    seg_r.center(),
                    Align2::CENTER_CENTER,
                    txt,
                    if active {
                        font_outfit_semibold(12.0)
                    } else {
                        font_outfit_medium(12.0)
                    },
                    fg,
                );
                if resp.clicked() {
                    state.cast_filter_proto = idx;
                }
            }

            cui.add_space(10.0);

            if let Some(err) = state.cast_snapshot.error.as_deref() {
                egui::Frame::new()
                    .fill(tokens.danger_bg)
                    .stroke(Stroke::new(1.0, tokens.danger_border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(12, 9))
                    .show(&mut cui, |ui| {
                        ui.label(
                            RichText::new(err)
                                .font(font_outfit_regular(12.0))
                                .color(tokens.danger_text),
                        );
                    });
                cui.add_space(8.0);
            }

            let target_path = state
                .cast_target_path
                .clone()
                .or_else(|| state.cast_snapshot.media_path.clone());
            let start_secs = if state.cast_target_path.is_some() {
                state.cast_target_start_secs
            } else {
                state.cast_snapshot.position_secs
            };
            let active_dev_id = state.cast_snapshot.device.as_ref().map(|d| d.id.clone());

            let scroll_avail_h = (cui.available_height()
                - if state.cast_options_expanded { 340.0 } else { 128.0 })
            .max(112.0);
            let max_list_h = list_h.min(scroll_avail_h);

            if filtered_devices.is_empty() {
                let (empty_r, _) =
                    cui.allocate_exact_size(vec2(cui.available_width(), max_list_h), Sense::hover());
                ui.painter().rect(
                    empty_r,
                    CornerRadius::same(14),
                    tokens.field_fill,
                    Stroke::new(1.0, tokens.divider),
                    StrokeKind::Inside,
                );

                let cx = empty_r.center().x;
                let top_y = empty_r.center().y - if state.cast_snapshot.scanning { 30.0 } else { 42.0 };
                let orb_r = Rect::from_center_size(pos2(cx, top_y), vec2(52.0, 52.0));
                // Double-ring orb with a solid cast glyph — reads as a radar sweep.
                ui.painter().circle_stroke(
                    orb_r.center(),
                    32.0,
                    Stroke::new(1.0, tokens.accent.gamma_multiply(0.18)),
                );
                ui.painter()
                    .circle_filled(orb_r.center(), 26.0, tokens.soft_accent);
                ui.painter().circle_stroke(
                    orb_r.center(),
                    26.0,
                    Stroke::new(1.0, tokens.accent.gamma_multiply(0.4)),
                );
                draw_cnx_icon(
                    ui.painter(),
                    Rect::from_center_size(orb_r.center(), vec2(22.0, 22.0)),
                    CnxIcon::Cast,
                    tokens.accent,
                    1.8,
                );

                let (title, desc) = if state.cast_snapshot.scanning {
                    (
                        "Searching your local network…",
                        "Looking for Chromecast, DLNA, Roku & AirPlay receivers",
                    )
                } else {
                    (
                        "No matching devices found",
                        "Ensure your TV is on the same Wi-Fi, rescan, or add an IP below.",
                    )
                };
                ui.painter().text(
                    pos2(cx, orb_r.bottom() + 14.0),
                    Align2::CENTER_CENTER,
                    title,
                    font_outfit_semibold(13.5),
                    tokens.text_primary,
                );
                ui.painter().text(
                    pos2(cx, orb_r.bottom() + 33.0),
                    Align2::CENTER_CENTER,
                    desc,
                    font_outfit_regular(11.5),
                    tokens.text_secondary,
                );
                if !state.cast_snapshot.scanning {
                    let btn_r = Rect::from_center_size(
                        pos2(cx, orb_r.bottom() + 62.0),
                        vec2(124.0, 28.0),
                    );
                    let btn_resp = ui.interact(
                        btn_r,
                        cui.make_persistent_id("cast_empty_rescan_btn"),
                        Sense::click(),
                    );
                    if btn_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    ui.painter().rect(
                        btn_r,
                        CornerRadius::same(8),
                        if btn_resp.hovered() {
                            tokens.accent.gamma_multiply(0.24)
                        } else {
                            tokens.soft_accent
                        },
                        Stroke::new(1.0, tokens.accent.gamma_multiply(0.45)),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        btn_r.center(),
                        Align2::CENTER_CENTER,
                        "Rescan network",
                        font_outfit_semibold(11.5),
                        tokens.accent,
                    );
                    if btn_resp.clicked() {
                        state.cast_actions.push(CastUiAction::Rescan);
                    }
                }
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("valor_cast_dev_list")
                    .max_height(max_list_h)
                    .auto_shrink([false, true])
                    .show(&mut cui, |ui| {
                        let row_w = ui.available_width();
                        for (idx, dev) in filtered_devices.iter().enumerate() {
                            let is_connected = active_dev_id.as_deref() == Some(dev.id.as_str())
                                && state.cast_snapshot.stage != CastPrepStage::Idle;
                            let (row_r, row_resp) =
                                ui.allocate_exact_size(vec2(row_w, 62.0), Sense::hover());
                            // Connected rows get a solid accent rail + tint; others lift on hover.
                            ui.painter().rect(
                                row_r,
                                CornerRadius::same(14),
                                if is_connected {
                                    tokens.selected_fill
                                } else if row_resp.hovered() {
                                    tokens.hover_fill
                                } else {
                                    tokens.field_fill
                                },
                                Stroke::new(
                                    1.0,
                                    if is_connected {
                                        tokens.accent
                                    } else {
                                        tokens.card_border
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            if is_connected {
                                let rail = Rect::from_min_max(
                                    pos2(row_r.left() + 1.0, row_r.top() + 10.0),
                                    pos2(row_r.left() + 4.0, row_r.bottom() - 10.0),
                                );
                                ui.painter()
                                    .rect_filled(rail, CornerRadius::same(2), tokens.accent);
                            }

                            let inner_r = row_r.shrink2(vec2(14.0, 10.0));
                            let mut rui = ui.new_child(egui::UiBuilder::new().max_rect(inner_r));
                            rui.horizontal_centered(|ui| {
                                // Presence dot + device glyph tile.
                                let (dev_ico_r, _) =
                                    ui.allocate_exact_size(vec2(42.0, 42.0), Sense::hover());
                                ui.painter().rect(
                                    dev_ico_r,
                                    CornerRadius::same(12),
                                    if is_connected {
                                        tokens.accent
                                    } else {
                                        tokens.control_track
                                    },
                                    Stroke::new(
                                        1.0,
                                        if is_connected {
                                            tokens.accent
                                        } else {
                                            tokens.card_border
                                        },
                                    ),
                                    StrokeKind::Inside,
                                );
                                draw_cnx_icon(
                                    ui.painter(),
                                    Rect::from_center_size(dev_ico_r.center(), vec2(18.0, 18.0)),
                                    CnxIcon::Cast,
                                    if is_connected {
                                        contrast_on_accent(tokens.accent)
                                    } else {
                                        tokens.text_secondary
                                    },
                                    1.7,
                                );
                                let dot_c = pos2(dev_ico_r.right() - 2.0, dev_ico_r.top() + 2.0);
                                ui.painter().circle_filled(
                                    dot_c,
                                    4.5,
                                    if is_connected {
                                        tokens.success
                                    } else {
                                        tokens.divider_strong
                                    },
                                );
                                ui.add_space(6.0);

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&dev.name)
                                                .font(font_outfit_semibold(14.0))
                                                .color(tokens.text_primary),
                                        );
                                        ui.add_space(4.0);
                                        badge_chip(ui, dev.protocol.label(), tokens);
                                        if is_connected {
                                            ui.add_space(2.0);
                                            badge_chip(ui, "● Connected", tokens);
                                        }
                                    });
                                    let sub = if dev.protocol == CastProtocol::WebReceiver {
                                        state
                                            .cast_snapshot
                                            .receiver_url
                                            .clone()
                                            .unwrap_or_else(|| {
                                                format!("http://{}/receiver", dev.ip)
                                            })
                                    } else if dev.port > 0 {
                                        format!("{}:{} · {}", dev.ip, dev.port, dev.model)
                                    } else {
                                        format!("{} · {}", dev.ip, dev.model)
                                    };
                                    ui.label(
                                        RichText::new(sub)
                                            .font(font_mono(11.0))
                                            .color(tokens.text_secondary),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if is_connected {
                                        if small_pill_button(ui, "Disconnect", true, tokens)
                                            .clicked()
                                        {
                                            state.cast_actions.push(CastUiAction::Disconnect);
                                        }
                                    } else if let Some(ref p) = target_path {
                                        let btn_lbl = if active_dev_id.is_some()
                                            && state.cast_snapshot.stage != CastPrepStage::Idle
                                        {
                                            "Switch"
                                        } else {
                                            "Cast here"
                                        };
                                        if small_pill_button(ui, btn_lbl, true, tokens).clicked() {
                                            if active_dev_id.is_some()
                                                && state.cast_snapshot.stage != CastPrepStage::Idle
                                                && state.cast_target_path.is_none()
                                            {
                                                state.cast_actions.push(
                                                    CastUiAction::SwitchDevice {
                                                        device_id: dev.id.clone(),
                                                    },
                                                );
                                            } else {
                                                state.cast_actions.push(CastUiAction::StartCast {
                                                    device_id: dev.id.clone(),
                                                    path: p.clone(),
                                                    start_secs,
                                                });
                                            }
                                        }
                                    }
                                    if dev.protocol == CastProtocol::WebReceiver {
                                        if let Some(ref url) = state.cast_snapshot.receiver_url {
                                            ui.add_space(6.0);
                                            if small_pill_button(ui, "Copy URL", false, tokens)
                                                .clicked()
                                            {
                                                ui.ctx().copy_text(url.clone());
                                            }
                                        }
                                    }
                                });
                            });

                            if idx + 1 < filtered_devices.len() {
                                ui.add_space(8.0);
                            }
                        }
                    });
            }

            cui.add_space(10.0);

            // Manual add — labeled fields (labels stay visible, never placeholder-only).
            egui::Frame::new()
                .fill(tokens.field_fill)
                .stroke(Stroke::new(1.0, tokens.divider))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(14, 12))
                .show(&mut cui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("ADD DEVICE BY IP")
                                .font(font_outfit_semibold(10.5))
                                .color(tokens.text_tertiary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new("Can't see your TV? Add it directly.")
                                    .font(font_outfit_regular(11.0))
                                    .color(tokens.text_tertiary),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    let manual_protos = [
                        CastProtocol::Chromecast,
                        CastProtocol::Dlna,
                        CastProtocol::Roku,
                        CastProtocol::AirPlay,
                    ];
                    let pidx = state.cast_manual_proto_idx.min(manual_protos.len() - 1);
                    let add_btn_w = 104.0;
                    let btn_h = 38.0;
                    let avail = ui.available_width();
                    // Three labeled columns across the top row of the form.
                    let proto_w = 118.0;
                    let rest_w = (avail - proto_w - add_btn_w - 24.0).max(160.0);
                    let ip_w = (rest_w * 0.55).max(115.0);
                    let name_w = (rest_w - ip_w).max(95.0);

                    let field_label = |ui: &mut Ui, txt: &str| {
                        ui.label(
                            RichText::new(txt)
                                .font(font_outfit_medium(11.0))
                                .color(tokens.text_secondary),
                        );
                        ui.add_space(3.0);
                    };

                    let mut ip_resp = None;
                    let mut name_resp = None;
                    let mut add_resp = None;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;

                        // Protocol (cycles on click — same behavior as before).
                        ui.allocate_ui_with_layout(
                            vec2(proto_w, btn_h + 19.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                field_label(ui, "Protocol");
                                if protocol_cycle_button(ui, manual_protos[pidx].label(), tokens)
                                    .on_hover_text("Click to switch protocol")
                                    .clicked()
                                {
                                    state.cast_manual_proto_idx = (pidx + 1) % manual_protos.len();
                                }
                            },
                        );
                        ui.add_space(8.0);

                        ui.allocate_ui_with_layout(
                            vec2(ip_w, btn_h + 19.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                field_label(ui, "IP address");
                                ip_resp = Some(modal_text_input(
                                    ui,
                                    ui.make_persistent_id("cast_manual_ip_input"),
                                    &mut state.cast_manual_ip,
                                    "192.168.1.50",
                                    ip_w,
                                    btn_h,
                                    tokens,
                                ));
                            },
                        );
                        ui.add_space(8.0);

                        ui.allocate_ui_with_layout(
                            vec2(name_w, btn_h + 19.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                field_label(ui, "Device name");
                                name_resp = Some(modal_text_input(
                                    ui,
                                    ui.make_persistent_id("cast_manual_name_input"),
                                    &mut state.cast_manual_name,
                                    "Living Room TV",
                                    name_w,
                                    btn_h,
                                    tokens,
                                ));
                            },
                        );
                        ui.add_space(8.0);

                        ui.allocate_ui_with_layout(
                            vec2(add_btn_w, btn_h + 19.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                field_label(ui, "\u{00a0}");
                                let can_add = !state.cast_manual_ip.trim().is_empty();
                                add_resp = Some(accent_cta_button(
                                    ui,
                                    "Add device",
                                    add_btn_w,
                                    btn_h,
                                    can_add,
                                    tokens,
                                ));
                            },
                        );
                    });

                    let can_add = !state.cast_manual_ip.trim().is_empty();
                    let enter_submit = (ip_resp
                        .as_ref()
                        .is_some_and(|r| r.has_focus())
                        || name_resp.as_ref().is_some_and(|r| r.has_focus()))
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    if can_add
                        && (add_resp.as_ref().is_some_and(|r| r.clicked()) || enter_submit)
                    {
                        state.cast_actions.push(CastUiAction::AddManual {
                            ip: state.cast_manual_ip.trim().to_string(),
                            name: state.cast_manual_name.trim().to_string(),
                            protocol: manual_protos[pidx],
                        });
                        state.cast_manual_ip.clear();
                        state.cast_manual_name.clear();
                    }
                });

            cui.add_space(12.0);

            // Options disclosure — 44px target, icon tile, live preset summary.
            let (tog_r, tog_resp) =
                cui.allocate_exact_size(vec2(cui.available_width(), 44.0), Sense::click());
            if tog_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            ui.painter().rect(
                tog_r,
                CornerRadius::same(12),
                if tog_resp.hovered() {
                    tokens.hover_fill
                } else {
                    tokens.field_fill
                },
                Stroke::new(
                    1.0,
                    if state.cast_options_expanded {
                        tokens.accent.gamma_multiply(0.45)
                    } else {
                        tokens.card_border
                    },
                ),
                StrokeKind::Inside,
            );
            let tile_r = Rect::from_center_size(
                pos2(tog_r.left() + 22.0, tog_r.center().y),
                vec2(28.0, 28.0),
            );
            ui.painter()
                .rect_filled(tile_r, CornerRadius::same(8), tokens.soft_accent);
            draw_cnx_icon(
                ui.painter(),
                Rect::from_center_size(tile_r.center(), vec2(15.0, 15.0)),
                CnxIcon::Sliders,
                tokens.accent,
                1.7,
            );
            ui.painter().text(
                pos2(tog_r.left() + 42.0, tog_r.center().y),
                Align2::LEFT_CENTER,
                "Cast & Transcode Options",
                font_outfit_semibold(13.0),
                tokens.text_primary,
            );

            let res_summary = match state.settings.cast.max_height {
                2160 => "4K",
                1080 => "1080p",
                720 => "720p",
                480 => "480p",
                _ => "Original",
            };
            let enc_summary = match state.settings.cast.preferred_encoder.to_ascii_lowercase().as_str() {
                "nvenc" => "NVENC",
                "qsv" => "QSV",
                "amf" => "AMF",
                "mf" => "Win MF",
                "software" => "x264",
                _ => "Auto",
            };
            let summary_txt = format!("{res_summary} · {enc_summary}");
            // Active-preset chip on the right, then the disclosure chevron.
            let sfont = font_mono(11.0);
            let sg = ui
                .painter()
                .layout_no_wrap(summary_txt.clone(), sfont.clone(), tokens.accent);
            let chip_r = Rect::from_min_size(
                pos2(tog_r.right() - 30.0 - (sg.size().x + 16.0), tog_r.center().y - 11.0),
                vec2(sg.size().x + 16.0, 22.0),
            );
            ui.painter()
                .rect_filled(chip_r, CornerRadius::same(11), tokens.soft_accent);
            ui.painter().text(
                chip_r.center(),
                Align2::CENTER_CENTER,
                summary_txt,
                sfont,
                tokens.accent,
            );
            let chev_r =
                Rect::from_center_size(pos2(tog_r.right() - 15.0, tog_r.center().y), vec2(13.0, 13.0));
            draw_cnx_icon(
                ui.painter(),
                chev_r,
                if state.cast_options_expanded {
                    CnxIcon::ChevronDown
                } else {
                    CnxIcon::ChevronRight
                },
                tokens.text_secondary,
                1.7,
            );
            if tog_resp.clicked() {
                state.cast_options_expanded = !state.cast_options_expanded;
            }

            if state.cast_options_expanded {
                cui.add_space(8.0);
                let prev = state.settings.cast.clone();
                egui::Frame::new()
                    .fill(tokens.field_fill)
                    .stroke(Stroke::new(1.0, tokens.card_border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(&mut cui, |ui| {
                        // Group label + helper line, then each control on its own row.
                        ui.label(
                            RichText::new("TRANSCODE")
                                .font(font_outfit_semibold(10.5))
                                .color(tokens.text_tertiary),
                        );
                        ui.label(
                            RichText::new("Applied to the next cast. Hardware encoders are used when available.")
                                .font(font_outfit_regular(11.0))
                                .color(tokens.text_tertiary),
                        );
                        ui.add_space(8.0);
                        let label_w = 108.0;
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(label_w, 26.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Max resolution")
                                            .font(font_outfit_medium(12.0))
                                            .color(tokens.text_secondary),
                                    );
                                },
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                for (h, lbl) in [
                                    (0u32, "Original"),
                                    (2160, "4K"),
                                    (1080, "1080p"),
                                    (720, "720p"),
                                    (480, "480p"),
                                ] {
                                    if small_pill_button(
                                        ui,
                                        lbl,
                                        state.settings.cast.max_height == h,
                                        tokens,
                                    )
                                    .clicked()
                                    {
                                        state.settings.cast.max_height = h;
                                    }
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(label_w, 26.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Max bitrate")
                                            .font(font_outfit_medium(12.0))
                                            .color(tokens.text_secondary),
                                    );
                                },
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                for (b, lbl) in [
                                    (0u32, "Unlimited"),
                                    (20, "20 Mbps"),
                                    (12, "12 Mbps"),
                                    (8, "8 Mbps"),
                                    (4, "4 Mbps"),
                                ] {
                                    if small_pill_button(
                                        ui,
                                        lbl,
                                        state.settings.cast.max_bitrate_mbps == b,
                                        tokens,
                                    )
                                    .clicked()
                                    {
                                        state.settings.cast.max_bitrate_mbps = b;
                                    }
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(label_w, 26.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Encoder")
                                            .font(font_outfit_medium(12.0))
                                            .color(tokens.text_secondary),
                                    );
                                },
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                for (code, lbl) in [
                                    ("auto", "Auto"),
                                    ("nvenc", "NVENC"),
                                    ("qsv", "QSV"),
                                    ("amf", "AMF"),
                                    ("mf", "Win MF"),
                                    ("software", "x264"),
                                ] {
                                    if small_pill_button(
                                        ui,
                                        lbl,
                                        state
                                            .settings
                                            .cast
                                            .preferred_encoder
                                            .eq_ignore_ascii_case(code),
                                        tokens,
                                    )
                                    .clicked()
                                    {
                                        state.settings.cast.preferred_encoder = code.into();
                                        state.settings.cast.force_software_encode =
                                            code == "software";
                                    }
                                }
                            });
                        });

                        ui.add_space(8.0);
                        let sep_w = ui.available_width();
                        let (sep_r, _) = ui.allocate_exact_size(vec2(sep_w, 1.0), Sense::hover());
                        ui.painter().hline(
                            sep_r.x_range(),
                            sep_r.center().y,
                            Stroke::new(1.0, tokens.row_divider),
                        );
                        ui.add_space(8.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            modal_checkbox_pill(
                                ui,
                                ui.make_persistent_id("cast_opt_sdr"),
                                &mut state.settings.cast.force_sdr,
                                "Force SDR tone-map",
                                tokens,
                            );
                            modal_checkbox_pill(
                                ui,
                                ui.make_persistent_id("cast_opt_burn"),
                                &mut state.settings.cast.always_burn_subtitles,
                                "Burn subtitles",
                                tokens,
                            );
                            modal_checkbox_pill(
                                ui,
                                ui.make_persistent_id("cast_opt_subbg"),
                                &mut state.settings.cast.burned_subtitle_background,
                                "Sub backdrop",
                                tokens,
                            );
                            modal_checkbox_pill(
                                ui,
                                ui.make_persistent_id("cast_opt_stereo"),
                                &mut state.settings.cast.force_stereo,
                                "Force stereo",
                                tokens,
                            );
                            modal_checkbox_pill(
                                ui,
                                ui.make_persistent_id("cast_opt_loud"),
                                &mut state.settings.cast.normalize_loudness,
                                "Normalize loudness",
                                tokens,
                            );
                            modal_checkbox_pill(
                                ui,
                                ui.make_persistent_id("cast_opt_autosub"),
                                &mut state.settings.cast.start_subtitle,
                                "Auto-start subs",
                                tokens,
                            );
                        });
                    });
                if state.settings.cast != prev {
                    let _ = state.settings.save();
                    state.cast_actions.push(CastUiAction::SavePrefs);
                }
            }
        });
}

pub fn render_active_cast_bar(
    ui: &mut Ui,
    container_rect: Rect,
    state: &mut ShellState,
    tokens: &ShellTokens,
) {
    let snap = &state.cast_snapshot;
    if snap.stage == CastPrepStage::Idle {
        return;
    }

    let bar_h = 74.0;
    let bar_rect = Rect::from_min_max(
        pos2(container_rect.left() + 12.0, container_rect.bottom() - bar_h - 10.0),
        pos2(container_rect.right() - 12.0, container_rect.bottom() - 10.0),
    );

    egui::Area::new(Id::new("valor_active_cast_bar"))
        .order(Order::Foreground)
        .fixed_pos(bar_rect.min)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(bar_rect.size());
            ui.set_max_size(bar_rect.size());
            ui.painter().rect(
                bar_rect,
                CornerRadius::same(14),
                tokens.window_bg.gamma_multiply(0.96),
                Stroke::new(1.0, tokens.accent.gamma_multiply(0.7)),
                StrokeKind::Inside,
            );
            let inner = bar_rect.shrink2(vec2(14.0, 8.0));
            let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            bui.set_clip_rect(inner);

            bui.horizontal(|ui| {
                let (ico_r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                draw_cnx_icon(ui.painter(), ico_r, CnxIcon::Cast, tokens.accent, 1.8);
                let dev_name = snap
                    .device
                    .as_ref()
                    .map(|d| format!("{} ({})", d.name, d.protocol.label()))
                    .unwrap_or_else(|| "Casting".into());
                ui.label(
                    RichText::new(format!("{} · {}", dev_name, snap.media_title))
                        .font(font_outfit_semibold(13.0))
                        .color(tokens.text_primary),
                );
                if !snap.encoder_label.is_empty() {
                    let route_txt = if snap.stage == CastPrepStage::Transcoding {
                        format!("{} {:.0}%", snap.encoder_label, snap.transcode_percent)
                    } else {
                        snap.encoder_label.clone()
                    };
                    badge_chip(ui, &route_txt, tokens);
                }
                if snap.burned_subtitles {
                    badge_chip(ui, "Burned subs", tokens);
                }
                if let Some(ref n) = snap.notice {
                    ui.label(RichText::new(n).size(11.0).color(tokens.text_secondary));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if small_pill_button(ui, "Disconnect", false, tokens).clicked() {
                        state.cast_actions.push(CastUiAction::Disconnect);
                    }
                    if small_pill_button(ui, "Continue here", true, tokens).clicked() {
                        state.cast_actions.push(CastUiAction::ContinueHere);
                    }
                    if small_pill_button(ui, "Switch / Options", false, tokens).clicked() {
                        state.cast_target_path = None;
                        state.cast_modal_open = true;
                    }
                    if snap
                        .device
                        .as_ref()
                        .is_some_and(|d| d.protocol == CastProtocol::WebReceiver)
                    {
                        if let Some(ref url) = snap.receiver_url {
                            if small_pill_button(ui, "Copy TV link", false, tokens).clicked() {
                                ui.ctx().copy_text(url.clone());
                            }
                        }
                    }
                });
            });

            bui.add_space(4.0);
            bui.horizontal(|ui| {
                let pp_lbl = if snap.stage == CastPrepStage::Paused {
                    "Play"
                } else {
                    "Pause"
                };
                if small_pill_button(ui, pp_lbl, true, tokens).clicked() {
                    state.cast_actions.push(CastUiAction::TogglePlayPause);
                }
                if small_pill_button(ui, if snap.loop_enabled { "Loop: On" } else { "Loop" }, snap.loop_enabled, tokens).clicked() {
                    state.cast_actions.push(CastUiAction::ToggleLoop);
                }

                let max_d = snap.duration_secs.max(1.0);
                let mut pos = snap.position_secs.clamp(0.0, max_d);
                ui.label(
                    RichText::new(fmt_hms(pos))
                        .font(font_mono(11.0))
                        .color(tokens.text_primary),
                );
                let slider_w = (ui.available_width() - 320.0).max(110.0);
                let sr = ui.add_sized(
                    vec2(slider_w, 16.0),
                    egui::Slider::new(&mut pos, 0.0..=max_d).show_value(false),
                );
                if sr.drag_stopped() || (sr.changed() && !sr.dragged()) {
                    state.cast_actions.push(CastUiAction::Seek(pos));
                }
                ui.label(
                    RichText::new(fmt_hms(snap.duration_secs))
                        .font(font_mono(11.0))
                        .color(tokens.text_secondary),
                );

                if snap.audio_tracks.len() > 1 {
                    let cur_a = snap
                        .audio_tracks
                        .get(snap.selected_audio)
                        .map(|t| format!("A: {}", t.language))
                        .unwrap_or_else(|| "Audio".into());
                    if small_pill_button(ui, &cur_a, false, tokens).clicked() {
                        let next = (snap.selected_audio + 1) % snap.audio_tracks.len();
                        state.cast_actions.push(CastUiAction::SelectAudio(next));
                    }
                }
                if !snap.subtitle_tracks.is_empty() {
                    let cur_s = snap
                        .selected_subtitle
                        .and_then(|i| snap.subtitle_tracks.get(i))
                        .map(|t| format!("S: {}", t.language))
                        .unwrap_or_else(|| "Sub: Off".into());
                    if small_pill_button(ui, &cur_s, snap.selected_subtitle.is_some(), tokens).clicked() {
                        let next = match snap.selected_subtitle {
                            None => Some(0),
                            Some(i) if i + 1 < snap.subtitle_tracks.len() => Some(i + 1),
                            Some(_) => None,
                        };
                        state.cast_actions.push(CastUiAction::SelectSubtitle(next));
                    }
                }

                if small_pill_button(ui, if snap.muted { "Unmute" } else { "Mute" }, snap.muted, tokens).clicked() {
                    state.cast_actions.push(CastUiAction::ToggleMute);
                }
                let mut vol = snap.volume.clamp(0.0, 100.0);
                if ui
                    .add_sized(
                        vec2(72.0, 16.0),
                        egui::Slider::new(&mut vol, 0.0..=100.0).show_value(false),
                    )
                    .changed()
                {
                    state.cast_actions.push(CastUiAction::SetVolume(vol));
                }
            });
        });
}

fn protocol_cycle_button(ui: &mut Ui, label: &str, tokens: &ShellTokens) -> egui::Response {
    let font = font_outfit_medium(12.0);
    let size = vec2(110.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if resp.hovered() {
        tokens.hover_fill
    } else {
        tokens.control_track
    };
    let border = if resp.hovered() {
        tokens.divider_strong
    } else {
        tokens.card_border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        pos2(rect.left() + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        tokens.text_primary,
    );
    let chev_r = Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(11.0, 11.0));
    draw_cnx_icon(
        ui.painter(),
        chev_r,
        CnxIcon::ChevronDown,
        tokens.text_secondary,
        1.5,
    );
    resp
}

fn accent_cta_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    height: f32,
    enabled: bool,
    tokens: &ShellTokens,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if !enabled {
        tokens.control_track
    } else if resp.hovered() {
        tokens.accent_hover
    } else {
        tokens.accent
    };
    let fg = if enabled {
        contrast_on_accent(tokens.accent)
    } else {
        tokens.text_tertiary
    };
    let stroke = if enabled {
        Stroke::NONE
    } else {
        Stroke::new(1.0, tokens.card_border)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        bg,
        stroke,
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font_outfit_semibold(12.5),
        fg,
    );
    resp
}

fn small_pill_button(ui: &mut Ui, label: &str, primary: bool, tokens: &ShellTokens) -> egui::Response {
    let font = font_outfit_medium(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let size = vec2(galley.size().x + 18.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let bg = if primary {
        if resp.hovered() {
            tokens.accent_hover
        } else {
            tokens.accent
        }
    } else if resp.hovered() {
        tokens.hover_fill
    } else {
        tokens.control_track
    };
    let fg = if primary {
        contrast_on_accent(tokens.accent)
    } else {
        tokens.text_primary
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        Stroke::new(1.0, if primary { tokens.accent } else { tokens.card_border }),
        StrokeKind::Inside,
    );
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

fn badge_chip(ui: &mut Ui, label: &str, tokens: &ShellTokens) {
    let font = font_outfit_medium(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.accent);
    let (r, _) = ui.allocate_exact_size(vec2(galley.size().x + 12.0, 19.0), Sense::hover());
    ui.painter().rect_filled(
        r,
        CornerRadius::same(6),
        tokens.accent.gamma_multiply(0.18),
    );
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, label, font, tokens.accent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use valor_cast::CastProtocol;

    #[test]
    fn headless_cast_picker_modal_renders_empty_populated_and_expanded() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.cast_modal_open = true;
        state.cast_target_path = Some(PathBuf::from("F:/Shows/Trinity.S01E07.2160p.mkv"));
        let tokens = ShellTokens::from_accent_and_mode("orchid", "dark", false);

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let r = ui.ctx().content_rect();
            render_cast_picker_modal(ui, r, &mut state, &tokens);
        });
        out.textures_delta.clear();

        state.cast_options_expanded = true;
        state.cast_devices = vec![valor_cast::manual_device(
            "192.168.1.50",
            Some("Living Room TV"),
            CastProtocol::Chromecast,
        )];
        let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
            let r = ui.ctx().content_rect();
            render_cast_picker_modal(ui, r, &mut state, &tokens);
        });
        out2.textures_delta.clear();
    }
}

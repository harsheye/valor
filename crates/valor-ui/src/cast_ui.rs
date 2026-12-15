use crate::{
    cnx_kit::{draw_cnx_icon, CnxIcon},
    cnx_theme::{font_mono, font_outfit_medium, font_outfit_regular, font_outfit_semibold},
    shell_state::ShellState,
    shell_tokens::ShellTokens,
    ui_helpers::{modal_checkbox_pill, modal_close_button, paint_modal_card},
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
    ChooseVideo {
        device_id: String,
    },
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
    let cinema = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let themed = cinema.then(|| netflix_cast::palette(tokens));
    let tokens = themed.as_ref().unwrap_or(tokens);
    let pending = !matches!(state.cast_snapshot.stage,
        CastPrepStage::Idle | CastPrepStage::Playing | CastPrepStage::Paused | CastPrepStage::Error);
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.cast_modal_open = false;
        if pending {state.cast_actions.push(CastUiAction::Disconnect);}
        return;
    }

    let filters: &[(&str, Option<CastProtocol>)] = &[
        ("Nearby", None),
        ("Chromecast", Some(CastProtocol::Chromecast)),
        ("DLNA", Some(CastProtocol::Dlna)),
        ("Roku", Some(CastProtocol::Roku)),
        ("AirPlay", Some(CastProtocol::AirPlay)),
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

    let is_casting = matches!(state.cast_snapshot.stage, CastPrepStage::Playing | CastPrepStage::Paused)
        && state.cast_snapshot.device.is_some();
    let preparing = pending;
    let modal_w = (window_rect.width() - 48.).clamp(300., 680.);
    let list_h = if filtered_devices.is_empty() {
        if cinema && modal_w >= 513. {112.} else {152.}
    } else {
        (filtered_devices.len() as f32 * 73. - 8.).min(250.)
    };

    let error_h = if state.cast_snapshot.error.is_some() {
        52.0
    } else {
        0.0
    };
    let options_h = if state.cast_options_expanded {
        248.0
    } else {
        0.0
    };
    let base_h = {
        let spacing = ui.spacing().item_spacing.y;
        48. + 56.
            + 14.
            + 38.
            + 10.
            + 12.
            + 44.
            + 3. * spacing
        + if is_casting || preparing { 38. + spacing } else { 0. }
    };
    let desired_h = base_h + error_h + list_h + options_h;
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
            let scrim_alpha = (176. * open_t) as u8;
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
            if !cinema { paint_modal_card(ui, modal_rect, 20, tokens); }

            // Accent wash along the top edge of the card (dark mode only).
            netflix_cast::surface(ui, modal_rect, tokens, cinema);

            let inner = modal_rect.shrink(24.0);
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            body.set_clip_rect(inner);
            let mut content = |mut cui: &mut Ui| {
            // Keep custom-painted controls inside the scrolling viewport.
                let clipped = cui.new_child(egui::UiBuilder::new().max_rect(cui.max_rect()));
                let ui = &clipped;
                netflix_cast::header(&mut cui, state, tokens, is_casting);
                if preparing {
                cui.allocate_ui_with_layout(vec2(cui.available_width(), 38.), Layout::left_to_right(Align::Center), |ui| {
                        let stage = match state.cast_snapshot.stage {
                            CastPrepStage::Transcoding => "Preparing video",
                            CastPrepStage::Probing => "Reading media",
                            CastPrepStage::Buffering => "Waiting for playback confirmation",
                            _ => "Checking device access",
                        };
                    let device = state.cast_snapshot.device.as_ref()
                        .map(|d| d.name.as_str()).unwrap_or("Device");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("Cancel").strong().color(tokens.text_primary))
                            .fill(tokens.control_track).stroke(Stroke::new(1., tokens.divider_strong))
                            .corner_radius(8).min_size(vec2(84., 32.))).clicked() {
                            state.cast_actions.push(CastUiAction::Disconnect);
                        }
                        ui.allocate_ui_with_layout(ui.available_size(), Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Spinner::new().size(16.).color(tokens.accent));
                            ui.add(egui::Label::new(RichText::new(format!("{stage} · {device}"))
                                .font(font_outfit_semibold(13.)).color(tokens.text_primary)).truncate());
                        });
                    });
                    });
                }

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
                let color = if cinema {tokens.text_primary} else {tokens.accent};
                let line = layout_single_line_ellipsis(ui.ctx(), &strip, font_outfit_semibold(11.), color, strip_r.width()-24.);
                ui.painter().galley(pos2(strip_r.left()+12.,strip_r.center().y-line.size().y*0.5),line,color);
            }

            cui.add_space(14.0);

            // Filter rail: sliding accent indicator + per-protocol device counts.
            let (track_r, _) = cui.allocate_exact_size(vec2(cui.available_width(), 38.0), Sense::hover());
            if cinema {
                ui.painter().hline(track_r.x_range(),track_r.bottom()-1.,Stroke::new(1.,tokens.divider));
            } else {ui.painter().rect(
                track_r,
                CornerRadius::same(12),
                tokens.field_fill,
                Stroke::new(1.0, tokens.card_border),
                StrokeKind::Inside,
            );
            }
            let pad = 4.0_f32;
            let gap = 4.0_f32;
            let seg_h = track_r.height() - pad * 2.0;
            let seg_w = (track_r.width() - pad * 2.0 - gap * (filters.len() as f32 - 1.0))
                / filters.len() as f32;
            let sel = state.cast_filter_proto.min(filters.len().saturating_sub(1));
            // Same arke glide easing as the library tabs (0.18s quintic
            // ease-out); reduce-motion snaps instantly.
            let anim_x = if state.settings_reduce_motion {
                track_r.left() + pad + sel as f32 * (seg_w + gap)
            } else {
                ui.ctx().animate_value_with_time(
                    cui.make_persistent_id("cast_proto_seg_x"),
                    track_r.left() + pad + sel as f32 * (seg_w + gap),
                    0.18,
                )
            };
            let ind_r = Rect::from_min_size(pos2(anim_x, track_r.top() + pad), vec2(seg_w, seg_h));
            if cinema {
                let line=Rect::from_center_size(pos2(ind_r.center().x,track_r.bottom()-1.),vec2(seg_w*0.72,3.));
                ui.painter().rect_filled(line,2,tokens.accent);
            } else {ui.painter().rect_filled(ind_r, CornerRadius::same(9), tokens.accent);}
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
                let fg = if cinema && active {Color32::WHITE} else if active {
                    contrast_on_accent(tokens.accent)
                } else if resp.hovered() {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                };
                let count = filter_counts.get(idx).copied().unwrap_or(0);
                let txt = if seg_w < 78. && *lbl == "Chromecast" {
                    "Cast".to_owned()
                } else if (count == 0 || seg_w < 103.) {
                    lbl.to_string()
                } else {
                    format!("{lbl} · {count}")
                };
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

            let max_list_h = list_h;
            if filtered_devices.is_empty() {

                if cinema {netflix_cast::empty(cui,state,tokens,max_list_h);}
                else {netflix_cast::discovery(&mut cui, state, tokens, max_list_h);}

            } else {
                egui::ScrollArea::vertical()
                    .id_salt("valor_cast_dev_list")
                    .max_height(max_list_h)
                    .auto_shrink([false, true])
                    .show(&mut cui, |ui| {
                        let row_w = ui.available_width();
                        for (idx, dev) in filtered_devices.iter().enumerate() {
                        let is_connected = is_casting && active_dev_id.as_deref() == Some(dev.id.as_str());
                        let (row_r, row_resp) = ui.allocate_exact_size(vec2(row_w, 62.), Sense::click());
                        let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);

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
                            if cinema {
                                let center=pos2(inner_r.left()+20.,inner_r.center().y);
                                ui.painter().circle_filled(center,20.,if is_connected {tokens.accent} else {tokens.control_track});
                                draw_cnx_icon(ui.painter(),Rect::from_center_size(center,vec2(21.,21.)),
                                    if dev.protocol==CastProtocol::AirPlay {CnxIcon::AirPlay} else {CnxIcon::Cast},Color32::WHITE,1.7);
                                let x=center.x+33.;
                                let width=(inner_r.right()-x-if preparing {0.} else {120.}).max(28.);
                                let detail=if is_connected {format!("{}  ·  Connected",dev.protocol.label())} else {
                                    format!("{}  ·  {}",dev.protocol.label(),dev.ip)
                                };
                                for (text,y,font,color) in [(&dev.name,center.y-19.,font_outfit_semibold(15.),Color32::WHITE),
                                    (&detail,center.y+3.,font_outfit_regular(12.),tokens.text_secondary)] {
                                    let line=layout_single_line_ellipsis(ui.ctx(),text,font,color,width);
                                    ui.painter().galley(pos2(x,y),line,color);
                                }
                            } else {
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
                                    if dev.protocol == CastProtocol::AirPlay { CnxIcon::AirPlay } else { CnxIcon::Cast },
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
                                ui.set_width((inner_r.width()-192.).max(76.));
                                ui.set_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(inner_r.min, pos2(inner_r.right()-118.,inner_r.bottom()))));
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
                                    let sub = if dev.port > 0 {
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

                            });
                            }
                            let switch = is_casting && state.cast_target_path.is_none();
                let label = if is_connected { "Disconnect" } else if switch { "Switch" }
                                else if target_path.is_some() { "Cast here" } else { "Choose video" };
                            let btn = Rect::from_center_size(pos2(inner_r.right()-55.,inner_r.center().y),vec2(110.,32.));
                if !preparing {
                    ui.painter().rect_filled(btn,if cinema {16} else {8},if cinema && is_connected {tokens.control_track} else {tokens.accent});
                    ui.painter().text(btn.center(),Align2::CENTER_CENTER,label,font_outfit_semibold(13.),if cinema {Color32::WHITE} else {tokens.window_bg});
                }
                            if row_resp.clicked() && !preparing {
                                let device_id = dev.id.clone();
                                state.cast_actions.push(if is_connected {CastUiAction::Disconnect}
                                    else if switch {CastUiAction::SwitchDevice{device_id}}
                                    else if let Some(path) = target_path.clone() {CastUiAction::StartCast{device_id,path,start_secs}}
                                    else {CastUiAction::ChooseVideo{device_id}});
                            }

                            if idx + 1 < filtered_devices.len() {
                                ui.add_space(8.0);
                            }
                        }
                    });
            }

            cui.add_space(12.);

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
                "Playback options",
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
                                    ("software", "CPU (x264)"),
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
            };
            egui::ScrollArea::vertical().id_salt("cast_body")
                .auto_shrink([false,false]).show(&mut body,content);

        });
    if pending && !state.cast_modal_open {
        state.cast_actions.push(CastUiAction::Disconnect);
    }
    if !state.cast_actions.is_empty() { ui.ctx().request_repaint(); }
}

#[path = "netflix_cast.rs"]
mod netflix_cast;

pub fn render_active_cast_bar(
    ui: &mut Ui,
    container_rect: Rect,
    state: &mut ShellState,
    tokens: &ShellTokens,
) {
    let snap = &state.cast_snapshot;
    if snap.stage == CastPrepStage::Idle || state.cast_modal_open {
        return;
    }

    let themed = state.settings.skin_id.eq_ignore_ascii_case("netflix").then(|| netflix_cast::palette(tokens));
    let tokens = themed.as_ref().unwrap_or(tokens);
    let active = matches!(snap.stage, CastPrepStage::Playing | CastPrepStage::Paused);
    let failed = snap.stage == CastPrepStage::Error;
    let airplay = snap
        .device
        .as_ref()
        .is_some_and(|d| d.protocol == CastProtocol::AirPlay);
    // Pending and denied requests belong in the picker, never the playback bar.
    if airplay && !active { return; }
    let web = snap
        .device
        .as_ref()
        .is_some_and(|d| d.protocol == CastProtocol::WebReceiver);
    let width = (container_rect.width() - 32.).min(960.);
    let r = Rect::from_center_size(
        pos2(container_rect.center().x, container_rect.bottom() - 48.),
        vec2(width, 72.),
    );
    egui::Area::new(Id::unique("valor_active_cast_bar"))
        .order(Order::Foreground)
        .movable(false)
        .fixed_pos(r.min)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(r.size());
            let p = ui.painter().clone();
            p.rect(
                r,
                16,
                tokens.card_fill,
                Stroke::new(1., tokens.divider_strong),
                StrokeKind::Inside,
            );
            let cy = r.center().y;
            let accent = if failed {
                tokens.danger_text
            } else {
                tokens.accent
            };
            let left = pos2(r.left() + 36., cy);
            let hit = Rect::from_center_size(left, vec2(42., 42.));
            if active {
                let resp = ui
                    .interact(hit, ui.id().with("cast_transport"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.circle_filled(
                    left,
                    20.,
                    if resp.hovered() {
                        tokens.accent_hover
                    } else {
                        accent
                    },
                );
                draw_cnx_icon(
                    &p,
                    hit.shrink(11.),
                    if snap.stage == CastPrepStage::Paused {
                        CnxIcon::PlayFilled
                    } else {
                        CnxIcon::PauseFilled
                    },
                    contrast_on_accent(accent),
                    1.8,
                );
                if resp.clicked() {
                    state.cast_actions.push(CastUiAction::TogglePlayPause);
                }
            } else if failed {
                draw_cnx_icon(&p, hit.shrink(9.), CnxIcon::Cast, accent, 2.);
            } else {
                ui.put(hit.shrink(10.), egui::Spinner::new().color(accent));
            }
            let right = Rect::from_min_max(
                pos2(r.right() - 222., cy - 18.),
                pos2(r.right() - 14., cy + 18.),
            );
            let timed = active
                && snap.duration_secs.is_finite()
                && snap.duration_secs > 0.
                && width >= 680.;
            let timeline = if timed { (width * 0.33).min(330.) } else { 0. };
            let x = r.left() + 70.;
            let text_w = (right.left() - x - timeline - 14.).max(1.);
            let device = snap
                .device
                .as_ref()
                .map(|d| d.name.as_str())
                .unwrap_or("Receiver");
            let status = match snap.stage {
                CastPrepStage::Error => "Cast failed",
                CastPrepStage::Probing => "Reading media",
                CastPrepStage::Transcoding => "Preparing video",
                CastPrepStage::Paused => "Paused",
                CastPrepStage::Playing if airplay => "AirPlay",
                CastPrepStage::Playing => "Casting",
                _ if airplay => "Waiting for AirPlay",
                _ => "Connecting",
            };
            let title = if failed {
                snap.error
                    .as_deref()
                    .unwrap_or("Playback failed")
                    .to_string()
            } else if web {
                snap.receiver_url.clone().unwrap_or_default()
            } else {
                snap.media_title.replace(['.', '_'], " ")
            };
            let subtitle = if web && !failed {
                format!("Open in browser · {}", snap.media_title)
            } else {
                format!("{status}  ·  {device}")
            };
            for (s, y, font, color) in [
                (
                    &title,
                    cy - 21.,
                    font_outfit_semibold(15.),
                    tokens.text_primary,
                ),
                (&subtitle, cy + 3., font_outfit_regular(12.), accent),
            ] {
                let line = layout_single_line_ellipsis(ui.ctx(), s, font, color, text_w);
                p.galley(pos2(x, y), line, color);
            }
            if timed {
                let start = right.left() - timeline;
                let mut pos = snap.position_secs.clamp(0., snap.duration_secs);
                p.text(
                    pos2(start, cy - 11.),
                    Align2::LEFT_CENTER,
                    fmt_hms(pos),
                    font_mono(11.),
                    tokens.text_secondary,
                );
                p.text(
                    pos2(right.left() - 16., cy - 11.),
                    Align2::RIGHT_CENTER,
                    fmt_hms(snap.duration_secs),
                    font_mono(11.),
                    tokens.text_secondary,
                );
                let track = Rect::from_min_size(pos2(start, cy + 9.), vec2(timeline - 16., 4.));
                let resp = ui
                    .interact(
                        track.expand2(vec2(0., 8.)),
                        ui.id().with("cast_seek"),
                        Sense::click_and_drag(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() || resp.dragged() || resp.drag_stopped() {
                    if let Some(pt) = resp.interact_pointer_pos() {
                        pos = ((pt.x - track.left()) / track.width()).clamp(0., 1.) as f64
                            * snap.duration_secs;
                        if !resp.dragged() {
                            state.cast_actions.push(CastUiAction::Seek(pos));
                        }
                    }
                }
                p.rect_filled(track, 2, tokens.divider_strong);
                let fill = track.width() * (pos / snap.duration_secs) as f32;
                p.rect_filled(Rect::from_min_size(track.min, vec2(fill, 4.)), 2, accent);
                if resp.hovered() || resp.dragged() {
                    p.circle_filled(pos2(track.left() + fill, track.center().y), 5., accent);
                }
            }
            let mut buttons = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            buttons.spacing_mut().item_spacing.x = 6.;
            if buttons
                .add(
                    egui::Button::new(if active || failed {
                        "Disconnect"
                    } else {
                        "Cancel"
                    })
                    .corner_radius(9)
                    .min_size(vec2(82., 32.)),
                )
                .clicked()
            {
                state.cast_actions.push(CastUiAction::Disconnect);
                ui.ctx().request_repaint();
            }
            buttons.menu_button("•••", |ui| {
                ui.set_width(220.);
                if ui.button("Switch device / Options").clicked() {
                    state.cast_target_path = None;
                    state.cast_modal_open = true;
                    ui.close();
                }
                if active {
                    if ui.button("Continue here").clicked() {
                        state.cast_actions.push(CastUiAction::ContinueHere);
                        ui.close();
                    }
                    if ui
                        .button(if snap.loop_enabled {
                            "Disable loop"
                        } else {
                            "Enable loop"
                        })
                        .clicked()
                    {
                        state.cast_actions.push(CastUiAction::ToggleLoop);
                    }
                    ui.separator();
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
                        if small_pill_button(ui, &cur_s, snap.selected_subtitle.is_some(), tokens)
                            .clicked()
                        {
                            let next = match snap.selected_subtitle {
                                None => Some(0),
                                Some(i) if i + 1 < snap.subtitle_tracks.len() => Some(i + 1),
                                Some(_) => None,
                            };
                            state.cast_actions.push(CastUiAction::SelectSubtitle(next));
                        }
                    }

                    if small_pill_button(
                        ui,
                        if snap.muted { "Unmute" } else { "Mute" },
                        snap.muted,
                        tokens,
                    )
                    .clicked()
                    {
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
                }
                if let Some(n) = &snap.notice {
                    ui.label(n);
                }
                if let Some(e) = &snap.error {
                    ui.label(e);
                }
            });
            if web {
                if let Some(url) = &snap.receiver_url {
                    if buttons.button("Copy link").clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                }
            } else {
                let icon = if airplay {
                    CnxIcon::AirPlay
                } else {
                    CnxIcon::Cast
                };
                let (ir, resp) = buttons.allocate_exact_size(vec2(32., 32.), Sense::click());
                draw_cnx_icon(&p, ir.shrink(6.), icon, tokens.text_secondary, 1.7);
                if resp.clicked() {
                    state.cast_target_path = None;
                    state.cast_modal_open = true;
                }
            }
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
    let chev_r =
        Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(11.0, 11.0));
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
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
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
    ui.painter()
        .rect(rect, CornerRadius::same(10), bg, stroke, StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font_outfit_semibold(12.5),
        fg,
    );
    resp
}

fn small_pill_button(
    ui: &mut Ui,
    label: &str,
    primary: bool,
    tokens: &ShellTokens,
) -> egui::Response {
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
        Stroke::new(
            1.0,
            if primary {
                tokens.accent
            } else {
                tokens.card_border
            },
        ),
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
    ui.painter()
        .rect_filled(r, CornerRadius::same(6), tokens.accent.gamma_multiply(0.18));
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        tokens.accent,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use valor_cast::CastProtocol;

    #[test]
    fn airplay_click_chooses_media_in_both_skins() {
        for skin in ["netflix", "amber-dark"] {
          for preparing in [false,true] {
            let ctx = egui::Context::default();
            crate::cnx_theme::install_cnx_fonts(&ctx);
            let mut state = ShellState::new();
            state.settings.skin_id = skin.into();
            state.cast_modal_open = true;
            state.cast_filter_proto = 4;
            state.cast_devices = vec![valor_cast::manual_device(
                "192.0.2.1",
                Some("Test Mac"),
                CastProtocol::AirPlay,
            )];
            let tokens = ShellTokens::from_skin_id(skin);
            if preparing {
                state.cast_snapshot.device = Some(state.cast_devices[0].clone());
                state.cast_snapshot.stage = CastPrepStage::Transcoding;
            }
            let mut pos = egui::Pos2::ZERO;
            for frame in 0..6 {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1024., 768.))),
                    time: Some(frame as f64 * 0.3),
                    ..Default::default()
                };
                if frame >= 3 {
                    input.events.push(egui::Event::PointerMoved(pos));
                    if frame >= 4 {
                        input.events.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: frame == 4,
                            modifiers: Default::default(),
                        });
                    }
                }
                let mut out = ctx.run_ui(input, |ui| {
                    render_cast_picker_modal(ui, ui.ctx().content_rect(), &mut state, &tokens);
                });
                out.textures_delta.clear();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        if t.galley.text() == if preparing {"Cancel"} else {"Choose video"} {
                            pos = t.pos + t.galley.size() * 0.5;
                        }
                    }
                }
            }
            if preparing {
                assert_eq!(state.cast_actions.last(),Some(&CastUiAction::Disconnect));
                continue;
            }
            assert!(
                matches!(state.cast_actions.last(), Some(CastUiAction::ChooseVideo{device_id}) if device_id == &state.cast_devices[0].id),
                "{skin} {pos:?}"
            );
          }
        }
    }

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

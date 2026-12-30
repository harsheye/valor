use crate::{
    cnx_kit::{draw_cnx_icon, CnxIcon},
    cnx_theme::{font_mono, font_outfit_medium, font_outfit_regular, font_outfit_semibold},
    shell_state::ShellState,
    shell_tokens::ShellTokens,
    ui_helpers::paint_modal_card,
    ui_kit::{contrast_on_accent, layout_single_line_ellipsis},
};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Order, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui,
};
use std::path::PathBuf;
mod file_share;
pub use file_share::FileShare;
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

fn display_title(stem: &str) -> String {
    let mut title = stem.trim();
    while let Some((_, rest)) = title.strip_prefix('[').and_then(|s| s.split_once(']')) {
        if rest.trim().is_empty() {
            break;
        }
        title = rest.trim();
    }
    let clean = title.replace(['.', '_'], " ");
    let mut words = vec![];
    for word in clean.split_whitespace() {
        if matches!(
            word.to_ascii_lowercase().as_str(),
            "720p" | "1080p" | "2160p" | "480p" | "web-dl" | "bluray" | "webrip"
        ) && !words.is_empty()
        {
            break;
        }
        words.push(word);
        let bytes = word.as_bytes();
        if bytes.len() >= 6
            && matches!(bytes[0], b's' | b'S')
            && matches!(bytes[3], b'e' | b'E')
            && bytes[1..3]
                .iter()
                .chain(&bytes[4..])
                .all(u8::is_ascii_digit)
        {
            break;
        }
    }
    words.join(" ")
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

pub fn begin_player_cast(ctx: &egui::Context, state: &mut ShellState) {
    if state.cast_modal_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        state.cast_modal_open = false;
        if !matches!(state.cast_snapshot.stage, CastPrepStage::Idle | CastPrepStage::Playing | CastPrepStage::Paused | CastPrepStage::Error) {
            state.cast_actions.push(CastUiAction::Disconnect);
        }
    }
    let duration = if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        if state.settings.prefers_reduced_motion { 0. } else { 0.14 }
    } else { 0.26 };
    let t = ctx.animate_bool_with_time(Id::unique("player_cast_motion"), state.cast_modal_open, duration);
    ctx.data_mut(|d| d.insert_temp(Id::unique("player_cast_progress"), t * t * (3. - 2. * t)));
}

pub(crate) fn player_cast_progress(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp(Id::unique("player_cast_progress"))).unwrap_or_default()
}

pub(crate) fn cast_toggle(ui: &Ui, rect: Rect, size: f32, t: f32) -> Rect {
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique("player_cast_origin"), rect.center()));
    let squash = 4. * t * (1. - t);
    Rect::from_center_size(rect.center(), size * vec2(1. + 0.12 * squash, 1. - 0.42 * squash))
}

// Arm hover dismissal on the trigger frame, before the panel starts animating.
pub(crate) fn track_cast_hover(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("cinema_cast_hover"), None::<f64>));
}

pub fn render_player_cast(ui: &mut Ui, bounds: Rect, state: &mut ShellState, tokens: &ShellTokens) {
    let t = player_cast_progress(ui.ctx());
    if t > 0. {
        render_picker(ui, bounds, state, tokens, Some(t));
    }
}

pub fn render_cast_picker_modal(
    ui: &mut Ui,
    window_rect: Rect,
    state: &mut ShellState,
    tokens: &ShellTokens,
) {
    if state.cast_modal_open {
        render_picker(ui, window_rect, state, tokens, None);
    }
}

fn render_picker(ui: &mut Ui, window_rect: Rect, state: &mut ShellState, tokens: &ShellTokens, motion: Option<f32>) {
    let was_open = state.cast_modal_open;
    let cinema = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let panel = (cinema && motion.is_some()).then(|| crate::skins::cinema::panel_tokens(window_rect, tokens));
    let themed = (cinema && panel.is_none()).then(|| netflix_cast::palette(tokens));
    let tokens = themed.as_ref().unwrap_or(tokens);
    let pending = !matches!(state.cast_snapshot.stage,
        CastPrepStage::Idle | CastPrepStage::Playing | CastPrepStage::Paused | CastPrepStage::Error);
    if motion.is_none() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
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
    let anchor = ui.ctx().data(|d| d.get_temp::<egui::Pos2>(Id::unique("player_cast_origin")))
        .unwrap_or(window_rect.right_top() + vec2(-36., 36.));
    let inset = vec2(-26., 26.);
    let modal_w = if let Some(tk) = panel {
        tk.tracks_w.clamp(516., 760.).min((window_rect.width() - 32.).max(1.))
    } else if motion.is_some() {
        (anchor.x - inset.x - window_rect.left() - 8.).clamp(300., 680.)
    } else {
        (window_rect.width() - 48.).clamp(300., 680.)
    };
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
        if panel.is_some() { 244. } else if modal_w < 528. { 480. } else { 278. }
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
        + if preparing { 38. + spacing } else { 0. }
    };
    let show_share = motion.is_some() && state.file_share.available;
    let desired_h = base_h + error_h + list_h + options_h + if show_share { 64. } else { 0. };
    let modal_h = desired_h.min((window_rect.height() - 32.).max(120.));
    let modal_rect = Rect::from_center_size(window_rect.center(), vec2(modal_w, modal_h));

    let open_t = motion.unwrap_or_else(|| ui.ctx().animate_bool_with_time(Id::unique("valor_cast_picker_open"), true, 0.18));
    let modal_rect = if let Some(tk) = panel {
        let top = window_rect.top() + tk.top_back_top + tk.top_back_glyph + tk.px(16.);
        let right = window_rect.right() - 16.;
        let size = vec2(modal_w, modal_h.min((window_rect.bottom() - top - 12.).max(1.)));
        let rect = Rect::from_min_size(pos2(right - modal_w, top), size);
        crate::skins::cinema::panels::panel_rect_with_anim(rect, open_t, &tk)
    } else if motion.is_some() {
        // Keep the close button over the original Cast button as the list grows.
        let corner = anchor - inset;
        let left = (corner.x - modal_w).max(window_rect.left() + 8.);
        let top = corner.y.max(window_rect.top() + 8.);
        Rect::from_min_size(pos2(left, top), vec2(modal_w.min(window_rect.right() - left - 8.),
            modal_h.min((window_rect.bottom() - top - 8.).max(120.))))
    } else {
        modal_rect.translate(vec2(0., (1. - open_t) * 10.))
    };
    let modal_h = modal_rect.height();
    let area_id = Id::unique(("valor_cast_picker_modal", motion.is_some()));
    egui::Area::new(area_id)
        .order(Order::Foreground)
        .fixed_pos(window_rect.min)
        .fade_in(motion.is_none())
        .show(ui.ctx(), |ui| {
            let backdrop = ui.allocate_rect(window_rect, Sense::click());
            if motion.is_none() {
                ui.painter().rect_filled(window_rect, CornerRadius::ZERO, Color32::from_black_alpha((176. * open_t) as u8));
            }
            if backdrop.clicked() {
                let inside = backdrop
                    .interact_pointer_pos()
                    .is_some_and(|p| modal_rect.contains(p));
                if !inside {
                    state.cast_modal_open = false;
                    if motion.is_none() { return; }
                }
            }

            if motion.is_some() && open_t < 1. {
                ui.disable();
                ui.set_opacity((open_t * 2.).min(1.));
            }
            ui.allocate_rect(modal_rect, Sense::click());
            if !cinema { paint_modal_card(ui, modal_rect, 20, tokens); }

            // Accent wash along the top edge of the card (dark mode only).
            if let Some(tk) = panel {
                ui.painter().rect_filled(modal_rect, tk.panel_radius, tk.panel_bg);
                crate::skins::cinema::panels::apply_dark_scrollbar_style(ui, &tk);
            } else {
                netflix_cast::surface(ui, modal_rect, tokens, cinema);
            }

            let inner = modal_rect.shrink(if modal_h < desired_h { 14. } else { 24. });
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            body.set_clip_rect(inner);
            if let Some(tk) = panel {
                netflix_cast::player_header(&mut body, state, &tk, is_casting);
            } else {
                netflix_cast::header(&mut body, state, tokens, is_casting, motion.is_some());
            }
            let scroll_key = ("cast_body",state.cast_filter_proto,state.cast_options_expanded);
            let content = |cui: &mut Ui| {
            // Keep custom-painted controls inside the scrolling viewport.
                let clipped = cui.new_child(egui::UiBuilder::new().max_rect(cui.max_rect()));
                let ui = &clipped;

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
                } else if count == 0 || seg_w < 103. {
                    lbl.to_string()
                } else {
                    format!("{lbl} · {count}")
                };
                ui.painter().text(
                    seg_r.center(),
                    Align2::CENTER_CENTER,
                    txt,
                    if panel.is_some() {
                        egui::FontId::proportional((seg_w / 6.).clamp(11., 16.))
                    } else if active {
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
                    .show(cui, |ui| {
                        ui.label(
                            RichText::new(err)
                                .font(font_outfit_regular(12.0))
                                .color(tokens.danger_text),
                        );
                    });
                cui.add_space(8.0);
            }

            if show_share {
                state.file_share.controls(cui, tokens, cinema);
                cui.add_space(8.);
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

                if let Some(tk) = panel {
                    let (r, _) = cui.allocate_exact_size(vec2(cui.available_width(), max_list_h), Sense::hover());
                    let message = if state.cast_snapshot.scanning { "Looking for screens…" }
                        else if state.cast_devices.is_empty() { "No screens found" }
                        else { "No matching devices" };
                    cui.painter().text(r.center(), Align2::CENTER_CENTER, message,
                        egui::FontId::proportional(18.), tk.text_secondary);
                } else if cinema {netflix_cast::empty(cui,state,tokens,max_list_h);}
                else {netflix_cast::discovery(cui, state, tokens, max_list_h);}

            } else {
                cui.scope(|ui| {
                        let row_w = ui.available_width();
                        for (idx, dev) in filtered_devices.iter().enumerate() {
                        let is_connected = is_casting && active_dev_id.as_deref() == Some(dev.id.as_str());
                        let (row_r, row_resp) = ui.allocate_exact_size(vec2(row_w, 62.), Sense::click());
                        let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);

                        let inner_r = row_r.shrink2(vec2(14.0, 10.0));
                        if let Some(tk) = panel {
                            netflix_cast::player_device(ui, &row_resp, dev, is_connected, &tk);
                        } else {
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
                        }
                        let switch = is_casting && state.cast_target_path.is_none();
                        let label = if is_connected { "Disconnect" } else if switch { "Switch" }
                            else if target_path.is_some() { "Cast here" } else { "Choose video" };
                        if panel.is_some() {
                            row_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button,
                                !preparing, format!("{label} · {}", dev.name)));
                        } else if !preparing {
                            let btn = Rect::from_center_size(inner_r.right_center() - vec2(55., 0.), vec2(110., 32.));
                            ui.painter().rect_filled(btn, if cinema {16} else {8},
                                if cinema && is_connected {tokens.control_track} else {tokens.accent});
                            ui.painter().text(btn.center(), Align2::CENTER_CENTER, label,
                                font_outfit_semibold(13.), if cinema {Color32::WHITE} else {tokens.window_bg});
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
            if let Some(tk) = panel {
                if tog_resp.hovered() {
                    ui.painter().rect_filled(tog_r, tk.panel_radius, tk.hover_bg);
                }
                ui.painter().hline(tog_r.x_range(), tog_r.top(), Stroke::new(1., tk.divider));
                ui.painter().text(tog_r.left_center() + vec2(10., 0.), Align2::LEFT_CENTER,
                    "Playback options", egui::FontId::proportional(17.), tk.text_primary);
            } else {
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

            }
            let res_summary = match state.settings.cast.max_height {
                2160 => "4K",
                1080 => "1080p",
                720 => "720p",
                480 => "480p",
                _ => "Original",
            };
            let enc_summary = match state.settings.cast.preferred_encoder.to_ascii_lowercase().as_str() {
                "videotoolbox" | "vt" => "Apple",
                "nvenc" => "NVENC",
                "qsv" => "QSV",
                "amf" => "AMF",
                "mf" => "Win MF",
                "software" => "x264",
                _ => "Auto",
            };
            let summary_txt = format!("{res_summary} · {enc_summary}");
            // Active-preset chip on the right, then the disclosure chevron.
            if let Some(tk) = panel {
                if tog_r.width() > 320. {
                    ui.painter().text(tog_r.right_center() - vec2(32., 0.), Align2::RIGHT_CENTER,
                        summary_txt, egui::FontId::proportional(15.), tk.text_secondary);
                }
            } else if tog_r.width() > 312. {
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
            }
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
                let frame = if panel.is_some() {
                    egui::Frame::new()
                } else {
                    egui::Frame::new().fill(tokens.field_fill)
                        .stroke(Stroke::new(1.0, tokens.card_border))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(16, 14))
                };
                frame
                    .show(cui, |ui| {
                        netflix_cast::options(ui, &mut state.settings.cast, tokens);
                    });
                if state.settings.cast != prev {
                    state.persist_settings();
                    state.cast_actions.push(CastUiAction::SavePrefs);
                }
            }
            };
            let _body = egui::ScrollArea::vertical().id_salt(scroll_key)
                .scroll_bar_visibility(if panel.is_some() {
                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
                } else { egui::scroll_area::ScrollBarVisibility::AlwaysHidden })
                .auto_shrink([false,false]).show(&mut body,content);
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(Id::unique("cast_overflow"), _body.content_size.y - _body.inner_rect.height()));

            if let Some(t) = motion.filter(|_| panel.is_none()) {
                let pivot = modal_rect.right_top() + inset;
                let scale = 0.05 + 0.95 * t;
                let center = anchor.lerp(pivot, t);
                ui.ctx().transform_layer_shapes(ui.layer_id(), egui::emath::TSTransform::new(
                    center.to_vec2() - pivot.to_vec2() * scale, scale));

                // Paint after scaling the card so the toggle stays full size.
                let hit = Rect::from_center_size(center, vec2(36., 36.));
                let close = ui.interact(hit, Id::unique("player_cast_close"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Close Cast");
                let color = tokens.text_primary;
                ui.painter().circle_filled(center, 18., color.gamma_multiply(if close.hovered() { 0.18 } else { 0.08 }));
                let squash = 4. * t * (1. - t);
                let arm = vec2(6.5 + squash, 6.5 - 3. * squash);
                for delta in [arm, vec2(arm.x, -arm.y)] {
                    ui.painter().line_segment([center - delta, center + delta],
                        Stroke::new(2., color.gamma_multiply(t)));
                }
                if close.clicked() { state.cast_modal_open = false; }
            }
        });
    if was_open != state.cast_modal_open { ui.ctx().request_repaint(); }
    if pending && was_open && !state.cast_modal_open {
        state.cast_actions.push(CastUiAction::Disconnect);
    }
    if let Some(tk) = panel {
        let trigger = crate::skins::cinema::utility_rects(window_rect, &tk)[3];
        let bridge = Rect::from_min_max(trigger.min, pos2(trigger.right(), modal_rect.top()));
        let (now, pointer) = ui.input(|i| (i.time, i.pointer.hover_pos()));
        let inside = pointer.is_some_and(|p| {
            modal_rect.expand(tk.px(12.)).contains(p) || bridge.expand(tk.px(6.)).contains(p)
        });
        // Keyboard-opened panels stay open until a pointer enters the panel or trigger.
        let key = Id::unique("cinema_cast_hover");
        if !state.cast_modal_open {
            ui.ctx().data_mut(|d| d.remove::<Option<f64>>(key));
        } else if inside || (state.cast_options_expanded && egui::Popup::is_any_open(ui.ctx())) {
            track_cast_hover(ui.ctx());
        } else if let Some(leave_time) = ui.ctx().data(|d| d.get_temp::<Option<f64>>(key)) {
            let left = leave_time.unwrap_or(now);
            ui.ctx().data_mut(|d| d.insert_temp(key, Some(left)));
            let remaining = 0.065 - (now - left);
            if remaining <= 0. {
                // Moving away hides the picker without cancelling a cast in progress.
                state.cast_modal_open = false;
                ui.ctx().data_mut(|d| d.remove::<Option<f64>>(key));
                ui.ctx().request_repaint();
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(remaining));
            }
        }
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
    if matches!(snap.stage, CastPrepStage::Idle | CastPrepStage::Error) || state.cast_modal_open || state.in_settings() {
        return;
    }

    let themed = state.settings.skin_id.eq_ignore_ascii_case("netflix").then(|| netflix_cast::palette(tokens));
    let tokens = themed.as_ref().unwrap_or(tokens);
    let active = matches!(snap.stage, CastPrepStage::Playing | CastPrepStage::Paused);
    let airplay = snap.device.as_ref().is_some_and(|d| d.protocol == CastProtocol::AirPlay);
    if !active { return; }
    let width = (container_rect.width() - 32.).min(760.);
    let r = Rect::from_center_size(
        pos2(container_rect.center().x, container_rect.bottom() - 44.),
        vec2(width, 64.),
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
            let accent = tokens.accent;
            let left = pos2(r.left() + 36., cy);
            let hit = Rect::from_center_size(left, vec2(42., 42.));
            {
                let resp = ui
                    .interact(hit, ui.scope_id().with("cast_transport"), Sense::click())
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
            }
            let right = Rect::from_min_max(
                pos2(r.right() - 138., cy - 18.),
                pos2(r.right() - 14., cy + 18.),
            );
            let timed = snap.duration_secs.is_finite()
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
            let status = if snap.stage == CastPrepStage::Paused { "Paused" }
                else if airplay { "AirPlay" } else { "Casting" };
            let title = display_title(&snap.media_title);
            let subtitle = format!("{status}  ·  {device}");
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
                        ui.scope_id().with("cast_seek"),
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
            if cast_icon(&mut buttons,CnxIcon::StopSquare,"Stop casting",tokens.danger_text).clicked() {
                state.cast_actions.push(CastUiAction::Disconnect);
                ui.ctx().request_repaint();
            }
            let options = cast_icon(&mut buttons,CnxIcon::Sliders,"Playback controls",tokens.text_primary);
            egui::Popup::menu(&options)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .layout(Layout::top_down(Align::Min))
                .frame(egui::Frame::new().fill(tokens.card_fill).corner_radius(14)
                    .inner_margin(14).stroke(Stroke::new(1.,tokens.card_border)))
                .show(|ui| netflix_cast::controls(ui, snap, &mut state.cast_actions, tokens));
            {
                let icon = if airplay {
                    CnxIcon::AirPlay
                } else {
                    CnxIcon::Cast
                };
                if cast_icon(&mut buttons,icon,"Switch device",tokens.text_primary).clicked() {
                    state.cast_target_path = None;
                    state.cast_modal_open = true;
                }
            }
        });
}

fn cast_icon(ui: &mut Ui, icon: CnxIcon, label: &str, tint: Color32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(34., 34.), Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(r.center(), 17., Color32::from_white_alpha(24));
    }
    let shrink = if matches!(icon, CnxIcon::CloseX) { 5.5 } else { 8.0 };
    let stroke = if matches!(icon, CnxIcon::CloseX) { 2.0 } else { 1.7 };
    draw_cnx_icon(ui.painter(), r.shrink(shrink), icon, tint, stroke);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_text(label)
        .on_hover_cursor(CursorIcon::PointingHand)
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
    fn episode_title_hides_release_tags() {
        assert_eq!(display_title("[MkvDrama.Org]Vigilante.S01E06.2023.1080p.WEB-DL"), "Vigilante S01E06");
    }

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
    fn cinema_player_cast_uses_panel_and_starts_from_device_row() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.cast_modal_open = true;
        let path = PathBuf::from("Episode.mkv");
        state.cast_target_path = Some(path.clone());
        state.cast_target_start_secs = 42.;
        state.cast_devices = vec![valor_cast::manual_device(
            "192.0.2.1", Some("Living Room"), CastProtocol::AirPlay,
        )];
        let tokens = ShellTokens::from_skin_id("netflix");
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1440., 900.));
        let mut pos = egui::Pos2::ZERO;
        for frame in 0..6 {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame as f64 * 0.3),
                ..Default::default()
            };
            if frame >= 3 {
                input.events.push(egui::Event::PointerMoved(pos));
                if frame >= 4 {
                    input.events.push(egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: frame == 4,
                        modifiers: Default::default(),
                    });
                }
            }
            let mut out = ctx.run_ui(input, |ui| {
                begin_player_cast(ui.ctx(), &mut state);
                render_player_cast(ui, screen, &mut state, &tokens);
            });
            out.textures_delta.clear();
            if frame == 2 {
                let mut panel = false;
                for shape in out.shapes {
                    match shape.shape {
                        egui::Shape::Text(t) => {
                            assert_ne!(t.galley.text(), "Cast here");
                            if t.galley.text() == "Living Room" {
                                pos = t.pos + t.galley.size() * 0.5;
                            }
                        }
                        egui::Shape::Rect(r) if r.fill == tokens.card_fill && r.rect.width() > 400. => {
                            assert_eq!(r.corner_radius, CornerRadius::ZERO);
                            assert!(r.rect.top() > 70.);
                            panel = true;
                        }
                        _ => {}
                    }
                }
                assert!(panel && pos != egui::Pos2::ZERO);
            }
        }
        assert_eq!(state.cast_actions, vec![CastUiAction::StartCast {
            device_id: state.cast_devices[0].id.clone(), path, start_secs: 42.,
        }]);
    }

    #[test]
    fn player_picker_animates_both_ways_without_cast_commands() {
        let ctx = egui::Context::default();
        crate::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.prefers_reduced_motion = false;
        let tokens = ShellTokens::from_accent_and_mode("orchid", "dark", false);
        for open in [false, true, false] {
            state.cast_modal_open = open;
            let mut intermediate = false;
            for _ in 0..24 {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    begin_player_cast(ui.ctx(), &mut state);
                    let t = player_cast_progress(ui.ctx());
                    intermediate |= t > 0. && t < 1.;
                    render_player_cast(ui, ui.ctx().content_rect(), &mut state, &tokens);
                });
                output.textures_delta.clear();
                assert!(state.cast_actions.is_empty());
            }
            assert_eq!(player_cast_progress(&ctx), if open { 1. } else { 0. });
            if open { assert!(intermediate); }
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
        state.settings.skin_id = "netflix".into();
        for height in [600., 720., 900.] {
            let mut out2 = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., height))),
                ..Default::default()
            }, |ui| {
                let r = ui.ctx().content_rect();
                render_cast_picker_modal(ui, r, &mut state, &tokens);
            });
            out2.textures_delta.clear();
            let overflow = ctx.data(|d| d.get_temp::<f32>(Id::unique("cast_overflow"))).unwrap();
            assert!(overflow <= 1., "expanded cast panel overflows by {overflow} at {height}");
        }
    }
}

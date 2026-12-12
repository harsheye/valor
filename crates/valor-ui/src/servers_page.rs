use crate::cnx_kit::cnx_select;
use crate::settings_components::{
    action_button, paint_focus_ring, row_divider, section_card, segmented_control,
    setting_row, toggle, ButtonVariant, CARD_RADIUS, CONTROL_RADIUS, MIN_HIT_TARGET,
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

#[allow(dead_code)]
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


fn dots_menu_button(ui: &mut Ui, tokens: &ShellTokens) -> (Rect, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), tokens.hover_fill);
    }
    let col = if resp.hovered() {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let cy = rect.center().y;
    for dx in [-8.0_f32, 0.0, 8.0] {
        ui.painter()
            .circle_filled(pos2(rect.center().x + dx, cy), 2.2, col);
    }
    (rect, resp.clicked())
}

fn net_row_menu_toggle(ui: &Ui, menu_id: egui::Id, key: &str, _anchor: Rect) {
    // No anchor is stored any more: the popover re-derives it from the live
    // button rect each frame, so scrolling can't strand it.
    let cur: Option<String> = ui.data(|d| d.get_temp(menu_id)).flatten();
    ui.ctx().data_mut(|d| {
        if cur.as_deref() == Some(key) {
            d.insert_temp::<Option<String>>(menu_id, None);
        } else {
            d.insert_temp(menu_id, Some(key.to_string()));
        }
    });
}

fn net_row_menu_close(ui: &Ui, menu_id: egui::Id) {
    ui.ctx()
        .data_mut(|d| d.insert_temp::<Option<String>>(menu_id, None));
}

/// One row in a `⋯` dropdown. Fixed width — it must NOT grab
/// `available_width()`: inside an `Area` that resolves to the whole screen,
/// which is what made the menu stretch wall-to-wall.
fn net_row_menu_item(ui: &mut Ui, tokens: &ShellTokens, label: &str, width: f32, busy: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), if busy { Sense::hover() } else { Sense::click() });
    if resp.hovered() && !busy {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(7), tokens.hover_fill);
    }
    let text_x = if busy {
        let spin_rect = Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(14.0, 14.0));
        ui.put(spin_rect, egui::Spinner::new().size(14.0).color(tokens.text_primary));
        ui.ctx().request_repaint();
        rect.left() + 30.0
    } else {
        rect.left() + 10.0
    };
    ui.painter().text(
        pos2(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        tokens.text_primary,
    );
    resp.clicked() && !busy
}

/// Shared popover for the row menus in Connected servers / Share rules.
///
/// Fixes both reported bugs:
/// - width: anchored to the button, clamped to the screen, sized to
///   `min_width` — never the full window width;
/// - detachment: `anchor` is rebuilt from the *live* button rect every frame
///   (callers pass the current `dots_rect`, not a rect saved at click time),
///   and the menu closes if the anchor scrolls off-screen, on outside click,
///   or on Escape, so it can never float stranded while the page scrolls.
fn net_row_menu_popover(
    ui: &Ui,
    tokens: &ShellTokens,
    menu_id: egui::Id,
    key: &str,
    anchor: Rect,
    items: &[&str],
    busy_item: Option<&str>,
) -> Option<String> {
    if !matches!(ui.data(|d| d.get_temp::<Option<String>>(menu_id)).flatten().as_deref(), Some(k) if k == key) {
        return None;
    }
    let screen = ui.ctx().content_rect();
    // Anchor scrolled out of view (or the window shrank): close, don't strand.
    if !screen.intersects(anchor) || !anchor.intersects(screen) {
        net_row_menu_close(ui, menu_id);
        return None;
    }
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        net_row_menu_close(ui, menu_id);
        return None;
    }
    const POP_W: f32 = 168.0;
    let pop_h = 12.0 + 30.0 * items.len() as f32; // 6px margin top/bottom + rows
    let pop_x = (anchor.right() - POP_W).clamp(screen.left() + 8.0, (screen.right() - POP_W - 8.0).max(screen.left() + 8.0));
    let below = anchor.bottom() + 4.0;
    let pop_y = if below + pop_h <= screen.bottom() - 8.0 {
        below
    } else {
        (anchor.top() - pop_h - 4.0).clamp(screen.top() + 8.0, (screen.bottom() - pop_h - 8.0).max(screen.top() + 8.0))
    };
    let pop_rect = Rect::from_min_size(pos2(pop_x, pop_y), vec2(POP_W, pop_h));
    if ui.input(|i| i.pointer.any_click()) {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if !pop_rect.contains(p) && !anchor.contains(p) {
                net_row_menu_close(ui, menu_id);
                return None;
            }
        }
    }
    let mut picked: Option<String> = None;
    egui::Area::new(ui.scope_id().with((menu_id, key)))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(pop_x, pop_y))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(tokens.window_bg)
                .stroke(Stroke::new(1.0, tokens.divider))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_width(POP_W - 12.0);
                    ui.set_min_width(POP_W - 12.0);
                    for label in items {
                        if net_row_menu_item(ui, tokens, label, POP_W - 12.0, busy_item == Some(*label)) {
                            picked = Some(label.to_string());
                            net_row_menu_close(ui, menu_id);
                        }
                    }
                });
        });
    picked
}

fn teal_color(tokens: &ShellTokens) -> Color32 {
    if tokens.is_light_mode {
        Color32::from_rgb(0x0D, 0x94, 0x88)
    } else {
        Color32::from_rgb(0x2D, 0xD4, 0xBF)
    }
}

fn animate_dots(ui: &Ui, base: &str) -> String {
    let t = ui.input(|i| i.time);
    let n = ((t * 2.0) as usize) % 4;
    ui.ctx().request_repaint();
    format!("{}{}", base, ".".repeat(n))
}

fn request_lan_scan(state: &mut ShellState) {
    state.network_lan_scan_done = false;
    state.network_lan_scan_started_at = Some(std::time::Instant::now());
}

fn busy_action_button(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    busy: bool,
    tokens: &ShellTokens,
) -> egui::Response {
    let font = FontId::new(13.5, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.text_primary);
    let spinner_w = if busy { 22.0 } else { 0.0 };
    let w = (galley.size().x + 32.0 + spinner_w).max(84.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, MIN_HIT_TARGET), if busy { Sense::hover() } else { Sense::click() });
    if resp.hovered() && !busy {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let (fill, stroke, fg) = match variant {
        ButtonVariant::Default => (
            if resp.hovered() && !busy {
                tokens.hover_fill
            } else {
                tokens.field_fill
            },
            Stroke::new(
                1.0,
                if resp.hovered() && !busy {
                    tokens.divider_strong
                } else {
                    tokens.card_border
                },
            ),
            tokens.text_primary,
        ),
        ButtonVariant::Primary => (
            if resp.hovered() && !busy {
                tokens.accent_hover
            } else {
                tokens.accent
            },
            Stroke::NONE,
            tokens.text_on_accent,
        ),
        ButtonVariant::Danger => (
            tokens.danger_bg,
            Stroke::new(1.0, tokens.danger_border),
            tokens.danger_text,
        ),
    };
    ui.painter()
        .rect(rect, CornerRadius::same(CONTROL_RADIUS), fill, stroke, StrokeKind::Inside);
    if resp.has_focus() {
        paint_focus_ring(ui, rect, CONTROL_RADIUS, tokens.accent);
    }
    let mut text_center = rect.center();
    if busy {
        let spinner_center = pos2(
            rect.center().x - galley.size().x * 0.5 - 12.0,
            rect.center().y,
        );
        let spin_rect = Rect::from_center_size(spinner_center, vec2(14.0, 14.0));
        ui.put(spin_rect, egui::Spinner::new().size(14.0).color(fg));
        ui.ctx().request_repaint();
        text_center.x += spinner_w * 0.5;
    }
    ui.painter()
        .text(text_center, Align2::CENTER_CENTER, label, font, fg);
    resp
}

fn section_header(
    ui: &mut Ui,
    title: &str,
    _description: &str,
    tokens: &ShellTokens,
    right_action: Option<(&str, &mut bool)>,
) {
    // Headers are title-only: no description line, so every header is
    // exactly MIN_HIT_TARGET tall and any right-side action (e.g.
    // "+ Add rule") sits in the same row at the same height — it
    // costs no extra vertical space. The description parameter is
    // kept so existing call sites don't churn; it is ignored.
    let header_h = MIN_HIT_TARGET;
    let w = ui.available_width();
    let w = if w.is_finite() && w > 0.0 { w } else { 600.0 };
    ui.allocate_ui_with_layout(
        vec2(w, header_h),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_max_width(w);
            ui.label(
                RichText::new(title)
                    .size(16.0)
                    .strong()
                    .color(tokens.text_primary),
            );
            if let Some((btn_label, clicked)) = right_action {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if busy_action_button(ui, btn_label, ButtonVariant::Primary, false, tokens).clicked() {
                        *clicked = true;
                    }
                });
            }
        },
    );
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

#[allow(dead_code)]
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
    // Full-bleed modern layout: the old 960px centred column with 28px
    // side margins made every card look like a floating form. Content
    // now uses the page width (capped only on very wide windows so
    // lines stay readable), with consistent 24px page padding.
    let pad_x = if avail_w < 760.0 { 16.0 } else { 24.0 };
    let netflix=state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let content_w = (avail_w - pad_x * 2.0).clamp(288.0, if netflix {1200.} else {1120.});
    if netflix {
        if let Some(idx)=state.network_scroll_target.take(){state.network_active_section=idx.min(5);}
    }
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
                    if netflix {
                        ui.spacing_mut().item_spacing=egui::vec2(12.,10.);
                        Frame::new().fill(Color32::from_rgb(34,24,33)).corner_radius(22).inner_margin(24).show(ui,|ui|{
                            ui.set_width((content_w-48.).max(200.));
                            ui.label(RichText::new("Network").strong().size(34.).color(Color32::WHITE));
                            ui.label(RichText::new(format!("{} saved servers   ·   {} nearby devices",state.settings.media_servers.len(),state.discovered_valor_peers.len())).size(15.).color(Color32::LIGHT_GRAY));
                            ui.add_space(12.);
                            ui.horizontal_wrapped(|ui|{
                                for (n,label) in ["+ Share media",if state.network_scanning_lan {"Scanning…"}else{"Scan LAN"},if state.network_syncing_all {"Syncing…"}else{"Sync all"}].iter().enumerate(){
                                    if ui.add(egui::Button::new(RichText::new(*label).color(Color32::WHITE).strong()).fill(if n==0 {Color32::from_rgb(198,17,39)}else{Color32::from_white_alpha(24)}).min_size(egui::vec2(112.,38.)).corner_radius(20)).clicked(){
                                        match n {
                                            0=>state.open_share_modal("all",""),
                                            1 if !state.network_scanning_lan=>{request_lan_scan(state);*action=ShellAction::DiscoverValorPeers;}
                                            2 if !state.network_syncing_all=>{state.network_syncing_all=true;*action=ShellAction::SyncAllServers;}
                                            _=>{}
                                        }
                                    }
                                }
                            });
                        });
                        ui.add_space(12.);
                        ui.add_space(6.);
                        Frame::new().fill(Color32::from_rgb(14,13,18)).corner_radius(20).inner_margin(6).show(ui,|ui|{
                            ui.horizontal_wrapped(|ui|{
                                ui.spacing_mut().item_spacing.x=5.;
                                for (idx,name) in [(0,"Connect"),(4,"Servers"),(5,"Sharing"),(1,"This PC"),(2,"Transcoding"),(3,"Sync Play")] {
                                    let active=idx==state.network_active_section;
                                    let button=egui::Button::new(RichText::new(name).color(if active{Color32::WHITE}else{tokens.text_secondary}))
                                        .fill(if active{Color32::from_rgb(72,53,100)}else{Color32::TRANSPARENT})
                                        .corner_radius(17).min_size(egui::vec2(100.,34.));
                                    if ui.add(button).clicked(){state.network_active_section=idx;}
                                }
                            });
                        });
                    } else if wide_hdr {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((content_w - 310.0).max(200.0));
                            ui.label(
                                RichText::new("Network")
                                    .size(22.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.add_space(2.0);
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let sync_lbl = if state.network_syncing_all {
                                "Syncing\u{2026}"
                            } else {
                                "Sync all"
                            };
                            if busy_action_button(ui, sync_lbl, ButtonVariant::Default, state.network_syncing_all, tokens).clicked()
                                && !state.network_syncing_all
                            {
                                state.network_syncing_all = true;
                                *action = ShellAction::SyncAllServers;
                            }
                            let scan_lbl = if state.network_scanning_lan {
                                "Scanning\u{2026}"
                            } else {
                                "Scan LAN"
                            };
                            if busy_action_button(ui, scan_lbl, ButtonVariant::Default, state.network_scanning_lan, tokens).clicked()
                                && !state.network_scanning_lan
                            {
                                request_lan_scan(state);
                                *action = ShellAction::DiscoverValorPeers;
                            }
                            if action_button(ui, "+ Share media", ButtonVariant::Primary, tokens).clicked() {
                                state.open_share_modal("all", "");
                            }
                        });
                    });
                } else {
                    ui.label(
                        RichText::new("Network")
                            .size(22.0)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    ui.add_space(2.0);
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        if action_button(ui, "+ Share media", ButtonVariant::Primary, tokens).clicked() {
                            state.open_share_modal("all", "");
                        }
                        let scan_lbl = if state.network_scanning_lan {
                            "Scanning\u{2026}"
                        } else {
                            "Scan LAN"
                        };
                        if busy_action_button(ui, scan_lbl, ButtonVariant::Default, state.network_scanning_lan, tokens).clicked()
                            && !state.network_scanning_lan
                        {
                            request_lan_scan(state);
                                *action = ShellAction::DiscoverValorPeers;
                        }
                        let sync_lbl = if state.network_syncing_all {
                            "Syncing\u{2026}"
                        } else {
                            "Sync all"
                        };
                        if busy_action_button(ui, sync_lbl, ButtonVariant::Default, state.network_syncing_all, tokens).clicked()
                            && !state.network_syncing_all
                        {
                            state.network_syncing_all = true;
                            *action = ShellAction::SyncAllServers;
                        }
                    });
                }

                ui.add_space(16.0);
                render_status_strip(ui, state, tokens);

                    ui.add_space(24.);
                    if netflix {
                        ui.separator();
                        ui.add_space(16.);
                        ui.spacing_mut().item_spacing=egui::vec2(12.,6.);
                        match state.network_active_section {
                            1=>render_this_pc_server_section(ui,state,tokens,action),
                            2=>render_transcoding_section(ui,state,tokens,action),
                            3=>render_sync_play_section(ui,state,tokens,action),
                            4=>render_connected_servers_section(ui,state,tokens,textures,action),
                            5=>render_share_rules_section(ui,state,tokens,action),
                            _=>render_connect_server_section(ui,state,tokens,action),
                        }
                        ui.add_space(28.);
                        return;
                    }

                section_tops[0] = ui.cursor().top();
                render_connect_server_section(ui, state, tokens, action);

                ui.add_space(28.0);

                let two_col = ui.available_width() >= 740.0;
                section_tops[4] = ui.cursor().top();
                section_tops[5] = ui.cursor().top();
                if two_col {
                    let total_w = ui.available_width().max(320.0);
                    let col_gap = 16.0;
                    let col_w = ((total_w - col_gap) * 0.5).max(260.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = col_gap;
                        ui.allocate_ui_with_layout(
                            vec2(col_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_max_width(col_w);
                                ui.set_width(col_w);
                                render_connected_servers_section(ui, state, tokens, textures, action);
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(col_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_max_width(col_w);
                                ui.set_width(col_w);
                                render_share_rules_section(ui, state, tokens, action);
                            },
                        );
                    });
                } else {
                    render_connected_servers_section(ui, state, tokens, textures, action);
                    ui.add_space(28.0);
                    section_tops[5] = ui.cursor().top();
                    render_share_rules_section(ui, state, tokens, action);
                }

                ui.add_space(28.0);

                section_tops[1] = ui.cursor().top();
                render_this_pc_server_section(ui, state, tokens, action);

                ui.add_space(28.0);

                section_tops[2] = ui.cursor().top();
                render_transcoding_section(ui, state, tokens, action);

                ui.add_space(28.0);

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

    if !netflix && state.network_scroll_target.is_none() {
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

    // Compact header: title + action share one MIN_HIT_TARGET row
    // (same height as every other section header), no wasted lines.
    ui.allocate_ui_with_layout(
        vec2(ui.available_width().max(200.0), MIN_HIT_TARGET),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_max_width(ui.available_width());
            ui.label(
                RichText::new("This PC server")
                    .size(16.0)
                    .strong()
                    .color(tokens.text_primary),
            );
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
        },
    );
    ui.add_space(6.0);

    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let stat_primary = if is_on {
                    tokens.text_primary
                } else {
                    tokens.text_primary.gamma_multiply(0.45)
                };

                // Compact header row, matching Transcoding: stats side by
                // side in one wrapped row instead of three tall tiles, and
                // LAN addresses inline on the same row when there is room.
                let lan_urls: Vec<String> = if is_on {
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
                    if !preferred_lan.is_empty() {
                        preferred_lan
                    } else {
                        fallback_172
                    }
                } else {
                    Vec::new()
                };

                let stats = [
                    ("Clients connected", state.share_clients_connected.to_string()),
                    ("Active streams", total_streams.to_string()),
                    (
                        "Outgoing Mbps",
                        format!("{:.1}", state.share_outgoing_mbps),
                    ),
                ];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 28.0;
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for (lbl, val) in stats {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(lbl)
                                    .size(13.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(val)
                                    .size(18.0)
                                    .strong()
                                    .color(stat_primary),
                            );
                        });
                    }
                    if !lan_urls.is_empty() {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("LAN addresses")
                                    .size(13.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                for (idx, url) in lan_urls.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new("•")
                                                .size(12.0)
                                                .color(tokens.accent),
                                        );
                                        ui.label(
                                            RichText::new(url)
                                                .font(FontId::new(12.0, FontFamily::Monospace))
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
                        });
                    }
                });

                if state.network_confirm_stop_open {
                    ui.add_space(10.0);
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

        // Compact controls row, matching Transcoding: Server name and Port
        // sit side by side (label above each field) instead of each taking
        // a full-width stacked row.
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 28.0;
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Server name")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(8.0);
                        let r = styled_input(
                            ui,
                            &mut state.settings.valor_share.server_name,
                            "My PC",
                            210.0,
                            false,
                            tokens,
                            false,
                        );
                        let enter_pressed = r.has_focus()
                            && ui.ctx().input(|i| i.key_pressed(Key::Enter));
                        if r.lost_focus() || enter_pressed {
                            r.surrender_focus();
                            *action = ShellAction::SaveValorShareSettings;
                        }
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Port")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let has_err = state.network_port_error.is_some();
                            let port_resp = styled_input(
                                ui,
                                &mut state.network_port_input,
                                "9472",
                                120.0,
                                false,
                                tokens,
                                has_err,
                            );
                            let enter_pressed = port_resp.has_focus()
                                && ui.ctx().input(|i| i.key_pressed(Key::Enter));
                            if enter_pressed {
                                port_resp.surrender_focus();
                            }
                            if action_button(ui, "Save", ButtonVariant::Default, tokens).clicked()
                                || enter_pressed
                            {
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
                });
            });

        row_divider(ui, tokens);

        // Compact toggles row, matching Transcoding's inline layout:
        // the three switches share one wrapped row (label above each)
        // instead of three full-width setting rows.
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 28.0;
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Private sharing")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(6.0);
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
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Run in background")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(6.0);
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
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Start at sign-in")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(6.0);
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
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Quit Valor")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(6.0);
                        if action_button(ui, "Quit Valor", ButtonVariant::Danger, tokens).clicked() {
                            *action = ShellAction::QuitApplication;
                        }
                    });
                });
            });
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
        "",
        tokens,
        None,
    );

    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 28.0;
                    ui.spacing_mut().item_spacing.y = 12.0;
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Max resolution")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(8.0);
                        let vals = [0u32, 2160, 1080, 720, 480];
                        let mut idx = vals
                            .iter()
                            .position(|v| *v == state.settings.cast.max_height)
                            .unwrap_or(3);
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
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Max bitrate")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(8.0);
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
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Video encoder")
                                .size(13.0)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.add_space(8.0);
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
                    });
                });
            });

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Streaming method",
            "",
            "HLS (m3u8) caches segments for seekable playback; Pipe streams directly via Matroska.",
            false,
            |ui| {
                let opts: [(&str, &str); 2] = [("hls", "HLS (m3u8)"), ("pipe", "Pipe (Direct)")];
                let cur = opts
                    .iter()
                    .find(|(code, _)| code.eq_ignore_ascii_case(&state.settings.valor_share.stream_method))
                    .map(|(_, lbl)| *lbl)
                    .unwrap_or("HLS (m3u8)");
                let labels: Vec<&str> = opts.iter().map(|(_, lbl)| *lbl).collect();
                let w = ui.available_width().clamp(160.0, 220.0);
                if let Some(i) = cnx_select(
                    ui,
                    egui::Id::new("net_tx_stream_method"),
                    w,
                    34.0,
                    cur,
                    &labels,
                    false,
                ) {
                    state.settings.valor_share.stream_method = opts[i].0.to_string();
                    *action = ShellAction::SaveTranscodeSettings;
                }
            },
        );

        row_divider(ui, tokens);

        setting_row(
            ui,
            tokens,
            "Force SDR tone-mapping",
            "",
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
        "",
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
            "",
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

            // Borrow, don't clone: this runs every frame while browsing.
            // Cloning the whole remote cache per frame was a big part of
            // the Network page feeling slow with large libraries.
            let items: Vec<&crate::shell_state::ServerMediaItem> = state
                .all_remote_items
                .iter()
                .filter(|r| r.server_id == browsing_id)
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
                                    // Nerdy line under the title: shows the
                                    // file info that was fetched first
                                    // (TMDB / SxxExx / codecs) so a click
                                    // here never plays blind.
                                    let nerdy = if item.series_name.is_some()
                                        || item.season_number.is_some()
                                        || item.episode_number.is_some()
                                    {
                                        format!(
                                            "{} S{:02}E{:02} · {}",
                                            item.series_name.as_deref().unwrap_or("Series"),
                                            item.season_number.unwrap_or(0),
                                            item.episode_number.unwrap_or(0),
                                            item.video_codec.as_deref().unwrap_or("video")
                                        )
                                    } else if let Some(tid) = item.tmdb_id {
                                        format!(
                                            "TMDB {tid} · {}",
                                            item.video_codec.as_deref().unwrap_or("video")
                                        )
                                    } else if let Some(f) = &item.file_name {
                                        let short: String = f.chars().take(28).collect();
                                        format!("{short}")
                                    } else {
                                        item.kind.clone()
                                    };
                                    ui.painter().text(
                                        pos2(card_r.left() + 8.0, poster_r.bottom() + 32.0),
                                        Align2::LEFT_CENTER,
                                        crate::ui_helpers::truncate_text_exact(
                                            ui.painter(),
                                            &nerdy,
                                            FontId::new(10.5, FontFamily::Proportional),
                                            card_w - 16.0,
                                        ),
                                        FontId::new(10.5, FontFamily::Proportional),
                                        tokens.text_tertiary,
                                    );
                                    if resp.clicked() {
                                        // Click on the checkbox (top-right
                                        // 20x20) selects for library; click
                                        // anywhere else plays. Play goes
                                        // through PlayServerStream: info
                                        // first, then stream/HLS.
                                        let clicked_pos = ui.input(|i| i.pointer.interact_pos());
                                        let on_checkbox = clicked_pos.map(|p| chk_r.contains(p)).unwrap_or(false);
                                        if on_checkbox {
                                            if selected {
                                                state.network_selected_remote_ids.remove(&item.id);
                                            } else {
                                                state
                                                    .network_selected_remote_ids
                                                    .insert(item.id.clone());
                                            }
                                        } else {
                                            *action = ShellAction::PlayServerStream {
                                                title: item.title.clone(),
                                                url: item.stream_url.clone(),
                                            };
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
        "",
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
        // Pre-count once instead of scanning all_remote_items per server
        // row per frame (O(servers x items) every repaint).
        let mut cached_by_server: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for r in state.all_remote_items.iter() {
            *cached_by_server.entry(r.server_id.as_str()).or_insert(0) += 1;
        }
        let servers = state.settings.media_servers.clone();
        for (idx, srv) in servers.iter().enumerate() {
            if idx > 0 {
                row_divider(ui, tokens);
            }
            let cached_count = cached_by_server.get(srv.id.as_str()).copied().unwrap_or(0);
            let syncing_this = state.network_syncing_server_id.as_deref() == Some(srv.id.as_str());

            Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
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
                                    "{} \u{00b7} {cached_count} cached items",
                                    srv.base_url
                                ))
                                .size(12.5)
                                .color(tokens.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (dots_rect, dots_clicked) = dots_menu_button(ui, tokens);
                            let menu_id = egui::Id::new("net_server_row_menu");
                            if dots_clicked {
                                net_row_menu_toggle(ui, menu_id, &srv.id, dots_rect);
                            }
                            // Live rect this frame — NOT the stored click-time rect,
                            // which is what stranded the menu when the page scrolled.
                            let sync_lbl = if syncing_this { "Syncing\u{2026}" } else { "Sync" };
                            match net_row_menu_popover(ui, tokens, menu_id, &srv.id, dots_rect, &["Open", sync_lbl, "Delete"], if syncing_this { Some(sync_lbl) } else { None }) {
                                Some(label) if label == "Open" => open_id = Some(srv.id.clone()),
                                Some(label) if label == "Delete" => delete_id = Some(srv.id.clone()),
                                Some(_) if !syncing_this => sync_id = Some(srv.id.clone()),
                                _ => {}
                            }
                        });
                        });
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
        "",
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
                .inner_margin(egui::Margin::symmetric(18, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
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
                                RichText::new(format!("{access_txt} \u{00b7} {exp_txt}"))
                                    .size(12.5)
                                    .color(tokens.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (dots_rect, dots_clicked) = dots_menu_button(ui, tokens);
                            let menu_id = egui::Id::new("net_share_row_menu");
                            if dots_clicked {
                                net_row_menu_toggle(ui, menu_id, &rule.id, dots_rect);
                            }
                            let pause_lbl = if rule.enabled { "Pause" } else { "Resume" };
                            match net_row_menu_popover(ui, tokens, menu_id, &rule.id, dots_rect, &[pause_lbl, "Remove"], None) {
                                Some(label) if label == "Remove" => delete_id = Some(rule.id.clone()),
                                Some(_) => toggle_id = Some(rule.id.clone()),
                                None => {}
                            }
                        });
                        });
                });
        }

        if let Some(id) = toggle_id {
            *action = ShellAction::ToggleValorShareRule(id);
        } else if let Some(id) = delete_id {
            *action = ShellAction::DeleteValorShareRule(id);
        }
    });
}

fn render_status_strip(ui: &mut Ui, state: &ShellState, tokens: &ShellTokens) {
    let cached = state.all_remote_items.len();
    let server_on = state.settings.valor_share.enabled;
    let scan_value = if state.network_scanning_lan {
        "Scanning".to_string()
    } else if state.network_lan_scan_done {
        let mut v = format!("{} peer(s)", state.network_last_scan_peers);
        if let Some(at) = state.network_last_scan_at {
            let secs = at.elapsed().as_secs_f64();
            let when = if secs < 90.0 {
                "just now".to_string()
            } else if secs < 3600.0 {
                format!("{:.0}m ago", (secs / 60.0).round())
            } else {
                format!("{:.1}h ago", secs / 3600.0)
            };
            v.push_str(" \u{00b7} ");
            v.push_str(&when);
        }
        v
    } else {
        "Not scanned yet".to_string()
    };
    let cells: [(&str, String, Color32); 4] = [
        (
            "Connected servers",
            state.settings.media_servers.len().to_string(),
            tokens.text_primary,
        ),
        (
            "This PC server",
            if server_on { "On" } else { "Off" }.to_string(),
            if server_on {
                tokens.success
            } else {
                tokens.text_secondary
            },
        ),
        (
            "Last LAN scan",
            scan_value,
            if state.network_scanning_lan {
                tokens.accent
            } else {
                tokens.text_primary
            },
        ),
        ("Cached items", cached.to_string(), tokens.text_primary),
    ];
    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_max_width(ui.available_width());
                let cols = if ui.available_width() < 480.0 { 2 } else { 4 };
                let cell_width = (ui.available_width() - ui.spacing().item_spacing.x * (cols - 1) as f32) / cols as f32;
                for row in cells.chunks(cols) {
                    ui.horizontal(|ui| {
                    for (idx, (label, value, color)) in row.iter().enumerate() {
                        if idx > 0 {
                            let pos = ui.next_widget_position();
                            ui.painter().vline(pos.x - 4.0, pos.y..=pos.y + 32.0, Stroke::new(1.0, tokens.divider_strong));
                        }
                        ui.vertical(|ui| {
                            ui.set_width(cell_width);
                            ui.label(
                                RichText::new(*label)
                                    .size(10.5)
                                    .strong()
                                    .color(tokens.text_tertiary),
                            );
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(value.clone())
                                        .size(15.0)
                                        .strong()
                                        .color(*color),
                                );
                                if *label == "Last LAN scan" && state.network_scanning_lan {
                                    ui.label(
                                        RichText::new(animate_dots(ui, ""))
                                            .size(13.0)
                                            .color(tokens.accent),
                                    );
                                }
                            });
                        });
                    }
                    });
                }
            });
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
        "",
        tokens,
        None,
    );

    // Compact two-column connect row: form (56%) + discovered (44%)
    // with a 20px gutter (was 16px; the tight gutter made the pair
    // read as one cramped form).
    let total_w = ui.available_width().max(260.0);
    let two_col = total_w >= 740.0;
    let col_gap = 16.0;
    let col_w = if two_col {
        ((total_w - col_gap) * 0.5).max(260.0)
    } else {
        total_w
    };
    let left_w = col_w;
    let right_w = col_w;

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
                            if let Some(err) = &state.network_connect_error {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("Connection failed \u{00b7} {err}"))
                                        .size(11.5)
                                        .color(tokens.danger_text),
                                );
                            }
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
                            half_w,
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

                    ui.add_space(14.0);

                    ui.horizontal(|ui| {
                        let busy = state.network_connecting_server;
                        let btn_lbl = if busy {
                            "Connecting\u{2026}"
                        } else {
                            "Connect & sync server"
                        };
                        if busy_action_button(ui, btn_lbl, ButtonVariant::Primary, busy, tokens).clicked()
                            && !busy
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
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Saved servers appear in Connected media servers below"
                                ))
                                .size(11.5)
                                .color(tokens.text_tertiary),
                            );
                        });
                    });
                });
        });
    };

    let render_connect_status = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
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
                                    let retry_busy = state.network_connecting_server;
                                    let retry_resp = busy_action_button(ui, if retry_busy { "Connecting\u{2026}" } else { "Retry" }, ButtonVariant::Default, retry_busy, tokens);
                                    if retry_resp.clicked() && !retry_busy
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
    };

    let render_discovered_panel = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        section_card(ui, tokens, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // No forced min-height: the old 240px floor left a
                    // tall empty card next to the connect form when no
                    // peers were found. The card now sizes to content.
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
                                    "Scanning\u{2026}"
                                } else {
                                    "Scan LAN"
                                };
                                if busy_action_button(ui, scan_lbl, ButtonVariant::Default, state.network_scanning_lan, tokens)
                                    .clicked()
                                    && !state.network_scanning_lan
                                {
                                    request_lan_scan(state);
                                *action = ShellAction::DiscoverValorPeers;
                                }
                            });
                        }
                    });

                    ui.add_space(12.0);

                    if state.network_scanning_lan {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(20.0).color(tokens.accent));
                            ui.ctx().request_repaint();
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Scanning local network for Valor peers\u{2026}")
                                        .size(12.5)
                                        .color(tokens.text_muted),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(animate_dots(ui, "This usually takes a second"))
                                        .size(12.0)
                                        .color(tokens.text_tertiary),
                                );
                            });
                        });
                    } else if unconnected_peers.is_empty() {
                        ui.add_space(6.0);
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
                        let scan_lbl = if state.network_scanning_lan {
                            "Scanning\u{2026}"
                        } else {
                            "Scan LAN"
                        };
                        let scan_resp = busy_action_button(ui, scan_lbl, ButtonVariant::Default, state.network_scanning_lan, tokens);
                        if scan_resp.clicked() && !state.network_scanning_lan {
                            request_lan_scan(state);
                            *action = ShellAction::DiscoverValorPeers;
                        }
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
                                let card_frame = Frame::new()
                                    .fill(fill_col)
                                    .stroke(Stroke::new(1.0, border_col))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(egui::Margin::symmetric(12, 10));
                                let mut connect_peer = false;
                                let mut copy_clicked = false;
                                let frame_resp = card_frame.show(ui, |ui| {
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
                                                        copy_clicked = true;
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
                                                    let this_is_form_url = state.server_form_url.trim_end_matches('/')
                                                        == peer.base_url.trim_end_matches('/');
                                                    let this_busy = this_is_form_url && state.network_connecting_server;
                                                    let btn_lbl = if this_busy {
                                                        "Connecting\u{2026}"
                                                    } else if this_is_form_url {
                                                        "Connected"
                                                    } else {
                                                        "Connect"
                                                    };
                                                    if busy_action_button(
                                                        ui,
                                                        btn_lbl,
                                                        if this_is_form_url {
                                                            ButtonVariant::Default
                                                        } else {
                                                            ButtonVariant::Primary
                                                        },
                                                        this_busy,
                                                        tokens,
                                                    ).clicked()
                                                        && !this_busy
                                                    {
                                                        connect_peer = true;
                                                    }
                                            });
                                        });
                                    });
                                // Whole card is the click target: one
                                // click anywhere fills the connect form
                                // AND connects, exactly like the peer's
                                // Connect button. The inner Copy icon and
                                // Connect button consume their own clicks
                                // first (they sit above this rect), so
                                // they keep working on their own; the
                                // card only acts when the click lands on
                                // the card itself.
                                let card_clicked = (frame_resp.response
                                    .interact(Sense::click())
                                    .clicked()
                                    && !copy_clicked)
                                    || connect_peer;
                                if card_clicked {
                                    state.server_form_kind = "valor".to_string();
                                    state.server_form_name = peer.name.clone();
                                    state.server_form_url = peer.base_url.clone();
                                    state.network_connect_error = None;
                                    match validate_server_url(&state.server_form_url) {
                                        Ok(url) => {
                                            state.server_form_url = url;
                                            state.network_connecting_server = true;
                                            *action = ShellAction::ConnectNewServer;
                                        }
                                        Err(err) => {
                                            state.network_connect_error = Some(err);
                                        }
                                    }
                                }
                                // Pointer cursor over the whole card so it
                                // reads as clickable before the click.
                                if frame_resp.response.hovered() && !copy_clicked {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                }
                            }
                        });
                    }
                });
        });
    };

    if two_col {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = col_gap;
            ui.allocate_ui_with_layout(
                vec2(left_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    render_connect_form(ui, state, action);
                    render_connect_status(ui, state, action);
                },
            );
            ui.allocate_ui_with_layout(
                vec2(right_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ui.set_max_width(right_w);
                    render_discovered_panel(ui, state, action);
                },
            );
        });
    } else {
        render_connect_form(ui, state, action);
        render_connect_status(ui, state, action);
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

        assert_eq!(match_search_section("tone"), Some(2));
        assert_eq!(match_search_section("port"), Some(1));
        assert_eq!(match_search_section("plex"), Some(0));
        assert_eq!(match_search_section("room"), Some(3));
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
                videotoolbox: false,
                zimg: true,
                hevc_nvenc: true,
                nvdec: true,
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

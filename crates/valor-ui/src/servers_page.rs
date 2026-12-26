use crate::cnx_kit::cnx_select;
use crate::settings_components::{
    paint_focus_ring, row_divider, section_card, segmented_control,
    setting_row, toggle, ButtonVariant, CARD_RADIUS, MIN_HIT_TARGET,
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
    ("Servers", "connected media servers library poster grid open sync delete ftp sftp smb samba webdav rclone"),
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
    let (rect, resp) = ui.allocate_exact_size(vec2(NET_BTN_H, NET_BTN_H), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if resp.hovered() {
        tokens.hover_fill
    } else {
        tokens.field_fill
    };
    let border = if resp.hovered() {
        tokens.divider_strong
    } else {
        tokens.card_border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(NET_BTN_RADIUS),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let col = if resp.hovered() {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    crate::icons::paint_asset(ui.painter(), rect.shrink(9.0), "dots-three", col);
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
            let t = crate::motion::popup(ui, menu_id.with(key), crate::motion::reduced(ui.ctx()));
            crate::motion::dropdown(ui, pop_rect.size(), t);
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

fn request_lan_scan(state: &mut ShellState) {
    state.network_lan_scan_done = false;
    state.network_lan_scan_started_at = Some(std::time::Instant::now());
}

const NET_BTN_H: f32 = 36.0;
const NET_BTN_RADIUS: u8 = 10;
const NET_INPUT_RADIUS: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusTone {
    Success,
    Active,
    Warning,
    Danger,
    Neutral,
}

fn tone_colors(tone: StatusTone, tokens: &ShellTokens) -> (Color32, Color32, Color32) {
    match tone {
        StatusTone::Success => (
            Color32::from_rgba_unmultiplied(16, 185, 129, 32),
            Color32::from_rgba_unmultiplied(52, 211, 153, 95),
            Color32::from_rgb(74, 222, 128),
        ),
        StatusTone::Active => (
            Color32::from_rgba_unmultiplied(56, 189, 248, 28),
            Color32::from_rgba_unmultiplied(56, 189, 248, 95),
            Color32::from_rgb(125, 211, 252),
        ),
        StatusTone::Warning => (
            Color32::from_rgba_unmultiplied(245, 158, 11, 30),
            Color32::from_rgba_unmultiplied(251, 191, 36, 95),
            Color32::from_rgb(251, 191, 36),
        ),
        StatusTone::Danger => (tokens.danger_bg, tokens.danger_border, tokens.danger_text),
        StatusTone::Neutral => (tokens.field_fill, tokens.card_border, tokens.text_secondary),
    }
}

/// Color-only status pill (no circular indicator dots).
fn status_badge(ui: &mut Ui, label: &str, tone: StatusTone, tokens: &ShellTokens) {
    let (fill, border, fg) = tone_colors(tone, tokens);
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).strong().color(fg));
        });
}

fn paint_status_badge_at(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    label: &str,
    tone: StatusTone,
    tokens: &ShellTokens,
) -> Rect {
    let (fill, border, fg) = tone_colors(tone, tokens);
    let font = FontId::new(11.5, FontFamily::Proportional);
    let galley = painter.layout_no_wrap(label.to_owned(), font, fg);
    let size = galley.size() + vec2(18.0, 8.0);
    let rect = align.anchor_size(pos, size);
    painter.rect(
        rect,
        CornerRadius::same(8),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    painter.galley(
        rect.center() - galley.size() * 0.5,
        galley,
        fg,
    );
    rect
}

#[derive(Clone, Default)]
struct NetBtnAnimState {
    was_busy: bool,
    outcome_at: Option<f64>,
    outcome_error: bool,
}

fn paint_checkmark(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let s = size * 0.5;
    let pts = vec![
        center + vec2(-s * 0.72, s * 0.05),
        center + vec2(-s * 0.16, s * 0.58),
        center + vec2(s * 0.76, -s * 0.48),
    ];
    painter.add(egui::Shape::line(pts, Stroke::new(1.9, color)));
}

#[allow(clippy::too_many_arguments)]
fn net_button(
    ui: &mut Ui,
    id: egui::Id,
    glyph: Option<&'static str>,
    idle_label: &str,
    busy_label: &str,
    done_label: &str,
    variant: ButtonVariant,
    busy: bool,
    failed: bool,
    tokens: &ShellTokens,
    reduce_motion: bool,
) -> egui::Response {
    let now = ui.input(|i| i.time);
    let mut anim = ui
        .ctx()
        .data(|d| d.get_temp::<NetBtnAnimState>(id))
        .unwrap_or_default();

    if busy && !anim.was_busy {
        anim.outcome_at = None;
    } else if !busy && anim.was_busy {
        anim.outcome_at = Some(now);
        anim.outcome_error = failed;
    }
    anim.was_busy = busy;

    let outcome_age = anim.outcome_at.map(|t| (now - t) as f32).filter(|&a| (0.0..1.8).contains(&a));
    let show_done = !busy && outcome_age.is_some() && !anim.outcome_error;
    let show_retry = !busy && outcome_age.is_some() && anim.outcome_error;

    let active_label = if busy {
        busy_label
    } else if show_done {
        done_label
    } else if show_retry {
        "Retry"
    } else {
        idle_label
    };

    let font = FontId::new(13.0, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(active_label.to_owned(), font, tokens.text_primary);
    let has_icon = glyph.is_some() || busy || show_done || show_retry;
    let icon_pad = if has_icon { 22.0 } else { 0.0 };
    let w = (galley.size().x + 30.0 + icon_pad).max(78.0);

    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, NET_BTN_H),
        if busy { Sense::hover() } else { Sense::click() },
    );
    if resp.hovered() && !busy {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (mut fill, mut stroke, mut fg) = match variant {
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
            if resp.hovered() && !busy {
                Color32::from_rgb(
                    tokens.danger_bg.r().saturating_add(14),
                    tokens.danger_bg.g().saturating_add(6),
                    tokens.danger_bg.b().saturating_add(6),
                )
            } else {
                tokens.danger_bg
            },
            Stroke::new(1.0, tokens.danger_border),
            tokens.danger_text,
        ),
    };

    if show_done {
        let (s_fill, s_border, s_fg) = tone_colors(StatusTone::Success, tokens);
        fill = s_fill;
        stroke = Stroke::new(1.0, s_border);
        fg = s_fg;
    } else if show_retry {
        fill = tokens.danger_bg;
        stroke = Stroke::new(1.0, tokens.danger_border);
        fg = tokens.danger_text;
    }

    ui.painter().rect(
        rect,
        CornerRadius::same(NET_BTN_RADIUS),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    if resp.has_focus() {
        paint_focus_ring(ui, rect, NET_BTN_RADIUS, tokens.accent);
    }

    let content_w = galley.size().x + if has_icon { 20.0 } else { 0.0 };
    let start_x = rect.center().x - content_w * 0.5;
    if has_icon {
        let icon_center = pos2(start_x + 7.5, rect.center().y);
        if busy {
            if reduce_motion {
                crate::icons::paint_asset(
                    p_ref(ui),
                    Rect::from_center_size(icon_center, vec2(15.0, 15.0)),
                    "arrows-clockwise",
                    fg,
                );
            } else {
                let spin_rect = Rect::from_center_size(icon_center, vec2(14.0, 14.0));
                ui.put(spin_rect, egui::Spinner::new().size(14.0).color(fg));
                ui.ctx().request_repaint();
            }
        } else if show_done {
            paint_checkmark(ui.painter(), icon_center, 13.0, fg);
        } else if show_retry {
            crate::icons::paint_asset(
                ui.painter(),
                Rect::from_center_size(icon_center, vec2(15.0, 15.0)),
                "arrows-clockwise",
                fg,
            );
        } else if let Some(g) = glyph {
            crate::icons::paint_asset(
                ui.painter(),
                Rect::from_center_size(icon_center, vec2(15.0, 15.0)),
                g,
                fg,
            );
        }
    }
    let text_x = start_x + if has_icon { 20.0 } else { 0.0 };
    ui.painter()
        .galley(pos2(text_x, rect.center().y - galley.size().y * 0.5), galley, fg);

    if outcome_age.is_some() && !reduce_motion {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, anim));
    resp
}

fn p_ref(ui: &Ui) -> &egui::Painter {
    ui.painter()
}

fn net_action_button(
    ui: &mut Ui,
    id_key: impl std::hash::Hash + std::fmt::Debug,
    glyph: Option<&'static str>,
    label: &str,
    variant: ButtonVariant,
    tokens: &ShellTokens,
) -> egui::Response {
    net_button(
        ui,
        ui.scope_id().with(id_key),
        glyph,
        label,
        label,
        label,
        variant,
        false,
        false,
        tokens,
        crate::motion::reduced(ui.ctx()),
    )
}

fn net_error_banner(
    ui: &mut Ui,
    title: &str,
    detail: &str,
    tokens: &ShellTokens,
    actions: impl FnOnce(&mut Ui),
) {
    Frame::new()
        .fill(tokens.danger_bg)
        .stroke(Stroke::new(1.0, tokens.danger_border))
        .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 180.0).max(160.0));
                    if !title.is_empty() {
                        ui.label(
                            RichText::new(title)
                                .size(12.5)
                                .strong()
                                .color(tokens.danger_text),
                        );
                    }
                    if !detail.is_empty() {
                        ui.label(
                            RichText::new(detail)
                                .size(12.0)
                                .color(tokens.text_secondary),
                        );
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    actions(ui);
                });
            });
        });
}

fn busy_action_button(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    busy: bool,
    tokens: &ShellTokens,
) -> egui::Response {
    let busy_lbl = match label {
        "Sync all" => "Syncing",
        "Scan nearby" => "Scanning LAN",
        _ => label,
    };
    let done_lbl = match label {
        "Sync all" => "Synced",
        "Scan nearby" => "Scan done",
        _ => label,
    };
    net_button(
        ui,
        ui.scope_id().with(("net_busy_btn", label)),
        None,
        label,
        busy_lbl,
        done_lbl,
        variant,
        busy,
        false,
        tokens,
        crate::motion::reduced(ui.ctx()),
    )
}

fn section_header(
    ui: &mut Ui,
    title: &str,
    _description: &str,
    tokens: &ShellTokens,
    right_action: Option<(&str, &mut bool)>,
) {
    // One header rhythm for every Network section: 16px semibold
    // title on its own baseline, optional right-aligned primary
    // action. No description line (the page-level switcher already
    // carries the one-line summary), so headers never stack.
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
        .stroke(Stroke::new(if error { 1.5 } else { 1.0 }, stroke_col))
        .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            let iw = (width - 24.0).max(40.0);
            let te = egui::TextEdit::singleline(value)
                .frame(egui::Frame::NONE)
                .hint_text(RichText::new(hint).color(tokens.text_secondary))
                .password(password)
                .text_color(tokens.text_primary)
                .align(egui::Align2::LEFT_CENTER)
                .min_size(vec2(iw, 20.0))
                .desired_width(iw);
            let r = ui.add(te);
            if r.has_focus() {
                paint_focus_ring(ui, r.rect.expand2(vec2(10.0, 6.0)), NET_INPUT_RADIUS, tokens.accent);
            }
            inner_resp = Some(r);
        });
    inner_resp.expect("styled_input inner frame always runs")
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

#[path = "network_cards.rs"]
mod cards;

#[path = "network_netflix.rs"]
mod netflix;

fn section(ui: &mut Ui, state: &mut ShellState, tokens: &ShellTokens,
    textures: &mut LruTextureCache, action: &mut ShellAction, active: usize) {
    match active {
        1 => render_this_pc_server_section(ui, state, tokens, action),
        2 => render_transcoding_section(ui, state, tokens, action),
        3 => render_sync_play_section(ui, state, tokens, action),
        4 => {
            if !state.download_message.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(&state.download_message);
                    if state.downloading && ui.button("Pause download").clicked() { state.pause_download = true; }
                });
                ui.add_space(10.0);
            }
            render_connected_servers_section(ui, state, tokens, textures, action);
            ui.add_space(16.0);
            let avail_w = ui.available_width().max(260.0);
            if avail_w >= 760.0 {
                let gap = 16.0;
                let col_w = ((avail_w - gap) * 0.5).max(260.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        network_folders(ui, state, tokens, action);
                    });
                    ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        cards::rules(ui, state, tokens, action);
                    });
                });
            } else {
                network_folders(ui, state, tokens, action);
                ui.add_space(16.0);
                cards::rules(ui, state, tokens, action);
            }
        }
        _ => render_connect_server_section(ui, state, tokens, action),
    }
}

fn network_folders(ui: &mut Ui, state: &mut ShellState, t: &ShellTokens, action: &mut ShellAction) {
    section_card(ui, t, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Network folders")
                            .size(15.5)
                            .strong()
                            .color(t.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if net_action_button(
                            ui,
                            "nf_add_mount",
                            Some("folder-plus"),
                            "Browse",
                            ButtonVariant::Default,
                            t,
                        )
                        .clicked()
                        {
                            *action = ShellAction::AddFolderPicker;
                        }
                    });
                });
            });
        row_divider(ui, t);
        Frame::new()
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("SMB / SFTP / FTP / WebDAV").strong().size(13.).color(t.text_primary));
                ui.add_space(4.);
                let driver = if cfg!(windows) { "WinFsp" } else if cfg!(target_os="macos") { "macFUSE" } else { "FUSE" };
                ui.label(RichText::new(format!("Mount a configured rclone profile with {driver} read-only.")).size(12.).color(t.text_secondary));
                ui.add_space(12.);
                let mount_err = state.mount_status.to_lowercase().contains("fail")
                    || state.mount_status.to_lowercase().contains("error")
                    || state.mount_status.to_lowercase().contains("enter");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10., 8.);
                    let input_w = (ui.available_width() - 126.).clamp(140., 340.);
                    styled_input(ui, &mut state.mount_profile, "HomeNAS:Movies", input_w, false, t, mount_err);
                    if net_action_button(ui, "mount_connect", Some("plugs"), "Connect", ButtonVariant::Primary, t).clicked() {
                        let profile = state.mount_profile.trim().to_owned();
                        if profile.is_empty() {
                            state.mount_status = "Enter an rclone profile name (e.g. HomeNAS:Movies).".to_owned();
                        } else {
                            *action = ShellAction::MountProfile(profile);
                        }
                    }
                });
                if !state.mount_status.is_empty() {
                    ui.add_space(8.);
                    if mount_err {
                        net_error_banner(ui, "Mount error", &state.mount_status, t, |_| {});
                    } else {
                        status_badge(ui, &state.mount_status, StatusTone::Neutral, t);
                    }
                }
            });
        for (idx, (path, source)) in state.mount_sources.iter().enumerate() {
            row_divider(ui, t);
            Frame::new()
                .inner_margin(egui::Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10., 8.);
                        ui.label(RichText::new(source).color(t.text_primary));
                        status_badge(ui, "Mounted", StatusTone::Success, t);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if net_action_button(ui, ("mount_rm", idx), None, "Remove", ButtonVariant::Danger, t).clicked() {
                                *action = ShellAction::RemoveFolder(path.clone());
                            }
                            if net_action_button(ui, ("mount_re", idx), Some("arrows-clockwise"), "Reconnect", ButtonVariant::Default, t).clicked() {
                                *action = ShellAction::MountProfile(source.clone());
                            }
                        });
                    });
                });
        }
    });
}

pub fn render_servers_page(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    _local_and_remote_items: &[MediaItem],
    textures: &mut LruTextureCache,
    action: &mut ShellAction,
) {
    if let Some(section) = state.network_scroll_target.take() {
        state.network_active_section = if section == 5 { 4 } else { section.min(4) };
    }

    if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
        return netflix::render(ui, state, tokens, textures, action);
    }

    // Keep the persisted section IDs independent of display order.
    let sections = [
        (0, "Connect"),
        (4, "Servers & Sharing"),
        (1, "This PC"),
        (2, "Transcoding"),
        (3, "Sync Play"),
    ];
    let mut active = state.network_active_section.min(4);
    let scroll = crate::ui_helpers::slim_vscroll(ui, "network_dashboard", |ui| {
            let available = ui.available_width();
            let gutter = (available * 0.045).clamp(16.0, 48.0);
            let width = (available - 2.0 * gutter).clamp(1.0, 1180.0);
            ui.add_space(24.0);
            ui.horizontal_top(|ui| {
                ui.add_space((available - width) * 0.5);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    let title = RichText::new("Network").size(26.0).strong().color(tokens.text_primary);
                    let share_on = state.settings.valor_share.enabled;
                    let share_label = if share_on { "Sharing on" } else { "Sharing off" };
                    let share_tone = if share_on { StatusTone::Success } else { StatusTone::Neutral };
                    let has_sync_err = state
                        .server_status
                        .as_deref()
                        .is_some_and(|s| s.to_lowercase().contains("fail") || s.to_lowercase().contains("error"));
                    let reduce = crate::motion::reduced(ui.ctx());
                    let actions = |ui: &mut Ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        if net_button(ui, ui.scope_id().with("std_hdr_share"), Some("folder-plus"), "Share media", "Share media", "Shared", ButtonVariant::Primary, false, false, tokens, reduce).clicked() {
                            state.open_share_modal("folder", "");
                        }
                        if net_button(ui, ui.scope_id().with("std_hdr_sync"), Some("arrows-clockwise"), "Sync all", "Syncing", "Synced", ButtonVariant::Default, state.network_syncing_all, has_sync_err, tokens, reduce).clicked()
                            && !state.network_syncing_all {
                            state.network_syncing_all = true;
                            *action = ShellAction::SyncAllServers;
                        }
                        if net_button(ui, ui.scope_id().with("std_hdr_scan"), Some("screencast"), "Scan nearby", "Scanning LAN", "Scan done", ButtonVariant::Default, state.network_scanning_lan, false, tokens, reduce).clicked()
                            && !state.network_scanning_lan {
                            request_lan_scan(state);
                            *action = ShellAction::DiscoverValorPeers;
                        }
                        if net_action_button(ui, "std_hdr_stream", Some("cloud"), "Open stream", ButtonVariant::Default, tokens).clicked() {
                            *action = ShellAction::OpenNetworkStreamDialog;
                        }
                    };
                    if width >= 760.0 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.label(title);
                            status_badge(ui, share_label, share_tone, tokens);
                            ui.with_layout(Layout::right_to_left(Align::Center), actions);
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.label(title);
                            status_badge(ui, share_label, share_tone, tokens);
                        });
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            if net_action_button(ui, "std_hdr_stream_w", Some("cloud"), "Open stream", ButtonVariant::Default, tokens).clicked() {
                                *action = ShellAction::OpenNetworkStreamDialog;
                            }
                            if net_button(ui, ui.scope_id().with("std_hdr_scan_w"), Some("screencast"), "Scan nearby", "Scanning LAN", "Scan done", ButtonVariant::Default, state.network_scanning_lan, false, tokens, reduce).clicked()
                                && !state.network_scanning_lan {
                                request_lan_scan(state);
                                *action = ShellAction::DiscoverValorPeers;
                            }
                            if net_button(ui, ui.scope_id().with("std_hdr_sync_w"), Some("arrows-clockwise"), "Sync all", "Syncing", "Synced", ButtonVariant::Default, state.network_syncing_all, has_sync_err, tokens, reduce).clicked()
                                && !state.network_syncing_all {
                                state.network_syncing_all = true;
                                *action = ShellAction::SyncAllServers;
                            }
                            if net_button(ui, ui.scope_id().with("std_hdr_share_w"), Some("folder-plus"), "Share media", "Share media", "Shared", ButtonVariant::Primary, false, false, tokens, reduce).clicked() {
                                state.open_share_modal("folder", "");
                            }
                        });
                    }
                    ui.add_space(18.0);
                    render_status_strip(ui, state, tokens);
                    ui.add_space(8.0);

                    let tab_gap = 6.0_f32;
                    let tab_w = if width >= 540.0 {
                        ((width - tab_gap * 4.0) / 5.0).clamp(96.0, 124.0)
                    } else {
                        104.0
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(tab_gap, tab_gap);
                        for (id, label) in sections {
                            let selected = active == id;
                            let color = if selected { tokens.text_primary } else { tokens.text_secondary };
                            let tab = egui::Button::new(RichText::new(label).size(13.5).color(color))
                                .min_size(vec2(tab_w, NET_BTN_H))
                                .fill(if selected { tokens.accent.gamma_multiply(0.16) } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
                                .corner_radius(NET_BTN_RADIUS);
                            let response = ui.add(tab).on_hover_cursor(CursorIcon::PointingHand);
                            if selected {
                                ui.painter().hline(response.rect.x_range(),
                                    response.rect.bottom() - 1.5, Stroke::new(2.0, tokens.accent));
                            }
                            if response.clicked() {
                                active = id;
                                state.network_active_section = id;
                            }
                        }
                    });
                    let (line_r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                    ui.painter().hline(
                        line_r.x_range(),
                        line_r.center().y,
                        Stroke::new(1.0, tokens.card_border),
                    );
                    ui.add_space(18.0);

                    let (opacity, dy) = crate::ui_helpers::arke_cue_transition(ui,
                        egui::Id::unique("network_section_transition"), active, state.settings_reduce_motion);
                    ui.scope(|ui| {
                        ui.set_opacity(opacity);
                        ui.add_space(dy);
                        section(ui, state, tokens, textures, action, active);
                    });
                    ui.add_space(40.);
                });
            });
        });
    let _ = scroll;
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

    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let stat_primary = if is_on {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                };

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

                // Header row: Local Valor Server title + color-only status badge + Start/Stop action.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(
                        RichText::new("Local Valor Server")
                            .size(16.5)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    let listening = is_on && state.share_server_url.is_some();
                    let (status_txt, status_tone) = if !is_on {
                        ("Stopped", StatusTone::Neutral)
                    } else if !listening {
                        ("Not listening", StatusTone::Warning)
                    } else if state.settings.valor_share.private_sharing {
                        ("Running · Private", StatusTone::Success)
                    } else if state.settings.valor_share.rules.is_empty() {
                        ("Running · No media shared", StatusTone::Warning)
                    } else {
                        ("Running · X25519 Encrypted", StatusTone::Success)
                    };
                    status_badge(ui, status_txt, status_tone, tokens);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if is_on {
                            if net_action_button(ui, "pc_stop_srv", None, "Stop server", ButtonVariant::Danger, tokens).clicked() {
                                if state.share_clients_connected > 0 || total_streams > 0 {
                                    state.network_confirm_stop_open = true;
                                } else {
                                    state.settings.valor_share.enabled = false;
                                    *action = ShellAction::SaveValorShareSettings;
                                }
                            }
                        } else if net_action_button(ui, "pc_start_srv", Some("play"), "Start server", ButtonVariant::Primary, tokens).clicked() {
                            state.settings.valor_share.enabled = true;
                            *action = ShellAction::SaveValorShareSettings;
                        }
                    });
                });

                ui.add_space(16.0);

                let stats = [
                    ("Recent Clients", state.share_clients_connected.to_string(), "desktop"),
                    ("Active Streams", total_streams.to_string(), "film-strip"),
                    ("Outgoing Bitrate", format!("{:.1} Mbps", state.share_outgoing_mbps), "cloud"),
                ];
                ui.columns(3, |cols| {
                    for (col, (label, value, icon)) in cols.iter_mut().zip(stats) {
                        let w = col.available_width();
                        let (rect, _) = col.allocate_exact_size(vec2(w, 68.), Sense::hover());
                        col.painter().rect(
                            rect,
                            CornerRadius::same(12),
                            tokens.field_fill,
                            Stroke::new(1.0, tokens.card_border),
                            StrokeKind::Inside,
                        );
                        col.painter().text(rect.min + vec2(14., 18.), Align2::LEFT_CENTER,
                            label, FontId::proportional(12.), tokens.text_secondary);
                        col.painter().text(rect.min + vec2(14., 44.), Align2::LEFT_CENTER,
                            value, FontId::proportional(20.), stat_primary);
                        if w >= 135. {
                            crate::icons::paint_asset(col.painter(), Rect::from_center_size(
                                rect.right_center() - vec2(24., 0.), vec2(20., 20.)), icon, tokens.text_secondary);
                        }
                    }
                });

                // LAN addresses as copyable pills on their own row (no dots).
                ui.add_space(14.0);
                if !lan_urls.is_empty() {
                    ui.label(
                        RichText::new("LAN Addresses")
                            .size(11.5)
                            .strong()
                            .color(tokens.text_secondary),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        for (idx, url) in lan_urls.iter().enumerate() {
                            Frame::new()
                                .fill(tokens.control_track)
                                .stroke(Stroke::new(1.0, tokens.card_border))
                                .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
                                .inner_margin(egui::Margin::symmetric(12, 7))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let shown_url =
                                            crate::ui_helpers::truncate_text_exact(
                                                ui.painter(),
                                                url,
                                                FontId::new(12.0, FontFamily::Monospace),
                                                (ui.available_width() - 40.0).max(120.0),
                                            );
                                        ui.label(
                                            RichText::new(shown_url)
                                                .font(FontId::new(12.0, FontFamily::Monospace))
                                                .color(tokens.text_primary),
                                        );
                                        if paint_copy_icon_btn(
                                            ui,
                                            egui::Id::unique(("net_iface_copy", idx)),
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
                                });
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("Start the server to publish encrypted LAN addresses for nearby Valor peers.")
                            .size(12.5)
                            .color(tokens.text_tertiary),
                    );
                }

                if state.network_confirm_stop_open {
                    ui.add_space(12.0);
                    net_error_banner(
                        ui,
                        "Active streams will disconnect",
                        &format!(
                            "{} client(s) / {} active stream(s) will be disconnected. Stop server?",
                            state.share_clients_connected, total_streams
                        ),
                        tokens,
                        |ui| {
                            if net_action_button(ui, "pc_confirm_stop", None, "Confirm stop", ButtonVariant::Danger, tokens).clicked() {
                                state.network_confirm_stop_open = false;
                                state.settings.valor_share.enabled = false;
                                *action = ShellAction::SaveValorShareSettings;
                            }
                            if net_action_button(ui, "pc_cancel_stop", None, "Cancel", ButtonVariant::Default, tokens).clicked() {
                                state.network_confirm_stop_open = false;
                            }
                        },
                    );
                }
            });

    });
    ui.add_space(14.);
    let columns = if ui.available_width() >= 690. { 2 } else { 1 };
    ui.columns(columns, |cols| {
        section_card(&mut cols[0], tokens, |ui| {
            Frame::new().inner_margin(egui::Margin::symmetric(20, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Server identity").strong().size(16.).color(tokens.text_primary));
                ui.add_space(14.);
                ui.label(RichText::new("Server name").size(12.).color(tokens.text_secondary));
                ui.add_space(5.);
                let name = styled_input(ui, &mut state.settings.valor_share.server_name,
                    "My PC", ui.available_width() - 2., false, tokens, false);
                if name.lost_focus() || (name.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                    name.surrender_focus();
                    *action = ShellAction::SaveValorShareSettings;
                }
                ui.add_space(14.);
                ui.label(RichText::new("Listening port").size(12.).color(tokens.text_secondary));
                ui.add_space(5.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 5.);
                    let port = styled_input(ui, &mut state.network_port_input, "9472",
                        (ui.available_width() - 104.).clamp(78., 200.), false, tokens, state.network_port_error.is_some());
                    let enter = (port.has_focus() || port.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
                    if net_action_button(ui, "pc_save_port", None, "Save", ButtonVariant::Default, tokens).clicked() || enter {
                        port.surrender_focus();
                        match validate_port(&state.network_port_input) {
                            Ok(port) => {
                                state.network_port_error = None;
                                state.settings.valor_share.port = port;
                                *action = ShellAction::SaveValorShareSettings;
                                state.status_toast = Some((format!("Server settings saved (port {port})"), std::time::Instant::now()));
                            }
                            Err(err) => state.network_port_error = Some(err),
                        }
                    }
                });
                if let Some(err) = &state.network_port_error {
                    ui.add_space(6.);
                    ui.label(RichText::new(err).size(12.).color(tokens.danger_text));
                } else {
                    ui.add_space(6.);
                    ui.label(RichText::new("Recommended port: 9472 (range 1024–65535).").size(11.5).color(tokens.text_tertiary));
                }
            });
        });
        if columns == 1 { cols[0].add_space(12.); }
        section_card(&mut cols[columns - 1], tokens, |ui| {
            Frame::new().inner_margin(egui::Margin::symmetric(20, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Access & startup").strong().size(16.).color(tokens.text_primary));
                ui.add_space(8.);
                let prefs = &mut state.settings.valor_share;
                for (id, label, value) in [
                    ("net_compat", "Auto-detect media clients", &mut prefs.client_compatibility),
                    ("net_private_sharing", "Private sharing", &mut prefs.private_sharing),
                    ("net_run_in_background", "Run in background", &mut prefs.run_in_background),
                    ("net_start_at_sign_in", "Start at sign-in", &mut prefs.start_at_sign_in),
                ] {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.), Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(label).size(13.).color(tokens.text_primary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if toggle(ui, egui::Id::unique(id), value, label, tokens).changed() {
                                *action = ShellAction::SaveValorShareSettings;
                            }
                        });
                    });
                }
                ui.add_space(8.);
                row_divider(ui, tokens);
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8., 8.);
                    if state.settings.valor_share.client_compatibility {
                        if let Some((index, rule)) = state
                            .settings
                            .valor_share
                            .rules
                            .iter()
                            .enumerate()
                            .find(|(_, r)| r.enabled && !r.one_play_only && r.access_mode == "password" && !r.password.is_empty())
                        {
                            if net_action_button(ui, ("pc_copy_plex", index), None, "Copy Plex Token", ButtonVariant::Default, tokens).clicked() {
                                *action = ShellAction::CopyPlexToken(index, rule.id.clone());
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if net_action_button(ui, "pc_quit_valor", None, "Quit Valor", ButtonVariant::Danger, tokens).clicked() {
                            *action = ShellAction::QuitApplication;
                        }
                    });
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
    section_card(ui, tokens, |ui| {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Encoder & Stream Quality")
                        .size(16.0)
                        .strong()
                        .color(tokens.text_primary),
                );
                ui.add_space(14.0);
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
                            egui::Id::unique("net_tx_max_res"),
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
                            egui::Id::unique("net_tx_max_br"),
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
                        let hw_ready = state.available_encoders.nvenc
                            || state.available_encoders.qsv
                            || state.available_encoders.amf
                            || state.available_encoders.mf
                            || state.available_encoders.videotoolbox;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                RichText::new("Video encoder")
                                    .size(13.0)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
                            status_badge(
                                ui,
                                if hw_ready { "GPU ready" } else { "CPU fallback" },
                                if hw_ready { StatusTone::Success } else { StatusTone::Neutral },
                                tokens,
                            );
                        });
                        ui.add_space(6.0);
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
                            opts.push(("software", "CPU (x264)"));
                        }
                        let cur = opts
                            .iter()
                            .find(|(code, _)| {
                                code.eq_ignore_ascii_case(&state.settings.valor_share.stream_encoder)
                            })
                            .map(|(_, lbl)| *lbl)
                            .unwrap_or("Auto");
                        let labels: Vec<&str> = opts.iter().map(|(_, lbl)| *lbl).collect();
                        let w = ui.available_width().clamp(160.0, 220.0);
                        if let Some(i) = cnx_select(
                            ui,
                            egui::Id::unique("net_tx_encoder"),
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
                    egui::Id::unique("net_tx_stream_method"),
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
                    egui::Id::unique("net_tx_force_sdr"),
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
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Active Transcode Session")
                            .size(15.5)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if state.available_encoders.x264 {
                            status_badge(ui, "x264 Standby", StatusTone::Neutral, tokens);
                        }
                        if state.available_encoders.nvenc {
                            status_badge(ui, "NVENC OK", StatusTone::Success, tokens);
                        } else if state.available_encoders.videotoolbox {
                            status_badge(ui, "VideoToolbox OK", StatusTone::Success, tokens);
                        } else if state.available_encoders.qsv {
                            status_badge(ui, "QSV OK", StatusTone::Success, tokens);
                        }
                    });
                });
                ui.add_space(12.0);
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
                                    status_badge(ui, "LIVE STREAM", StatusTone::Danger, tokens);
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
                                    RichText::new(if state.share_clients_connected > 0 {
                                        "Client activity detected · No video streaming"
                                    } else {
                                        "No active outgoing stream"
                                    })
                                        .size(13.5)
                                        .strong()
                                        .color(tokens.text_secondary),
                                );
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new("Signing in and browsing count as client activity. Stream details appear when a device requests video.")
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
                                let (w_fill, w_border, w_fg) = tone_colors(StatusTone::Warning, tokens);
                                Frame::new()
                                    .fill(w_fill)
                                    .stroke(Stroke::new(1.0, w_border))
                                    .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
                                    .inner_margin(egui::Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                RichText::new("HDR source is going out without SDR tone-mapping — enable Force SDR tone-mapping if colors look washed out.")
                                                    .size(12.0)
                                                    .color(w_fg),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if net_action_button(ui, "tx_enable_sdr", None, "Enable SDR", ButtonVariant::Default, tokens).clicked() {
                                                    state.settings.cast.force_sdr = true;
                                                    state.settings.valor_share.stream_force_sdr = true;
                                                    *action = ShellAction::SaveTranscodeSettings;
                                                }
                                            });
                                        });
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
    let total_w = ui.available_width().max(260.0);
    let two_col = total_w >= 720.0;
    let col_gap = 18.0;
    let left_w = if two_col { ((total_w - col_gap) * 0.56).max(260.0) } else { total_w };
    let right_w = if two_col { total_w - col_gap - left_w } else { total_w };

    let render_room_panel = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        section_card(ui, tokens, |ui| {
            Frame::new().inner_margin(egui::Margin::symmetric(20, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                if let Some(room) = &state.active_sync_room {
                    ui.horizontal_wrapped(|ui| {
                        Frame::new()
                            .fill(tokens.soft_accent)
                            .stroke(Stroke::new(1.0, tokens.accent.gamma_multiply(0.45)))
                            .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
                            .inner_margin(egui::Margin::symmetric(14, 7))
                            .show(ui, |ui| {
                                ui.label(RichText::new(&room.room_code).monospace().size(19.).strong().color(tokens.text_primary));
                            });
                        status_badge(
                            ui,
                            if room.is_host { "Hosting · Synced" } else { "Guest · Synced" },
                            StatusTone::Success,
                            tokens,
                        );
                        if net_action_button(ui, "sync_copy_code", None, "Copy code", ButtonVariant::Default, tokens).clicked() {
                            ui.ctx().copy_text(room.room_code.clone());
                            state.status_toast = Some(("Room code copied".into(), std::time::Instant::now()));
                        }
                        if ui.available_width() < 120. { ui.end_row(); }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if net_action_button(ui, "sync_leave_room", None, "Leave room", ButtonVariant::Danger, tokens).clicked() {
                                *action = ShellAction::LeaveSyncPlay;
                            }
                        });
                    });
                    ui.add_space(4.);
                    Frame::new()
                        .fill(tokens.field_fill)
                        .stroke(Stroke::new(1.0, tokens.card_border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(38., 38.), Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(NET_INPUT_RADIUS), tokens.accent);
                                crate::icons::paint_asset(ui.painter(), r.shrink(10.), if room.is_playing { "play" } else { "pause" }, tokens.text_on_accent);
                                ui.vertical(|ui| {
                                    let title = if room.title.is_empty() { "Waiting for playback" } else { room.title.as_str() };
                                    ui.add(egui::Label::new(RichText::new(title).strong().size(15.5)).truncate());
                                    let role = if room.is_host { "Hosting" } else { "Guest" };
                                    let status = if room.title.is_empty() {
                                        role.into()
                                    } else {
                                        format!("{}  |  {}  |  {}", role, if room.is_playing { "Playing" } else { "Paused" }, format_clock(room.position_secs))
                                    };
                                    ui.label(RichText::new(status).size(12.).color(tokens.text_secondary));
                                });
                            });
                        });
                    ui.add_space(2.);
                    ui.label(RichText::new(format!("Participants  |  {}", room.participants.len())).size(13.).strong());
                    ui.horizontal_wrapped(|ui| {
                        for participant in &room.participants {
                            let initial = participant
                                .chars()
                                .next()
                                .unwrap_or('?')
                                .to_ascii_uppercase()
                                .to_string();
                            Frame::new()
                                .fill(tokens.field_fill)
                                .stroke(Stroke::new(1.0, tokens.card_border))
                                .corner_radius(CornerRadius::same(NET_BTN_RADIUS))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(ui, |ui| ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    let (av_r, _) =
                                        ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                                    ui.painter()
                                        .rect_filled(av_r, CornerRadius::same(7), tokens.accent);
                                    ui.painter().text(
                                        av_r.center(),
                                        Align2::CENTER_CENTER,
                                        initial,
                                        FontId::new(12.0, FontFamily::Proportional),
                                        Color32::WHITE,
                                    );
                                    ui.label(
                                        RichText::new(participant)
                                            .size(13.0)
                                            .color(tokens.text_primary),
                                    );
                                }));
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Active Sync Play Room").size(16.5).strong().color(tokens.text_primary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            status_badge(ui, "Standby", StatusTone::Neutral, tokens);
                        });
                    });
                    ui.label(RichText::new("No active room yet. Create a new room or enter a friend's room code to watch together in frame-accurate sync.").size(13.).color(tokens.text_secondary));
                }

                ui.add_space(4.);
                row_divider(ui, tokens);
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("iPhone Companion Remote").size(13.5).strong().color(tokens.text_primary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        toggle(
                            ui,
                            egui::Id::unique("sync_companion_toggle"),
                            &mut state.companion_enabled,
                            "Allow iPhone remote control",
                            tokens,
                        );
                    });
                });
                if !state.settings.valor_share.enabled {
                    ui.label(RichText::new("Enable sharing on This PC to pair an iPhone remote.").size(12.).color(tokens.text_tertiary));
                } else if state.companion_enabled {
                    ui.horizontal_wrapped(|ui| {
                        Frame::new()
                            .fill(tokens.field_fill)
                            .stroke(Stroke::new(1.0, tokens.card_border))
                            .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
                            .inner_margin(egui::Margin::symmetric(12, 7))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("Control PIN: {}", state.companion_pin))
                                        .font(FontId::new(13.0, FontFamily::Monospace))
                                        .color(tokens.text_primary),
                                );
                            });
                        if net_action_button(ui, "sync_change_pin", None, "Change code", ButtonVariant::Default, tokens).clicked() {
                            state.companion_pin.clear();
                        }
                    });
                    ui.label(RichText::new("Only share this PIN with people allowed to control playback.").size(12.).color(tokens.text_secondary));
                }
            });
        });
    };

    let render_join_panel = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        section_card(ui, tokens, |ui| {
            Frame::new().inner_margin(egui::Margin::symmetric(20, 18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(10., 10.);
                ui.label(RichText::new("Watch together").size(16.5).strong().color(tokens.text_primary));
                ui.label(RichText::new("Enter the host’s room code to sync playback across Valor peers on your LAN.").size(13.).color(tokens.text_secondary));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                    let has_err = state.network_sync_room_error.is_some();
                    let input_w = (ui.available_width() - 120.0).clamp(130.0, 220.0);
                    let input = styled_input(
                        ui,
                        &mut state.sync_room_join_code,
                        "Room code (4–8 chars)",
                        input_w,
                        false,
                        tokens,
                        has_err,
                    );
                    let join_resp = net_action_button(ui, "sync_join_room", Some("play"), "Join room", ButtonVariant::Primary, tokens);
                    if join_resp.clicked() || (input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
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
                });
                if let Some(err) = state.network_sync_room_error.clone() {
                    net_error_banner(ui, "Unable to join room", &err, tokens, |ui| {
                        if net_action_button(ui, "sync_err_scan", Some("screencast"), "Scan nearby", ButtonVariant::Default, tokens).clicked() {
                            request_lan_scan(state);
                            *action = ShellAction::DiscoverValorPeers;
                        }
                    });
                }
                row_divider(ui, tokens);
                ui.label(RichText::new("Host New Session").size(14.).strong().color(tokens.text_primary));
                ui.horizontal_wrapped(|ui| {
                    if net_action_button(ui, "sync_create_room", Some("plus"), "Create room", ButtonVariant::Default, tokens)
                        .clicked()
                    {
                        state.network_sync_room_error = None;
                        *action = ShellAction::CreateSyncPlayRoom;
                    }
                    ui.label(RichText::new("Hosting enables sharing on this PC.").size(12.).color(tokens.text_secondary));
                });
            });
        });
    };

    if two_col {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = col_gap;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                render_room_panel(ui, state, action);
            });
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                ui.set_max_width(right_w);
                render_join_panel(ui, state, action);
            });
        });
    } else {
        render_room_panel(ui, state, action);
        ui.add_space(14.0);
        render_join_panel(ui, state, action);
    }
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
                        if net_action_button(ui, "srv_browse_back", Some("arrow-left"), "Back", ButtonVariant::Default, tokens).clicked() {
                            if state.network_folder.is_empty() {
                                state.network_browsing_server_id = None;
                            } else {
                                state.network_folder = state.network_folder.rsplit_once('/')
                                    .map(|(p, _)| p.to_owned()).unwrap_or_default();
                            }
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
            let mut folders = std::collections::BTreeMap::new();
            let mut items = Vec::new();
            for item in state.all_remote_items.iter().filter(|r| r.server_id == browsing_id) {
                if item.server_kind == "valor" {
                    let Some(rest) = item.folder_remainder(&state.network_folder) else { continue };
                    if !rest.is_empty() {
                        *folders.entry(rest.split('/').next().unwrap_or_default()).or_insert(0usize) += 1;
                        continue;
                    }
                }
                items.push(item);
            }
            if !state.network_folder.is_empty() {
                ui.label(RichText::new(state.network_folder.replace('/', "  /  ")).color(tokens.text_secondary));
            }
            let has_folders = !folders.is_empty();
            for (name, count) in folders {
                let label = format!("{name}    ·    {count} {}    ›", if count == 1 { "video" } else { "videos" });
                if ui.add_sized(vec2(ui.available_width(), 40.), egui::Button::new(label)
                    .fill(tokens.control_track).corner_radius(8)).clicked() {
                    if !state.network_folder.is_empty() { state.network_folder.push('/'); }
                    state.network_folder.push_str(name);
                }
            }

            Frame::new()
                .inner_margin(egui::Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let syncing = state.network_syncing_all || state.network_syncing_server_id.as_ref() == Some(&browsing_id);
                    if items.is_empty() && !has_folders && syncing {
                        crate::motion::skeleton_grid(ui, state.settings_reduce_motion);
                    } else if items.is_empty() && !has_folders {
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
                            let row_rect = Rect::from_min_size(ui.cursor().min, vec2(avail,224.));
                            if !ui.is_rect_visible(row_rect) {
                                ui.allocate_space(row_rect.size());
                                ui.add_space(12.);
                                continue;
                            }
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
                                    if !ui.is_rect_visible(card_r) { continue; }
                                    let card_r = crate::motion::reveal(ui, card_r);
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
                                        if resp.clicked() { crate::motion::origin(ui.ctx(), poster_r, Some(tex)); }
                                        ui.painter().image(
                                            tex.id(),
                                            poster_r,
                                            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                        if state.settings.skin_id.eq_ignore_ascii_case("netflix") {
                                            let background = tex.clone();
                                            let info = item.series_name.as_deref()
                                                .and_then(|name| state.tmdb_series_cache.get(&crate::shell_state::ShellState::tmdb_cache_key(name)))
                                                .or_else(|| state.tmdb_library_details.get(&item.fingerprint));
                                            let logo = crate::title_art::load_logo(ui.ctx(), state.movie_logos.as_ref(), textures, info);
                                            crate::title_art::paint(ui.painter(), poster_r, Some(&background), logo.as_ref(), "", 0.);
                                        }
                                    } else if syncing || (thumb_path.is_some() && textures.pending()) {
                                        crate::motion::skeleton(ui, poster_r, state.settings_reduce_motion);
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
                                        short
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
                                    if item.server_kind == "valor" {
                                        resp.context_menu(|ui| {
                                            if ui.add_enabled(!state.downloading, egui::Button::new("Save offline…")).clicked() {
                                                *action = ShellAction::Download(item.server_id.clone(), item.fingerprint.clone());
                                                ui.close();
                                            }
                                        });
                                    }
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

    cards::servers(ui, state, tokens, action);
}

fn render_status_strip(ui: &mut Ui, state: &ShellState, tokens: &ShellTokens) {
    let cached = state.all_remote_items.len();
    let server_on = state.settings.valor_share.enabled;
    let scan_value = if state.network_last_scan_at.is_some() || state.network_lan_scan_done {
        let mut v = state.network_last_scan_peers.to_string();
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
        "—".to_string()
    };
    let cells: [(&str, String, Color32); 4] = [
        (
            "Saved servers",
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
            "Devices last found",
            scan_value,
            tokens.text_primary,
        ),
        ("Cached items", cached.to_string(), tokens.text_primary),
    ];
    // One quiet strip instead of four floating mini-cards: a single
    // card_fill surface, hairline dividers between cells, same
    // responsive wrapping as before (4 -> 2 -> stacked) but cells
    // share one bordered row instead of each wearing its own accent
    // ring. Values truncate to their cell.
    let avail = ui.available_width().max(120.0);
    let cols = if avail >= 620. { 4 } else if avail >= 340. { 2 } else { 1 };
    let gap = 10.;
    let cell_w = (avail - 30.0 - 29.0 * (cols - 1) as f32) / cols as f32;
    for row in cells.chunks(cols) {
        Frame::new()
            .fill(tokens.card_fill)
            .stroke(Stroke::new(1., tokens.card_border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(avail - 30.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (i, (label, value, color)) in row.iter().enumerate() {
                        if i > 0 {
                            // vertical hairline between cells
                            let (vr, _) = ui.allocate_exact_size(vec2(1.0, 34.0), Sense::hover());
                            ui.painter().vline(
                                vr.center().x,
                                vr.y_range(),
                                Stroke::new(1.0, tokens.row_divider),
                            );
                            ui.add_space(14.0);
                        }
                        ui.vertical(|ui| {
                            ui.set_width(cell_w);
                            ui.label(RichText::new(*label).size(11.).color(tokens.text_secondary));
                            ui.add_space(3.);
                            let shown_value = crate::ui_helpers::truncate_text_exact(
                                ui.painter(), value,
                                FontId::new(15.0, FontFamily::Proportional),
                                cell_w,
                            );
                            ui.label(RichText::new(shown_value).size(15.).strong().color(*color));
                        });
                        if i + 1 < row.len() {
                            ui.add_space(14.0);
                        }
                    }
                });
            });
        ui.add_space(gap);
    }
}

fn render_connect_server_section(
    ui: &mut Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let total_w = ui.available_width().max(260.0);
    let netflix = state.settings.skin_id.eq_ignore_ascii_case("netflix");
    let two_col = total_w >= 740.0;
    let col_gap = 20.0;
    let col_w = if two_col {
        ((total_w - col_gap) * 0.5).max(260.0)
    } else {
        total_w
    };
    let left_w = if netflix && two_col { (total_w - col_gap) * 0.58 } else { col_w };
    let right_w = if two_col { total_w - col_gap - left_w } else { col_w };

    let render_connect_form = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        section_card(ui, tokens, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let kinds = ["valor", "jellyfin", "plex"];
                    let kind_idx = kinds
                        .iter()
                        .position(|k| *k == state.server_form_kind)
                        .unwrap_or(0);
                    ui.label(
                        RichText::new("Connect a Source")
                            .strong()
                            .size(17.5)
                            .color(tokens.text_primary),
                    );
                    ui.add_space(12.0);
                    let proto_labels = ["Valor Peer", "Jellyfin", "Plex"];
                    let w = ui.available_width();
                    let (strip, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
                    ui.painter().rect(
                        strip,
                        CornerRadius::same(NET_BTN_RADIUS),
                        tokens.field_fill,
                        Stroke::new(1.0, tokens.card_border),
                        StrokeKind::Inside,
                    );
                    let seg_w = (w - 8.0) / 3.0;
                    for (i, label) in proto_labels.iter().enumerate() {
                        let r = Rect::from_min_size(strip.min + vec2(4.0 + i as f32 * seg_w, 4.0), vec2(seg_w, 30.0));
                        let active_seg = kind_idx == i;
                        if active_seg {
                            ui.painter().rect(
                                r,
                                CornerRadius::same(8),
                                tokens.soft_accent,
                                Stroke::new(1.0, tokens.accent.gamma_multiply(0.75)),
                                StrokeKind::Inside,
                            );
                        }
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            *label,
                            FontId::proportional(13.0),
                            if active_seg { tokens.text_primary } else { tokens.text_secondary },
                        );
                        if ui.interact(r, ui.scope_id().with(("server_type", i)), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.server_form_kind = kinds[i].into();
                            state.network_connect_error = None;
                        }
                    }

                    ui.add_space(14.0);

                    let fw = ui.available_width().max(180.0);
                    let stacked = fw < 358.0;
                    let half_w = if stacked {
                        fw
                    } else {
                        ((fw - 18.0) * 0.5).max(120.0)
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
                                    RichText::new(format!("Connection failed  |  {err}"))
                                        .size(11.5)
                                        .color(tokens.danger_text),
                                );
                            }
                        });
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
                    });

                    ui.add_space(12.0);

                    if state.server_form_kind == "valor" {
                        ui.label(RichText::new("Sign in only for protected folders.")
                            .size(12.).color(tokens.text_secondary));
                        ui.add_space(6.);
                    }
                    if state.server_form_kind == "plex" {
                        ui.label(
                            RichText::new("X-Plex-Token *")
                                .size(12.5)
                                .color(tokens.text_secondary),
                        );
                        ui.add_space(4.0);
                        let tok_err = state
                            .network_connect_error
                            .as_deref()
                            .is_some_and(|e| e.to_lowercase().contains("token"));
                        styled_input(
                            ui,
                            &mut state.server_form_token,
                            "Paste Plex token",
                            half_w,
                            true,
                            tokens,
                            tok_err,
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

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        let busy = state.network_connecting_server;
                        let failed = state.network_connect_error.is_some();
                        let reduce = crate::motion::reduced(ui.ctx());
                        if net_button(
                            ui,
                            ui.scope_id().with("connect_submit_btn"),
                            Some("plugs"),
                            "Connect & sync server",
                            "Connecting",
                            "Connected",
                            ButtonVariant::Primary,
                            busy,
                            failed,
                            tokens,
                            reduce,
                        )
                        .clicked()
                            && !busy
                        {
                            match validate_server_url(&state.server_form_url) {
                                Ok(url) => {
                                    if state.server_form_kind == "plex"
                                        && state.server_form_token.trim().is_empty()
                                    {
                                        state.network_connect_error =
                                            Some("X-Plex-Token is required for Plex servers.".to_string());
                                    } else {
                                        state.server_form_url = url;
                                        state.network_connect_error = None;
                                        state.network_connecting_server = true;
                                        *action = ShellAction::ConnectNewServer;
                                    }
                                }
                                Err(err) => {
                                    state.network_connect_error = Some(err);
                                }
                            }
                        }
                        if net_action_button(
                            ui,
                            "connect_open_stream",
                            Some("cloud"),
                            "Open stream / Magnet",
                            ButtonVariant::Default,
                            tokens,
                        )
                        .clicked()
                        {
                            *action = ShellAction::OpenNetworkStreamDialog;
                        }
                    });
                });
        });
    };

    let render_connect_status = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        if let Some(err) = state.network_connect_error.clone() {
            ui.add_space(12.0);
            net_error_banner(ui, "Connection failed", &err, tokens, |ui| {
                let retry_busy = state.network_connecting_server;
                let reduce = crate::motion::reduced(ui.ctx());
                if net_action_button(ui, "conn_err_clear", None, "Dismiss", ButtonVariant::Default, tokens).clicked() {
                    state.network_connect_error = None;
                }
                if net_button(
                    ui,
                    ui.scope_id().with("conn_err_retry"),
                    Some("arrows-clockwise"),
                    "Retry",
                    "Connecting",
                    "Connected",
                    ButtonVariant::Primary,
                    retry_busy,
                    false,
                    tokens,
                    reduce,
                )
                .clicked()
                    && !retry_busy
                {
                    if let Ok(url) = validate_server_url(&state.server_form_url) {
                        state.server_form_url = url;
                        state.network_connect_error = None;
                        state.network_connecting_server = true;
                        *action = ShellAction::ConnectNewServer;
                    }
                }
            });
        } else if let Some(ref st) = state.server_status {
            if !st.starts_with("Error:") {
                let is_ok = st == "Connected!";
                ui.add_space(12.0);
                let (fill, border, fg) = tone_colors(
                    if is_ok { StatusTone::Success } else { StatusTone::Neutral },
                    tokens,
                );
                Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, border))
                    .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(st).size(12.5).strong().color(fg));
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
                            RichText::new("Nearby devices")
                                .size(if netflix { 19. } else { 14.5 })
                                .strong()
                                .color(tokens.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if state.network_scanning_lan {
                                status_badge(ui, "Scanning", StatusTone::Active, tokens);
                            } else if !unconnected_peers.is_empty() {
                                status_badge(
                                    ui,
                                    &format!("{} ready", unconnected_peers.len()),
                                    StatusTone::Success,
                                    tokens,
                                );
                            } else {
                                status_badge(ui, "LAN", StatusTone::Neutral, tokens);
                            }
                        });
                    });
                    ui.add_space(12.0);
                    if unconnected_peers.is_empty() {
                        let message = if state.network_scanning_lan {
                            "Devices will appear here as they respond."
                        } else if !state.discovered_valor_peers.is_empty() {
                            "All nearby devices are connected."
                        } else if state.network_lan_scan_done {
                            "No devices found. Check that sharing is enabled on the other PC."
                        } else {
                            "Use Scan nearby to find PCs running Valor on this network."
                        };
                        if netflix {
                            netflix::discovery(ui, state, tokens, action, message);
                        } else {
                            ui.label(RichText::new(message).size(13.0).color(tokens.text_secondary));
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
                                    .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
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
                                                    status_badge(
                                                        ui,
                                                        if peer.protected_count > 0 { "Protected" } else { "Ready" },
                                                        if peer.protected_count > 0 { StatusTone::Warning } else { StatusTone::Success },
                                                        tokens,
                                                    );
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
                                                        egui::Id::unique(("net_peer_copy", p_idx)),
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
                                                        "{} open  |  {} protected",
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
                                                    let this_err = this_is_form_url && state.network_connect_error.is_some();
                                                    let reduce = crate::motion::reduced(ui.ctx());
                                                    if net_button(
                                                        ui,
                                                        ui.scope_id().with(("peer_connect", &peer.base_url)),
                                                        Some("plugs"),
                                                        if this_is_form_url { "Connected" } else { "Connect" },
                                                        "Connecting",
                                                        "Connected",
                                                        if this_is_form_url {
                                                            ButtonVariant::Default
                                                        } else {
                                                            ButtonVariant::Primary
                                                        },
                                                        this_busy,
                                                        this_err,
                                                        tokens,
                                                        reduce,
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
                                    state.server_form_user.clear();
                                    state.server_form_pass.clear();
                                    state.server_form_token.clear();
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

    let render_saved_preview = |ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction| {
        if state.settings.media_servers.is_empty() {
            return;
        }
        ui.add_space(14.0);
        section_card(ui, tokens, |ui| {
            Frame::new()
                .inner_margin(egui::Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new("Connected Servers")
                                .size(15.5)
                                .strong()
                                .color(tokens.text_primary),
                        );
                        status_badge(
                            ui,
                            &state.settings.media_servers.len().to_string(),
                            StatusTone::Neutral,
                            tokens,
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if net_action_button(ui, "conn_manage_all", None, "Manage all", ButtonVariant::Default, tokens).clicked() {
                                state.network_active_section = 4;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    let servers_snapshot = state.settings.media_servers.clone();
                    for srv in servers_snapshot.iter().take(3) {
                        let count = state
                            .all_remote_items
                            .iter()
                            .filter(|r| r.server_id == srv.id)
                            .count();
                        let syncing = state.network_syncing_server_id.as_deref() == Some(&srv.id);
                        Frame::new()
                            .fill(tokens.field_fill)
                            .stroke(Stroke::new(1.0, tokens.card_border))
                            .corner_radius(CornerRadius::same(NET_INPUT_RADIUS))
                            .inner_margin(egui::Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(&srv.name).size(13.5).strong().color(tokens.text_primary));
                                        ui.label(
                                            RichText::new(format!(
                                                "{}  |  {}  |  {} items",
                                                srv.kind.to_uppercase(),
                                                srv.base_url,
                                                count
                                            ))
                                            .size(11.5)
                                            .color(tokens.text_secondary),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if net_action_button(ui, ("conn_srv_open", &srv.id), None, "Open", ButtonVariant::Default, tokens).clicked() {
                                            state.network_active_section = 4;
                                            state.network_folder.clear();
                                            state.network_browsing_server_id = Some(srv.id.clone());
                                            state.network_selected_remote_ids.clear();
                                        }
                                        let reduce = crate::motion::reduced(ui.ctx());
                                        if net_button(
                                            ui,
                                            ui.scope_id().with(("conn_srv_sync", &srv.id)),
                                            Some("arrows-clockwise"),
                                            "Sync",
                                            "Syncing",
                                            "Synced",
                                            ButtonVariant::Default,
                                            syncing,
                                            false,
                                            tokens,
                                            reduce,
                                        )
                                        .clicked()
                                            && !syncing
                                        {
                                            state.network_syncing_server_id = Some(srv.id.clone());
                                            *action = ShellAction::BrowseServer(srv.id.clone());
                                        }
                                        status_badge(
                                            ui,
                                            if syncing {
                                                "Syncing"
                                            } else if count > 0 || srv.last_seen_at > 0 {
                                                "Online"
                                            } else {
                                                "Saved"
                                            },
                                            if syncing {
                                                StatusTone::Active
                                            } else if count > 0 || srv.last_seen_at > 0 {
                                                StatusTone::Success
                                            } else {
                                                StatusTone::Neutral
                                            },
                                            tokens,
                                        );
                                    });
                                });
                            });
                        ui.add_space(6.0);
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
                    render_saved_preview(ui, state, action);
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
        render_saved_preview(ui, state, action);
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
    fn local_server_options_stack_only_when_narrow() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let tokens = ShellTokens::from_skin_id("netflix");
        for width in [370., 920.] {
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 900.))),
                ..Default::default()
            }, |ui| {
                render_this_pc_server_section(ui, &mut state, &tokens, &mut ShellAction::None);
            });
            out.textures_delta.clear();
            let pos = |label: &str| out.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.pos),
                _ => None,
            }).unwrap();
            let identity = pos("Server identity");
            let access = pos("Access & startup");
            if width < 690. {
                assert!(access.y > identity.y + 100.);
            } else {
                assert!(access.x > identity.x + 300. && (access.y - identity.y).abs() < 1.);
            }
        }
    }

    #[test]
    fn sync_room_shows_playback_and_keeps_stream_private() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.active_sync_room = Some(crate::shell_state::SyncPlayRoomState {
            host_base_url: "private-host".into(),
            room_code: "ABC123".into(),
            title: "Test video".into(),
            stream_url: "private-stream".into(),
            is_host: true,
            position_secs: 42.,
            is_playing: true,
            participants: vec!["Guest device".into()],
        });
        let mut out = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 440.))),
            ..Default::default()
        }, |ui| {
            render_sync_play_section(ui, &mut state, &ShellTokens::from_skin_id("netflix"), &mut ShellAction::None);
        });
        out.textures_delta.clear();
        let labels = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text()),
            _ => None,
        }).collect::<Vec<_>>().join(" ");
        for label in ["ABC123", "Copy code", "Leave room", "Test video", "Playing", "Guest device"] {
            assert!(labels.contains(label), "{labels}");
        }
        assert!(!labels.contains("private-"));
    }

    #[test]
    fn server_cards_keep_errors_and_rule_controls_visible() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.network_active_section = 4;
        state.settings.media_servers = vec![valor_core::settings::MediaServerConfig {
            id: "host".into(), name: "Test host".into(), kind: "valor".into(), ..Default::default()
        }];
        state.server_status = Some("Test host: Connection failed".into());
        state.settings.valor_share.rules = vec![valor_core::settings::ValorShareRule {
            id:"test".into(), label:"My folder".into(), enabled:true, ..Default::default()
        }];
        let mut textures = LruTextureCache::default();
        for enabled in [true, false] {
            state.settings.valor_share.rules[0].enabled = enabled;
            let mut out = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO,vec2(688.,720.))),
                ..Default::default()
            },|ui| render_servers_page(ui,&mut state,&ShellTokens::from_skin_id("netflix"),
                &[], &mut textures, &mut ShellAction::None));
            out.textures_delta.clear();
            for name in ["Test host", "Unavailable", "Open", "Sync", "My folder", if enabled {"Pause"} else {"Resume"}] {
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==name)), "{name}");
            }
        }
    }

    #[test]
    fn netflix_network_sections_fit_the_content_area() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let tokens = ShellTokens::from_skin_id("netflix");
        let mut textures = LruTextureCache::default();
        for width in [688., 940., 1280.] {
            for section in 0..=4 {
                state.network_active_section = section;
                let mut out = ctx.run_ui(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 524.))),
                    ..Default::default()
                }, |ui| {
                    render_servers_page(ui, &mut state, &tokens, &[], &mut textures, &mut ShellAction::None);
                });
                out.textures_delta.clear();
                for label in ["Network", "Servers", "Sync Play", "Share media", "Transcoding"] {
                    assert!(out.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(t)
                        if t.galley.text() == label && t.pos.x >= 0. && t.pos.x + t.galley.size().x <= width)),
                        "{label} at {width}, section {section}");
                }
            }
        }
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
            for section in 0..=4 {
                state.network_active_section = section;
                for scanning in [false, true] {
                    state.network_scanning_lan = scanning;
                    let mut out = ctx.run_ui(raw.clone(), |ui| {
                        render_servers_page(ui, &mut state, &tokens, &[], &mut textures, &mut action);
                    });
                    out.textures_delta.clear();
                    assert!(!out.shapes.is_empty());
                }
            }
        }
    }

    #[test]
    fn animated_network_button_runs_four_phases_and_error_recovery() {
        let ctx = egui::Context::default();
        let tokens = ShellTokens::from_skin_id("netflix");
        let id = egui::Id::unique("test_sync_anim_btn");
        let mut busy_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 120.0))),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| {
                net_button(
                    ui,
                    id,
                    Some("arrows-clockwise"),
                    "Sync all",
                    "Syncing",
                    "Synced",
                    ButtonVariant::Default,
                    true,
                    false,
                    &tokens,
                    false,
                );
            },
        );
        busy_out.textures_delta.clear();
        let busy_text: String = busy_out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(busy_text.contains("Syncing"), "{busy_text}");

        let mut done_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 120.0))),
                time: Some(1.3),
                ..Default::default()
            },
            |ui| {
                net_button(
                    ui,
                    id,
                    Some("arrows-clockwise"),
                    "Sync all",
                    "Syncing",
                    "Synced",
                    ButtonVariant::Default,
                    false,
                    false,
                    &tokens,
                    false,
                );
            },
        );
        done_out.textures_delta.clear();
        let done_text: String = done_out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(done_text.contains("Synced"), "{done_text}");

        let err_id = egui::Id::unique("test_sync_err_btn");
        for (time, busy) in [(2.0, true), (2.2, false)] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 120.0))),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    net_button(
                        ui,
                        err_id,
                        Some("arrows-clockwise"),
                        "Sync all",
                        "Syncing",
                        "Synced",
                        ButtonVariant::Default,
                        busy,
                        !busy,
                        &tokens,
                        false,
                    );
                },
            );
            out.textures_delta.clear();
            if !busy {
                let txt: String = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect();
                assert!(txt.contains("Retry"), "{txt}");
            }
        }
    }

    #[test]
    fn network_cards_and_header_omit_circular_status_dots() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        state.settings.valor_share.enabled = true;
        state.network_active_section = 4;
        state.settings.media_servers = vec![valor_core::settings::MediaServerConfig {
            id: "srv1".into(),
            name: "Studio Mac".into(),
            kind: "valor".into(),
            base_url: "http://192.168.1.18:9472".into(),
            last_seen_at: 100,
            ..Default::default()
        }];
        let mut textures = LruTextureCache::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024., 720.))),
                ..Default::default()
            },
            |ui| {
                render_servers_page(
                    ui,
                    &mut state,
                    &ShellTokens::from_skin_id("netflix"),
                    &[],
                    &mut textures,
                    &mut ShellAction::None,
                );
            },
        );
        out.textures_delta.clear();
        let small_dots = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Circle(c) if c.radius <= 5.0))
            .count();
        assert_eq!(small_dots, 0, "expected zero circular status dots");
    }
}

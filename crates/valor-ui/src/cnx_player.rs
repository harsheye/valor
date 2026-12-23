
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Id, Key, Layout,
    Order, PointerButton, Rect, RichText, Sense, Shape, Stroke, StrokeKind, TextWrapMode, Ui,
    UiBuilder, pos2, text::LayoutJob, text::TextFormat, vec2,
};
use valor_core::Bookmark;
use valor_player::{PlaybackState, PlayerCommand, PlayerSnapshot, PlayerTrack, queue::RepeatMode};

use crate::{
    cnx_kit::*,
    cnx_theme::*,
    player_ui::{PlayerPanel, PlayerUiAction, PlayerUiState, fmt_time_hms},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelKind {
    Viewing,
    SubsAudio,
    Queue,
    Bookmarks,
}

#[derive(Clone, Debug)]
pub struct CnxLayout {
    pub title_bar: Rect,
    pub video: Rect,
    pub top_overlay: Rect,
    pub title_block: Rect,
    pub top_pill: Rect,
    pub seek_row: Rect,
    pub control_row: Rect,
    pub left_pill: Rect,
    pub center_cluster: Rect,
    pub right_pill: Rect,
    pub panel: Option<Rect>,
    pub is_compact: bool,
    pub is_narrow: bool,
    pub is_sheet: bool,
}

pub(crate) fn controls_alpha(ctx: &egui::Context, visible: bool, reduced: bool) -> f32 {
    if reduced { return if visible { 1. } else { 0. }; }
    let t = ctx.animate_bool_with_time(Id::new("player_controls_fade"), visible, 0.30);
    t * t * (3. - 2. * t)
}

// mpv measures subtitle margins in a 720-unit reference frame.
// mpv composites captions before the player crops and scales the framebuffer.
pub fn set_subtitle_transform(ctx: &egui::Context, token: u64, offset: f32, scale: f32, lower_edge: f32) {
    let id = Id::unique("subtitle_transform");
    let transform = (token, offset, scale, lower_edge);
    let changed = ctx.data_mut(|data| {
        if data.get_temp(id) == Some(transform) { return false; }
        data.insert_temp(id, transform);
        true
    });
    if changed { ctx.request_repaint(); }
}

pub(crate) fn subtitle_margin_change(
    ui: &Ui, token: u64, base: i64,
) -> Option<PlayerCommand> {
    let transform = ui.data(|d| d.get_temp::<(u64, f32, f32, f32)>(Id::unique("subtitle_transform")));
    let margin_y = match transform {
        Some((t, offset, scale, edge)) if t == token =>
            (offset + base as f32 * scale).max(edge + 8.).ceil() as i64,
        _ => base,
    };
    let id = Id::new("player_last_sub_margin");
    ui.data_mut(|d| {
        if d.get_temp::<(u64, i64)>(id) == Some((token, margin_y)) {
            return None;
        }
        d.insert_temp(id, (token, margin_y));
        Some(PlayerCommand::SetSubMarginY { token, margin_y })
    })
}

pub fn compute_static_sub_margin_y(layout: &CnxLayout) -> i64 {
    let timeline_top_from_bottom = (layout.video.bottom() - layout.seek_row.top()).max(0.0);
    let desired_from_bottom = timeline_top_from_bottom + 8.0;
    let vh = layout.video.height();
    if vh > 1.0 {
        ((desired_from_bottom * 720.0) / vh)
            .round()
            .clamp(22.0, 240.0) as i64
    } else {
        106
    }
}

pub fn compute_layout(win: Rect, s: f32, is_fs: bool, panel: Option<PanelKind>, show_quality_btn: bool) -> CnxLayout {
    let w = win.width();
    let h = win.height();
    let is_compact = w < 480.0 || h < 420.0;
    let _is_narrow = w < 720.0;

    let _chrome_h = 0.0;
    let title_bar = Rect::from_min_size(win.min, vec2(w, 0.0));
    let video = win;

    let queue_w_reserved = if panel == Some(PanelKind::Queue) {
        (340.0 * s).min((w * 0.48).max(220.0)).min((w - 140.0).max(180.0))
    } else {
        0.0
    };
    let stage_right = if queue_w_reserved > 0.0 {
        (video.right() - queue_w_reserved - 8.0 * s).max(video.left() + 140.0)
    } else {
        video.right()
    };
    let stage_w = (stage_right - video.left()).max(140.0);
    let stage_narrow = stage_w < 720.0;

    let top_scrim_h = if is_fs { 150.0 * s } else { 120.0 * s };
    let top_overlay = Rect::from_min_size(video.min, vec2(w, top_scrim_h.min(video.height())));

    let top_icons_cnt = if stage_narrow { 2.0 } else { 4.0 };
    let top_pill_w = top_icons_cnt * 34.0 * s + (top_icons_cnt - 1.0) * 4.0 * s + 8.0 * s;
    let top_pill_top = if is_fs { video.top() + 12.0 * s } else { video.top() + 40.0 * s };
    let top_pill = Rect::from_min_size(
        pos2((stage_right - 18.0 * s - top_pill_w).max(video.left() + 8.0), top_pill_top),
        vec2(top_pill_w, 42.0 * s),
    );

    let title_x = video.left() + 68.0 * s;
    let title_w = (top_pill.left() - title_x - 16.0 * s).max(40.0);
    let title_block = Rect::from_min_size(pos2(title_x, video.top() + 18.0 * s), vec2(title_w, 44.0 * s));

    let lower_by = if is_fs { 10.0 * s } else { 0.0 };
    let seek_y = video.bottom() + lower_by - (if is_compact { 96.0 } else { 86.0 }) * s;
    let seek_row = Rect::from_min_size(pos2(video.left() + 16.0 * s, seek_y - 12.0 * s), vec2((stage_w - 32.0 * s).max(40.0), 24.0 * s));

    let ctrl_y = video.bottom() + lower_by - 42.0 * s;
    let control_row = Rect::from_min_size(pos2(video.left(), ctrl_y - 27.0 * s), vec2(stage_w, 54.0 * s));

    let left_pill_w = if stage_narrow { 46.0 * s } else { 184.0 * s };
    let left_x = if is_compact { video.left() + 12.0 * s } else { (video.left() + 22.0 * s).max(22.0) };
    let left_pill = Rect::from_center_size(pos2(left_x + left_pill_w * 0.5, ctrl_y), vec2(left_pill_w, 46.0 * s));

    let center_w = if stage_narrow { 220.0 * s } else { 290.0 * s };
    let stage_cx = (video.left() + stage_right) * 0.5;
    let center_cluster = Rect::from_center_size(pos2(stage_cx, ctrl_y), vec2(center_w, 54.0 * s));

    let has_quality_btn = show_quality_btn;
    let right_cnt = if stage_narrow { 3.0 } else { 4.0 } + if has_quality_btn { 1.0 } else { 0.0 };
    let right_w = right_cnt * 36.0 * s + (right_cnt - 1.0) * 2.0 * s + 10.0 * s;
    let right_pill = Rect::from_min_size(
        pos2((stage_right - 16.0 * s - right_w).max(video.left() + 8.0), ctrl_y - 23.0 * s),
        vec2(right_w, 46.0 * s),
    );

    let mut is_sheet = false;
    let panel_rect = panel.map(|pk| {
        if pk == PanelKind::Queue {
            let pw = queue_w_reserved.max(200.0);
            Rect::from_min_size(pos2(video.right() - pw, video.top()), vec2(pw, video.height()))
        } else if is_compact {
            is_sheet = true;
            let pw = (w - 16.0).max(240.0);
            let ph = (video.height() * 0.70).max(200.0);
            Rect::from_min_size(pos2(video.left() + 8.0, video.bottom() - ph), vec2(pw, ph))
        } else {
            let (ref_w, ref_h) = match pk {
                PanelKind::Viewing => (480.0 * s, video.height()),
                PanelKind::SubsAudio => (
                    720.0 * s,
                    if is_fs {
                        (video.height() - 140.0 * s).clamp(520.0 * s, 740.0 * s)
                    } else {
                        620.0 * s
                    },
                ),
                PanelKind::Queue => (340.0 * s, video.height()),
                PanelKind::Bookmarks => (285.0 * s, 260.0 * s),
            };
            let pw = ref_w.min((w - 32.0 * s).max(260.0));
            let min_top = top_pill.bottom() + 8.0 * s;
            let max_bot = (video.bottom() - 120.0 * s).max(min_top + 120.0);
            let avail_h = (max_bot - min_top).max(120.0);
            let ph = ref_h.min(avail_h);
            let top = (max_bot - ph).max(min_top);
            let right_m = if pk == PanelKind::Bookmarks { 22.0 * s } else { 16.0 * s };
            Rect::from_min_size(pos2((video.right() - right_m - pw).max(video.left() + 16.0 * s), top), vec2(pw, ph))
        }
    });

    CnxLayout {
        title_bar,
        video,
        top_overlay,
        title_block,
        top_pill,
        seek_row,
        control_row,
        left_pill,
        center_cluster,
        right_pill,
        panel: panel_rect,
        is_compact,
        is_narrow: stage_narrow,
        is_sheet,
    }
}

fn layout_single_line(ctx: &egui::Context, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(
        text.to_owned(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_w.max(20.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ctx.fonts_mut(|f| f.layout_job(job))
}

pub fn elide_middle(ctx: &egui::Context, text: &str, font: FontId, max_w: f32) -> Arc<Galley> {
    let full = layout_single_line(ctx, text, font.clone(), TEXT_PRIMARY, f32::INFINITY);
    if full.size().x <= max_w || text.chars().count() < 12 {
        return layout_single_line(ctx, text, font, TEXT_PRIMARY, max_w);
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut lo = 4usize;
    let mut hi = n / 2;
    let mut best = format!("{}…{}", chars[..4].iter().collect::<String>(), chars[n - 4..].iter().collect::<String>());
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let cand = format!(
            "{}…{}",
            chars[..mid].iter().collect::<String>(),
            chars[n - mid..].iter().collect::<String>()
        );
        let g = layout_single_line(ctx, &cand, font.clone(), TEXT_PRIMARY, f32::INFINITY);
        if g.size().x <= max_w {
            best = cand;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    layout_single_line(ctx, &best, font, TEXT_PRIMARY, max_w)
}

fn iso639_name(code: &str) -> &str {
    match code.to_ascii_lowercase().as_str() {
        "en" | "eng" => "English",
        "hi" | "hin" => "Hindi",
        "ko" | "kor" => "Korean",
        "ja" | "jpn" => "Japanese",
        "es" | "spa" => "Spanish",
        "fr" | "fre" | "fra" => "French",
        "de" | "ger" | "deu" => "German",
        "it" | "ita" => "Italian",
        "pt" | "por" => "Portuguese",
        "ru" | "rus" => "Russian",
        "zh" | "chi" | "zho" => "Chinese",
        "ar" | "ara" => "Arabic",
        "ta" | "tam" => "Tamil",
        "te" | "tel" => "Telugu",
        "und" => "Undetermined",
        _ => code,
    }
}

fn format_track_label(tr: &PlayerTrack, dup_idx: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(lang) = tr.language.as_deref().filter(|s| !s.is_empty()) {
        parts.push(iso639_name(lang).to_string());
    }
    if let Some(title) = tr.title.as_deref().filter(|s| !s.is_empty()) {
        if !parts.iter().any(|p| p.eq_ignore_ascii_case(title)) {
            parts.push(title.to_string());
        }
    }
    if let Some(codec) = tr.codec.as_deref().filter(|s| !s.is_empty()) {
        parts.push(codec.to_uppercase());
    }
    if let Some(ch) = tr.channels.as_deref().filter(|s| !s.is_empty()) {
        parts.push(ch.to_string());
    }
    if tr.is_default {
        parts.push("Default".into());
    }
    if parts.is_empty() {
        parts.push(format!("Track {}", tr.id));
    }
    let mut base = parts.join(" · ");
    if dup_idx > 1 {
        base.push_str(&format!(" ({dup_idx})"));
    }
    base
}

pub(crate) fn show_window_actions(ui: &Ui, win_rect: Rect, state: &mut PlayerUiState, action: &mut PlayerUiAction) {
    if !state.is_fullscreen {
        let left = cfg!(target_os = "macos");
        let anchor = if left { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
        let corner_zone = anchor.align_size_within_rect(vec2(160., if left { 34. } else { 56. }), win_rect);
        let in_corner = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| corner_zone.contains(p));
        if in_corner {
            let start = state.window_hover_start.get_or_insert_with(Instant::now);
            if start.elapsed() < Duration::from_millis(500) {
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            } else {
                let bar_pos = anchor.align_size_within_rect(vec2(138., 34.), win_rect).min;
                let radius = if left { CornerRadius { nw: R_WINDOW, se: 8, ..Default::default() } }
                    else { CornerRadius { ne: R_WINDOW, sw: 8, ..Default::default() } };
                egui::Area::new(Id::new("cnx_corner_win_btns"))
                    .order(Order::Tooltip)
                    .fixed_pos(bar_pos)
                    .show(ui.ctx(), |ui| {
                        let bar_r = Rect::from_min_size(bar_pos, vec2(138.0, 34.0));
                        ui.painter().rect_filled(bar_r, radius, PILL_BG_SOLID);
                        let min_r = Rect::from_min_size(bar_pos, vec2(46.0, 34.0));
                        let max_r = Rect::from_min_size(pos2(bar_pos.x + 46.0, bar_pos.y), vec2(46.0, 34.0));
                        let close_r = Rect::from_min_size(pos2(bar_pos.x + 92.0, bar_pos.y), vec2(46.0, 34.0));

                        let min_resp = ui.allocate_rect(min_r, Sense::click());
                        if min_resp.hovered() { ui.painter().rect_filled(min_r, CornerRadius { nw: radius.nw, sw: radius.sw, ..Default::default() }, SURFACE_HOVER); }
                        ui.painter().line_segment([pos2(min_r.center().x - 5.0, min_r.center().y), pos2(min_r.center().x + 5.0, min_r.center().y)], Stroke::new(1.2, TEXT_PRIMARY));
                        if min_resp.clicked() { action.minimize_window = true; }

                        let max_resp = ui.allocate_rect(max_r, Sense::click());
                        if max_resp.hovered() { ui.painter().rect_filled(max_r, CornerRadius::ZERO, SURFACE_HOVER); }
                        ui.painter().rect_stroke(Rect::from_center_size(max_r.center(), vec2(10.0, 10.0)), CornerRadius::ZERO, Stroke::new(1.2, TEXT_PRIMARY), StrokeKind::Middle);
                        if max_resp.clicked() { action.maximize_window = true; }

                        let close_resp = ui.allocate_rect(close_r, Sense::click());
                        if close_resp.hovered() { ui.painter().rect_filled(close_r, CornerRadius { ne: radius.ne, se: radius.se, ..Default::default() }, CLOSE_HOVER_BG); }
                        let cc = close_r.center();
                        ui.painter().line_segment([pos2(cc.x - 5.0, cc.y - 5.0), pos2(cc.x + 5.0, cc.y + 5.0)], Stroke::new(1.2, TEXT_PRIMARY));
                        ui.painter().line_segment([pos2(cc.x + 5.0, cc.y - 5.0), pos2(cc.x - 5.0, cc.y + 5.0)], Stroke::new(1.2, TEXT_PRIMARY));
                        if close_resp.clicked() { action.close_window = true; }
                    });
            }
        } else {
            state.window_hover_start = None;
        }
    }
}

fn enter_lock_mode(ui: &Ui, state: &mut PlayerUiState) {
    state.locked_mode = true;
    state.panel = None;
    state.subtitles_popup_open = false;
    state.licences_dialog_open = false;
    state.overlays_visible = false;
    state.is_seeking = false;
    state.position_preview = None;
    state.seek_hold = None;
    state.pending_canvas_click = None;
    state.picture_was_playing_before_drag = false;
    state.last_activity = Instant::now();
    ui.data_mut(|d| d.insert_temp(Id::new("cnx_dragging_pic"), false));
}

fn exit_lock_mode(state: &mut PlayerUiState) {
    state.locked_mode = false;
    state.overlays_visible = true;
    state.last_activity = Instant::now();
    state.pending_canvas_click = None;
}

pub(crate) fn paint_buffered_seek(ui: &Ui, track: Rect, snapshot: &PlayerSnapshot) {
    paint_cache_ranges(ui, track, snapshot, 1.0, CornerRadius::ZERO);
}

pub(crate) fn paint_cache_ranges(
    ui: &Ui,
    track: Rect,
    snapshot: &PlayerSnapshot,
    overlay_alpha: f32,
    radius: CornerRadius,
) {
    if snapshot.duration_secs <= 0.0 || !snapshot.duration_secs.is_finite() {
        return;
    }
    let has_disk = !snapshot.disk_ranges.is_empty();
    let has_ram = !snapshot.ram_ranges.is_empty();
    let fallback = (!has_disk && !has_ram).then_some(snapshot.buffered_seek).flatten();
    if !has_disk && !has_ram && fallback.is_none() {
        return;
    }
    let painter = ui.painter();
    // Darken the uncached base slightly so disk (soft white) and RAM (bright white)
    // ranges stand out clearly against uncached segments on every skin.
    painter.rect_filled(
        track,
        radius,
        Color32::from_rgba_unmultiplied(44, 44, 48, (220.0 * overlay_alpha) as u8),
    );
    let x = |t: f64| {
        track.left() + track.width() * (t / snapshot.duration_secs).clamp(0.0, 1.0) as f32
    };
    let draw_span = |start: f64, end: f64, color: Color32| {
        if !start.is_finite() || !end.is_finite() || end <= start {
            return;
        }
        let left = x(start);
        let right = x(end).max(left + 1.5).min(track.right());
        if right <= left {
            return;
        }
        painter.rect_filled(
            Rect::from_min_max(pos2(left, track.top()), pos2(right, track.bottom())),
            radius,
            color,
        );
    };
    let disk_col = Color32::from_rgba_unmultiplied(176, 176, 176, (232.0 * overlay_alpha) as u8);
    let ram_col = Color32::from_rgba_unmultiplied(248, 248, 248, (250.0 * overlay_alpha) as u8);
    let seq_col = Color32::from_rgba_unmultiplied(228, 228, 228, (240.0 * overlay_alpha) as u8);
    for &(start, end) in &snapshot.disk_ranges {
        draw_span(start, end, disk_col);
    }
    for &(start, end) in &snapshot.ram_ranges {
        draw_span(start, end, ram_col);
    }
    if let Some((start, end)) = fallback {
        draw_span(start, end, seq_col);
    }
}

pub(crate) fn paint_cached_back_edge(
    ui: &Ui,
    track: Rect,
    played_x: f32,
    snapshot: &PlayerSnapshot,
    overlay_alpha: f32,
) {
    if snapshot.duration_secs <= 0.0 || !snapshot.duration_secs.is_finite() || played_x <= track.left() {
        return;
    }
    let has_disk = !snapshot.disk_ranges.is_empty();
    let has_ram = !snapshot.ram_ranges.is_empty();
    let x = |t: f64| {
        track.left() + track.width() * (t / snapshot.duration_secs).clamp(0.0, 1.0) as f32
    };
    let painter = ui.painter();
    let draw_edge = |ranges: &[(f64, f64)], shade: u8, y_off: f32| {
        let color = Color32::from_rgba_unmultiplied(shade, shade, shade, (235.0 * overlay_alpha) as u8);
        for &(start, end) in ranges {
            if !start.is_finite() || !end.is_finite() || end <= start {
                continue;
            }
            let left = x(start);
            if left >= played_x {
                continue;
            }
            let right = x(end).min(played_x);
            if right > left {
                painter.hline(left..=right, track.bottom() + y_off, Stroke::new(1.5, color));
            }
        }
    };
    if has_disk {
        draw_edge(&snapshot.disk_ranges, 176, 1.5);
    }
    if has_ram {
        draw_edge(&snapshot.ram_ranges, 248, if has_disk { 3.0 } else { 1.5 });
    }
    if !has_disk && !has_ram {
        if let Some((start, end)) = snapshot.buffered_seek {
            draw_edge(&[(start, end)], 228, 1.5);
        }
    }
}

fn darken_rgb(color: Color32, factor: f32, alpha: f32) -> Color32 {
    let ch = |v: u8| (f32::from(v) * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(
        ch(color.r()),
        ch(color.g()),
        ch(color.b()),
        (255.0 * alpha).round().clamp(0.0, 255.0) as u8,
    )
}

/// Paint backward-cached portions directly onto the played bar as darker shades
/// of `accent`, keeping the timeline a clean single row with nothing underneath.
pub(crate) fn paint_cached_back_tint(
    ui: &Ui,
    track: Rect,
    played_x: f32,
    snapshot: &PlayerSnapshot,
    accent: Color32,
    overlay_alpha: f32,
) {
    if snapshot.duration_secs <= 0.0 || !snapshot.duration_secs.is_finite() || played_x <= track.left() {
        return;
    }
    let has_disk = !snapshot.disk_ranges.is_empty();
    let has_ram = !snapshot.ram_ranges.is_empty();
    let x = |t: f64| {
        track.left() + track.width() * (t / snapshot.duration_secs).clamp(0.0, 1.0) as f32
    };
    let painter = ui.painter();
    let draw_tint = |ranges: &[(f64, f64)], color: Color32| {
        for &(start, end) in ranges {
            if !start.is_finite() || !end.is_finite() || end <= start {
                continue;
            }
            let left = x(start).max(track.left());
            if left >= played_x {
                continue;
            }
            let right = x(end).min(played_x);
            if right > left {
                painter.rect_filled(
                    Rect::from_min_max(pos2(left, track.top()), pos2(right, track.bottom())),
                    CornerRadius::ZERO,
                    color,
                );
            }
        }
    };
    if has_disk {
        draw_tint(&snapshot.disk_ranges, darken_rgb(accent, 0.56, overlay_alpha));
    }
    if has_ram {
        draw_tint(&snapshot.ram_ranges, darken_rgb(accent, 0.40, overlay_alpha));
    }
    if !has_disk && !has_ram {
        if let Some((start, end)) = snapshot.buffered_seek {
            draw_tint(&[(start, end)], darken_rgb(accent, 0.52, overlay_alpha));
        }
    }
}

fn issue_smooth_seek(
    state: &mut PlayerUiState,
    snapshot: &PlayerSnapshot,
    seconds: f64,
    command_sender: &mut dyn FnMut(PlayerCommand),
) {
    if snapshot.seek_blocked { return; }
    let max_pos = if snapshot.duration_secs.is_finite() && snapshot.duration_secs > 0.0 {
        snapshot.duration_secs
    } else {
        f64::MAX
    };
    let target = snapshot.seek_target(seconds.clamp(0.0, max_pos));
    state.seek_hold = Some((target, Instant::now()));
    command_sender(PlayerCommand::Seek {
        token: snapshot.token,
        seconds: target,
        exact: false,
    });
}

fn active_player_panel(state: &PlayerUiState) -> Option<PanelKind> {
    if state.subtitles_popup_open {
        Some(PanelKind::SubsAudio)
    } else {
        match state.panel {
            Some(PlayerPanel::Viewing | PlayerPanel::Picture | PlayerPanel::Speed) => Some(PanelKind::Viewing),
            Some(PlayerPanel::Queue) => Some(PanelKind::Queue),
            Some(PlayerPanel::Bookmarks) => Some(PanelKind::Bookmarks),
            Some(PlayerPanel::Tracks) => Some(PanelKind::SubsAudio),
            None => None,
        }
    }
}

pub fn show_cnx_player(
    ui: &mut Ui,
    snapshot: &PlayerSnapshot,
    tokens: &crate::shell_tokens::ShellTokens,
    video_shape: Option<Shape>,
    state: &mut PlayerUiState,
    error: Option<&str>,
    command_sender: &mut dyn FnMut(PlayerCommand),
) -> PlayerUiAction {
    let frame_start = Instant::now();
    install_cnx_fonts(ui.ctx());
    apply_cnx_visuals(ui);
    ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
    let theme_accent = tokens.accent;

    let mut action = PlayerUiAction::default();
    if let Some(fs) = ui.input(|i| i.viewport().fullscreen) {
        state.is_fullscreen = fs;
    }

    let win_rect = ui.max_rect();
    let cur_ppp = ui.ctx().pixels_per_point();

    let active_panel = active_player_panel(state);

    // Quality switching only exists for network streams; local files
    // have one native resolution, so the selector (and its pill space)
    // is hidden entirely.
    let show_quality_btn = snapshot
        .path
        .as_deref()
        .is_some_and(valor_player::is_network_source);
    let full_layout = crate::player_ui::fullscreen_layout(ui.ctx(), state.is_fullscreen);
    let layout = compute_layout(win_rect, 1.0, full_layout, active_panel, show_quality_btn);

    if snapshot.path != state.active_path {
        state.active_path = snapshot.path.clone();
        state.last_activity = Instant::now();
        state.media_banner_start = Instant::now();
        state.overlays_visible = true;
        state.position_preview = None;
        state.seek_hold = None;
        state.skip_transition = None;
        state.skipped_segment_ids.clear();
        state.dismissed_segment_ids.clear();
        state.active_skip_prompt_started = None;
        state.osd_message = None;
        state.skip_toast = None;
    }

    crate::player_ui::poll_skip_transition(state, snapshot.seek_in_progress);

    if let Some((held, ts)) = state.seek_hold {
        if state.skip_transition.is_some() {
            // A skip in flight owns the held position until it settles.
        } else if ts.elapsed() > Duration::from_millis(900)
            || ((snapshot.position_secs - held).abs() < 1.5 && ts.elapsed() > Duration::from_millis(160))
        {
            state.seek_hold = None;
        }
    }

    ui.painter().rect_filled(win_rect, CornerRadius::same(if state.is_fullscreen { 0 } else { R_WINDOW }), BG_WINDOW);
    if let Some(shape) = video_shape {
        ui.painter().add(shape);
    }
    if !state.is_fullscreen {
        ui.painter().rect_stroke(
            round_rect_px(ui, win_rect),
            CornerRadius::same(R_WINDOW),
            Stroke::new(1.0, BORDER_HAIRLINE),
            StrokeKind::Inside,
        );
    }

    if state.locked_mode {
        state.panel = None;
        state.subtitles_popup_open = false;
        state.licences_dialog_open = false;
        state.is_seeking = false;
        state.position_preview = None;
        state.pending_canvas_click = None;
        state.picture_was_playing_before_drag = false;
        state.overlays_visible = false;
        ui.memory_mut(|m| m.stop_text_input());

        let pointer_moved = ui.input(|i| i.pointer.delta().length_sq() > 0.5 || i.pointer.any_click());
        if pointer_moved {
            state.last_activity = Instant::now();
        }

        let lock_r = Rect::from_center_size(
            pos2(layout.video.right() - 60.0, layout.video.top() + 34.0),
            vec2(88.0, 32.0),
        );
        let mut lr_hovered = false;
        let mut unlock_clicked = false;
        egui::Area::new(Id::new("cnx_locked_unlock_pill"))
            .order(Order::Foreground)
            .fixed_pos(lock_r.min)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                let (r, lr) = ui.allocate_exact_size(lock_r.size(), Sense::click());
                lr_hovered = lr.hovered();
                if lr_hovered {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let recent_or_hovered = lr_hovered || state.last_activity.elapsed() <= Duration::from_secs(3);
                let alpha_mul = if recent_or_hovered { 1.0_f32 } else { 0.35_f32 };
                ui.painter().rect_filled(r, CornerRadius::same(16), ACCENT_TINT.gamma_multiply(alpha_mul));
                let fg = ACCENT.gamma_multiply(alpha_mul);
                draw_cnx_icon(
                    ui.painter(),
                    Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(14.0, 14.0)),
                    CnxIcon::Lock,
                    fg,
                    1.75,
                );
                ui.painter().text(
                    pos2(r.left() + 32.0, r.center().y),
                    Align2::LEFT_CENTER,
                    "Unlock",
                    font_outfit_medium(12.0),
                    fg,
                );
                if lr.clicked_by(PointerButton::Primary) {
                    unlock_clicked = true;
                }
            });

        let _shield = ui.allocate_rect(layout.video, Sense::click_and_drag());

        if snapshot.state == PlaybackState::Playing && !lr_hovered {
            if state.last_activity.elapsed() > Duration::from_secs(3) {
                ui.ctx().set_cursor_icon(CursorIcon::None);
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
        }

        let w_unlock = !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| {
                i.key_pressed(Key::W) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command
            });
        if unlock_clicked || w_unlock {
            exit_lock_mode(state);
        }
        return action;
    }

    if win_rect.width() <= 520.0 && win_rect.height() <= 320.0 && !state.is_fullscreen {
        state.panel = None;
        let close_r = Rect::from_min_size(pos2(win_rect.right() - 36.0, win_rect.top() + 10.0), vec2(26.0, 26.0));
        let exp_r = Rect::from_min_size(pos2(close_r.left() - 72.0, win_rect.top() + 10.0), vec2(64.0, 26.0));
        let exp_resp = ui.allocate_rect(exp_r, Sense::click());
        if exp_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        ui.painter().rect_filled(exp_r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(26, 22, 19, 220));
        ui.painter().text(exp_r.center(), Align2::CENTER_CENTER, "Expand", font_outfit_medium(12.0), TEXT_PRIMARY);
        if exp_resp.clicked() { action.toggle_pip = true; }

        let c_resp = ui.allocate_rect(close_r, Sense::click());
        if c_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        ui.painter().rect_filled(close_r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(26, 22, 19, 220));
        draw_cnx_icon(ui.painter(), Rect::from_center_size(close_r.center(), vec2(12.0, 12.0)), CnxIcon::CloseX, TEXT_PRIMARY, 1.75);
        if c_resp.clicked() { action.leave = true; }

        let bar_r = Rect::from_min_max(pos2(win_rect.left(), win_rect.bottom() - 54.0), win_rect.max);
        ui.painter().rect_filled(bar_r, CornerRadius::ZERO, SURFACE_PANEL);
        let cy = bar_r.center().y;
        let cx = bar_r.center().x;
        let play_r = Rect::from_center_size(pos2(cx, cy), vec2(34.0, 34.0));
        let p_resp = ui.allocate_rect(play_r, Sense::click());
        if p_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        ui.painter().rect_filled(play_r, CornerRadius::same(8), ACCENT_STRONG);
        let is_pl = snapshot.state == PlaybackState::Playing;
        draw_cnx_icon(ui.painter(), Rect::from_center_size(play_r.center(), vec2(16.0, 16.0)), if is_pl { CnxIcon::PauseFilled } else { CnxIcon::PlayFilled }, Color32::WHITE, 1.8);
        if p_resp.clicked() {
            if is_pl { command_sender(PlayerCommand::Pause { token: snapshot.token }); }
            else { command_sender(PlayerCommand::Play { token: snapshot.token }); }
        }
        let prev_r = Rect::from_center_size(pos2(cx - 44.0, cy), vec2(28.0, 28.0));
        if cnx_icon_button(ui, Id::new("pip_prev"), prev_r, CnxIcon::Prev, 16.0, false, false, 1.0, "Previous").clicked() {
            command_sender(PlayerCommand::Prev { token: snapshot.token });
        }
        let next_r = Rect::from_center_size(pos2(cx + 44.0, cy), vec2(28.0, 28.0));
        if cnx_icon_button(ui, Id::new("pip_next"), next_r, CnxIcon::Next, 16.0, false, false, 1.0, "Next").clicked() {
            command_sender(PlayerCommand::Next { token: snapshot.token });
        }
        return action;
    }


    let pointer_moved = ui.input(|i| i.pointer.delta().length_sq() > 0.5 || i.pointer.any_click());
    let cast_t = crate::cast_ui::player_cast_progress(ui.ctx());
    let any_panel_open = cast_t > 0. || active_panel.is_some() || state.licences_dialog_open || state.is_seeking;

    if pointer_moved || any_panel_open {
        state.last_activity = Instant::now();
        state.overlays_visible = true;
    } else if snapshot.state == PlaybackState::Playing && state.last_activity.elapsed() > Duration::from_secs(3) {
        state.overlays_visible = false;
        ui.ctx().set_cursor_icon(CursorIcon::None);
    }

    if snapshot.state == PlaybackState::Playing && state.overlays_visible && !any_panel_open {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    let overlay_alpha = controls_alpha(
        ui.ctx(),
        state.overlays_visible || any_panel_open
            || (snapshot.state == PlaybackState::Paused && state.skip_transition.is_none()),
        state.prefers_reduced_motion,
    );

    // Loading spinner: stays until Playing (first frame), gone the
    // moment playback starts. CNX previously had no spinner at all.
    if matches!(
        snapshot.state,
        PlaybackState::Loading | PlaybackState::Buffering | PlaybackState::Seeking
    ) {
        let center = layout.video.center();
        let t = if state.prefers_reduced_motion { ui.input(|i| i.time) * 0.25 } else {
            ui.ctx().request_repaint();
            ui.input(|i| i.time)
        };
        crate::spinner::render_red_arc_spinner(ui, center, 26.0, t);
    }

    if let Some(cmd) = subtitle_margin_change(ui, snapshot.token, compute_static_sub_margin_y(&layout)) {
        command_sender(cmd);
    }

    let debug_id = Id::new("cnx_f12_debug");
    if !ui.ctx().egui_wants_keyboard_input() {
        let mut just_locked = false;
        ui.input(|i| {
            if i.key_pressed(Key::F12) {
                let cur = ui.data(|d| d.get_temp::<bool>(debug_id)).unwrap_or(false);
                ui.data_mut(|d| d.insert_temp(debug_id, !cur));
            }
            if i.key_pressed(Key::Space) {
                if snapshot.state == PlaybackState::Playing {
                    command_sender(PlayerCommand::Pause { token: snapshot.token });
                } else {
                    command_sender(PlayerCommand::Play { token: snapshot.token });
                }
            }
            if i.key_pressed(Key::ArrowLeft) {
                if i.modifiers.alt {
                    action.leave = true;
                } else {
                    let delta = state.skip_secs.max(1.0);
                    crate::player_ui::issue_skip_rel(state, snapshot, -delta, command_sender);
                    let new_pos = (snapshot.position_secs - delta).max(0.0);
                    push_osd(state, &fmt_time_hms(new_pos, false));
                }
            }
            if i.key_pressed(Key::ArrowRight) {
                let delta = state.skip_secs.max(1.0);
                crate::player_ui::issue_skip_rel(state, snapshot, delta, command_sender);
                let new_pos = (snapshot.position_secs + delta).min(snapshot.duration_secs.max(0.0));
                push_osd(state, &fmt_time_hms(new_pos, false));
            }
            if i.key_pressed(Key::ArrowUp) {
                let vol = (snapshot.volume + 5.0).clamp(0.0, valor_player::MAX_VOLUME);
                command_sender(PlayerCommand::SetVolume { token: snapshot.token, volume: vol });
                push_osd(state, &format!("Volume {:.0}%", vol));
            }
            if i.key_pressed(Key::ArrowDown) {
                let vol = (snapshot.volume - 5.0).clamp(0.0, valor_player::MAX_VOLUME);
                command_sender(PlayerCommand::SetVolume { token: snapshot.token, volume: vol });
                push_osd(state, &format!("Volume {:.0}%", vol));
            }
            if i.key_pressed(Key::F) {
                state.is_fullscreen = !state.is_fullscreen;
                action.toggle_fullscreen = Some(state.is_fullscreen);
            }
            if i.key_pressed(Key::M) {
                let next_mute = !snapshot.muted;
                command_sender(PlayerCommand::SetMute { token: snapshot.token, muted: next_mute });
                push_osd(state, if next_mute { "Muted" } else { "Audio Unmuted" });
            }
            if i.key_pressed(Key::W) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command {
                just_locked = true;
            }
            if i.key_pressed(Key::V) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command {
                let label = cycle_subtitle_track(snapshot, command_sender);
                push_osd(state, &label);
            }
            if i.key_pressed(Key::B) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command {
                let label = cycle_audio_track(snapshot, command_sender);
                push_osd(state, &label);
            }
            if i.key_pressed(Key::C) && !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command {
                let label = cycle_picture_fit_mode(state, snapshot, command_sender);
                push_osd(state, &label);
            }
            if i.key_pressed(Key::K) || (i.key_pressed(Key::B) && i.modifiers.ctrl) {
                state.panel = if state.panel == Some(PlayerPanel::Bookmarks) { None } else { Some(PlayerPanel::Bookmarks) };
            }
            if i.key_pressed(Key::Q) && i.modifiers.ctrl {
                state.panel = if state.panel == Some(PlayerPanel::Queue) { None } else { Some(PlayerPanel::Queue) };
            }
            if i.key_pressed(Key::OpenBracket) {
                let sp = (snapshot.speed - 0.25).clamp(0.5, 2.0);
                command_sender(PlayerCommand::SetSpeed { token: snapshot.token, speed: sp });
                push_osd(state, &format!("Speed {:.2}×", sp));
            }
            if i.key_pressed(Key::CloseBracket) {
                let sp = (snapshot.speed + 0.25).clamp(0.5, 2.0);
                command_sender(PlayerCommand::SetSpeed { token: snapshot.token, speed: sp });
                push_osd(state, &format!("Speed {:.2}×", sp));
            }
            if i.key_pressed(Key::Backspace) || i.pointer.button_clicked(PointerButton::Extra1) {
                action.leave = true;
            }
            if i.key_pressed(Key::Escape) {
                if state.licences_dialog_open {
                    state.licences_dialog_open = false;
                } else if state.subtitles_popup_open {
                    state.subtitles_popup_open = false;
                } else if state.panel.is_some() {
                    state.panel = None;
                } else if state.is_fullscreen {
                    state.is_fullscreen = false;
                    action.toggle_fullscreen = Some(false);
                } else {
                    action.leave = true;
                }
            }
        });
        if just_locked {
            enter_lock_mode(ui, state);
            return action;
        }
    }

    let canvas_rect = Rect::from_min_max(layout.video.min, pos2(layout.video.right(), layout.seek_row.top() - 6.0));
    let canvas_resp = ui.allocate_rect(canvas_rect, Sense::click());
    if cast_t > 0. { state.pending_canvas_click = None; } else if canvas_resp.double_clicked() {
        state.pending_canvas_click = None;
        state.is_fullscreen = !state.is_fullscreen;
        action.toggle_fullscreen = Some(state.is_fullscreen);
    } else if canvas_resp.clicked() && !any_panel_open {
        state.pending_canvas_click = Some(Instant::now());
    }
    if let Some(t) = state.pending_canvas_click {
        if t.elapsed() >= Duration::from_millis(220) {
            state.pending_canvas_click = None;
            if snapshot.state == PlaybackState::Playing {
                command_sender(PlayerCommand::Pause { token: snapshot.token });
            } else {
                command_sender(PlayerCommand::Play { token: snapshot.token });
            }
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }

    let mut panel_just_opened = false;
    if overlay_alpha > 0.01 {
        let opacity = ui.opacity();
        ui.multiply_opacity(overlay_alpha);
        let bot_scrim_h = if state.is_fullscreen { 200.0 } else { 160.0 };
        draw_scrim_top(ui.painter(), layout.top_overlay, 1.0);
        draw_scrim_bottom(
            ui.painter(),
            Rect::from_min_size(pos2(layout.video.left(), layout.video.bottom() - bot_scrim_h), vec2(layout.video.width(), bot_scrim_h)),
            1.0,
        );

        let top_back_r = Rect::from_center_size(pos2(layout.video.left() + 34.0, layout.title_block.center().y), vec2(36.0, 36.0));
        if cnx_icon_button(ui, Id::new("top_back_btn"), top_back_r, CnxIcon::Back, 18.0, false, true, 1.0, "Back to Library (Esc)").clicked() {
            action.leave = true;
        }

        let title_str = valor_player::resolve_snapshot_title(snapshot, state.remote_title.as_deref());
        let title_galley = layout_single_line(
            ui.ctx(),
            &title_str,
            font_outfit_semibold(if state.is_fullscreen { 18.0 } else { 16.0 }),
            Color32::from_white_alpha((242.0 * 1.0) as u8),
            layout.title_block.width(),
        );
        ui.painter().galley(layout.title_block.min, title_galley, TEXT_PRIMARY);

        let sub_str = {
            let ext = snapshot.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_else(|| "VIDEO".into());
            let res = if snapshot.video_height > 0 { format!("{}p", snapshot.video_height) } else { "HD".into() };
            let kind = if snapshot.is_dolby_vision { "Dolby Vision" } else if snapshot.is_hdr { "10-bit HDR" } else { "Video" };
            format!("{ext} · {res} · {kind}")
        };
        let sub_galley = layout_single_line(
            ui.ctx(),
            &sub_str,
            font_outfit_regular(12.0),
            Color32::from_rgba_unmultiplied(TEXT_SECONDARY.r(), TEXT_SECONDARY.g(), TEXT_SECONDARY.b(), (255.0 * 1.0) as u8),
            layout.title_block.width(),
        );
        ui.painter().galley(pos2(layout.title_block.left(), layout.title_block.top() + 24.0), sub_galley, TEXT_SECONDARY);

        let cast_active = ui.ctx().data(|d| d.get_temp::<bool>(Id::new("valor_cast_active"))).unwrap_or(false);
        ui.painter().rect_filled(layout.top_pill, CornerRadius::same(12), PILL_BG_SOLID);
        let top_icons: Vec<(CnxIcon, &str, bool)> = if layout.is_narrow {
            vec![
                (CnxIcon::Cast, "Cast to device", cast_active),
                (CnxIcon::Queue, "Queue (Ctrl+Q)", state.panel == Some(PlayerPanel::Queue)),
            ]
        } else {
            vec![
                (CnxIcon::Cast, "Cast to device", cast_active),
                (CnxIcon::Pip, "Picture-in-Picture", false),
                (CnxIcon::Lock, "Lock controls (W)", state.locked_mode),
                (CnxIcon::Queue, "Queue (Ctrl+Q)", state.panel == Some(PlayerPanel::Queue)),
            ]
        };
        for (idx, (ico, tip, act)) in top_icons.iter().enumerate() {
            let br = Rect::from_min_size(pos2(layout.top_pill.left() + 4.0 + idx as f32 * 38.0, layout.top_pill.top() + 4.0), vec2(34.0, 34.0));
            let resp = if matches!(ico, CnxIcon::Cast) && cast_t > 0. {
                let glyph = crate::cast_ui::cast_toggle(ui, br, 18., cast_t);
                crate::cnx_kit::draw_cnx_icon(ui.painter(), glyph, *ico, Color32::WHITE.gamma_multiply(1. - cast_t), 1.8);
                ui.allocate_rect(br, Sense::click()).on_hover_text("Close Cast")
            } else {
                cnx_icon_button(ui, Id::new(("top_ico", idx)), br, *ico, 18.0, *act, *act, 1.0, tip)
            };
            if resp.clicked() {
                match ico {
                    CnxIcon::Cast => action.open_cast_picker = true,
                    CnxIcon::Pip => action.toggle_pip = true,
                    CnxIcon::Lock => enter_lock_mode(ui, state),
                    CnxIcon::Queue => {
                        state.panel = if state.panel == Some(PlayerPanel::Queue) { None } else { Some(PlayerPanel::Queue) };
                        state.subtitles_popup_open = false;
                        panel_just_opened = true;
                    }
                    _ => {}
                }
            }
        }

        let has_dur = snapshot.duration_secs.is_finite() && snapshot.duration_secs > 0.0;
        let max_pos = if has_dur { snapshot.duration_secs } else { 1.0 };
        let cur_pos = state
            .position_preview
            .or_else(|| state.seek_hold.map(|(p, _)| p))
            .unwrap_or(snapshot.position_secs)
            .clamp(0.0, max_pos);
        let cur_str = fmt_time_hms(cur_pos, false);
        let dur_str = fmt_time_hms(max_pos, false);

        let seek_y = layout.seek_row.center().y;
        let (seek_left, seek_right) = if layout.is_compact {
            (layout.seek_row.left() + 4.0, layout.seek_row.right() - 4.0)
        } else {
            ((layout.seek_row.left() + 82.0).min(layout.seek_row.center().x - 20.0), (layout.seek_row.right() - 82.0).max(layout.seek_row.center().x + 20.0))
        };
        if !layout.is_compact {
            ui.painter().text(pos2(layout.seek_row.left() + 6.0, seek_y), Align2::LEFT_CENTER, &cur_str, font_mono(12.0), TEXT_PRIMARY);
            ui.painter().text(pos2(layout.seek_row.right() - 6.0, seek_y), Align2::RIGHT_CENTER, &dur_str, font_mono(12.0), TEXT_SECONDARY);
        } else {
            ui.painter().text(pos2(seek_left, seek_y + 16.0), Align2::LEFT_CENTER, &cur_str, font_mono(11.0), TEXT_PRIMARY);
            ui.painter().text(pos2(seek_right, seek_y + 16.0), Align2::RIGHT_CENTER, &dur_str, font_mono(11.0), TEXT_SECONDARY);
        }

        let seek_hit = Rect::from_min_max(pos2(seek_left, seek_y - 12.0), pos2(seek_right, seek_y + 12.0));
        let can_seek = has_dur && !snapshot.seek_blocked;
        let seek_resp = ui.allocate_rect(seek_hit, if can_seek { Sense::click_and_drag() } else { Sense::hover() });
        if can_seek && (seek_resp.hovered() || seek_resp.dragged()) { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        if seek_resp.dragged() {
            if !state.is_seeking {
                state.is_seeking = true;
                state.seek_hold = None;
            }
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let frac = ((p.x - seek_left) / (seek_right - seek_left).max(1.0)).clamp(0.0, 1.0);
                let target = snapshot.seek_target(f64::from(frac) * max_pos);
                state.position_preview = Some(target);
                push_osd(state, &format!("{} / {}", fmt_time_hms(target, false), dur_str));
            }
        } else if seek_resp.clicked() {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                let frac = ((p.x - seek_left) / (seek_right - seek_left).max(1.0)).clamp(0.0, 1.0);
                let target = snapshot.seek_target(f64::from(frac) * max_pos);
                state.is_seeking = false;
                state.position_preview = None;
                issue_smooth_seek(state, snapshot, target, command_sender);
                push_osd(state, &format!("{} / {}", fmt_time_hms(target, false), dur_str));
            }
        }
        if state.is_seeking && (seek_resp.drag_stopped() || !seek_resp.dragged()) {
            let target = state.position_preview.take().unwrap_or(snapshot.position_secs);
            state.is_seeking = false;
            issue_smooth_seek(state, snapshot, target, command_sender);
        }

        let frac = (cur_pos / max_pos).clamp(0.0, 1.0) as f32;
        let track_r = Rect::from_min_max(pos2(seek_left, seek_y - 2.0), pos2(seek_right, seek_y + 2.0));
        ui.painter().rect_filled(track_r, CornerRadius::same(2), TRACK_INACTIVE);
        paint_cache_ranges(ui, track_r, snapshot, 1.0, CornerRadius::same(2));
        let thumb_x = (track_r.left() + track_r.width() * frac).clamp(track_r.left() + 4.0, track_r.right() - 4.0);
        if frac > 0.001 {
            ui.painter().rect_filled(Rect::from_min_max(track_r.min, pos2(thumb_x, track_r.bottom())), CornerRadius::same(2), theme_accent);
        }
        paint_cached_back_edge(ui, track_r, thumb_x, snapshot, 1.0);
        if has_dur {
            for bm in &state.bookmarks {
                let cat_l = bm.category.to_ascii_lowercase();
                let color = segment_marker_color(&cat_l, theme_accent);
                let start_x = track_r.left()
                    + track_r.width() * (bm.start_secs / max_pos).clamp(0.0, 1.0) as f32;
                let end_time = bm.end_secs.or_else(|| {
                    if matches!(cat_l.as_str(), "credits" | "outro" | "preview") {
                        Some(max_pos)
                    } else {
                        None
                    }
                });
                if let Some(end_s) = end_time {
                    if end_s > bm.start_secs + 0.5 {
                        let end_x = track_r.left()
                            + track_r.width() * (end_s / max_pos).clamp(0.0, 1.0) as f32;
                        let span_r = Rect::from_min_max(
                            pos2(start_x, seek_y - 3.0),
                            pos2(end_x.max(start_x + 3.0), seek_y + 3.0),
                        );
                        ui.painter().rect_filled(span_r, CornerRadius::same(2), color);
                    }
                }
                ui.painter().rect_filled(
                    Rect::from_center_size(pos2(start_x, seek_y), vec2(3.0, 10.0)),
                    CornerRadius::same(1),
                    color,
                );
            }
            for ch in &snapshot.chapters {
                if ch.start_secs > 1.0 && ch.start_secs < max_pos - 1.0 {
                    let cx = track_r.left()
                        + track_r.width() * (ch.start_secs / max_pos).clamp(0.0, 1.0) as f32;
                    let gap_r = Rect::from_center_size(pos2(cx, seek_y), vec2(3.0, 8.0));
                    ui.painter().rect_filled(gap_r, CornerRadius::ZERO, BG_WINDOW);
                }
            }
        }
        let thumb_r = if seek_resp.hovered() || state.is_seeking { 6.0 } else { 5.0 };
        ui.painter().circle_filled(pos2(thumb_x, seek_y), thumb_r, Color32::WHITE);
        ui.painter().circle_stroke(pos2(thumb_x, seek_y), thumb_r, Stroke::new(2.0, theme_accent));
        if state.is_seeking || (seek_resp.hovered() && state.timeline_peek && can_seek) {
            let peek_pos = if state.is_seeking {
                cur_pos
            } else {
                ui.input(|i| i.pointer.hover_pos())
                    .map(|p| f64::from(((p.x - seek_left) / (seek_right - seek_left).max(1.0)).clamp(0.0, 1.0)) * max_pos)
                    .unwrap_or(cur_pos)
            };
            if snapshot.seek_target(peek_pos) != peek_pos {
                ui.painter().text(pos2(track_r.center().x, seek_y - 48.), Align2::CENTER_CENTER,
                    "Seeking is limited to buffered video", font_outfit_medium(13.), TEXT_PRIMARY);
            }
            let peek_pos = snapshot.seek_target(peek_pos);
            let px = (track_r.left() + track_r.width() * (peek_pos / max_pos).clamp(0.0, 1.0) as f32)
                .clamp(track_r.left() + 34.0, (track_r.right() - 34.0).max(track_r.left() + 34.0));
            let active_ch = snapshot
                .chapters
                .iter()
                .rfind(|c| peek_pos >= c.start_secs)
                .map(|c| c.title.as_str());
            let tip_txt = match active_ch {
                Some(ch_t) if !ch_t.trim().is_empty() => format!("{} · {}", fmt_time_hms(peek_pos, false), ch_t),
                _ => fmt_time_hms(peek_pos, false),
            };
            let g = layout_single_line(ui.ctx(), &tip_txt, font_mono(11.5), TEXT_PRIMARY, 220.0);
            let tw = (g.size().x + 18.0).max(60.0);
            let tip_r = Rect::from_center_size(pos2(px, seek_y - 28.0), vec2(tw, 24.0));
            ui.painter().rect_filled(tip_r, CornerRadius::same(8), SURFACE_PANEL);
            ui.painter().rect_stroke(tip_r, CornerRadius::same(8), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);
            ui.painter().galley(pos2(tip_r.center().x - g.size().x * 0.5, tip_r.center().y - g.size().y * 0.5), g, TEXT_PRIMARY);
        }

        let ctrl_y = layout.control_row.center().y;
        ui.painter().rect_filled(layout.left_pill, CornerRadius::same(14), PILL_BG);
        let vol_btn_r = Rect::from_center_size(pos2(layout.left_pill.left() + 23.0, ctrl_y), vec2(34.0, 34.0));
        let vol_ico = if snapshot.muted || snapshot.volume <= 0.1 { CnxIcon::Mute } else { CnxIcon::Volume };
        if cnx_icon_button(ui, Id::new("ctrl_vol"), vol_btn_r, vol_ico, 18.0, false, false, 1.0, "Mute (M)").clicked() {
            command_sender(PlayerCommand::SetMute { token: snapshot.token, muted: !snapshot.muted });
        }
        if !layout.is_narrow {
            let vs_rect = Rect::from_min_max(pos2(vol_btn_r.right() + 6.0, ctrl_y - 10.0), pos2(vol_btn_r.right() + 96.0, ctrl_y + 10.0));
            let vs_resp = ui.allocate_rect(vs_rect, Sense::click_and_drag());
            if vs_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
            let mut v = if snapshot.muted { 0.0 } else { snapshot.volume };
            if vs_resp.dragged() || vs_resp.clicked() {
                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                    let vf = ((p.x - vs_rect.left()) / vs_rect.width()).clamp(0.0, 1.0);
                    v = f64::from(vf) * valor_player::MAX_VOLUME;
                    command_sender(PlayerCommand::SetVolume { token: snapshot.token, volume: v });
                    if snapshot.muted { command_sender(PlayerCommand::SetMute { token: snapshot.token, muted: false }); }
                }
            }
            vs_resp.on_hover_text(format!("Volume {v:.0}% (boost above 100%)"));
            let vf = (v / valor_player::MAX_VOLUME).clamp(0.0, 1.0) as f32;
            let vt = Rect::from_min_max(pos2(vs_rect.left(), ctrl_y - 1.5), pos2(vs_rect.right(), ctrl_y + 1.5));
            ui.painter().rect_filled(vt, CornerRadius::same(2), TRACK_INACTIVE_SMALL);
            let kx = vt.left() + vt.width() * vf;
            if vf > 0.0 { ui.painter().rect_filled(Rect::from_min_max(vt.min, pos2(kx, vt.bottom())), CornerRadius::same(2), Color32::WHITE); }
            ui.painter().circle_filled(pos2(kx, ctrl_y), 5.0, Color32::WHITE);

            let spd_r = Rect::from_center_size(pos2(layout.left_pill.right() - 21.0, ctrl_y), vec2(30.0, 30.0));
            ui.painter().rect_filled(spd_r, CornerRadius::same(8), SURFACE_RAISED);
            if cnx_icon_button(ui, Id::new("ctrl_spd"), spd_r, CnxIcon::SpeedGauge, 16.0, state.panel == Some(PlayerPanel::Speed), false, 1.0, "Playback speed").clicked() {
                state.panel = if state.panel == Some(PlayerPanel::Speed) { None } else { Some(PlayerPanel::Speed) };
                state.subtitles_popup_open = false;
                panel_just_opened = true;
            }
        }

        let cx = layout.center_cluster.center().x;
        let play_d = if layout.is_narrow { 48.0 } else { 54.0 };
        let play_r = Rect::from_center_size(pos2(cx, ctrl_y), vec2(play_d, play_d));
        let play_resp = ui.allocate_rect(play_r, Sense::click());
        if play_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
        let scale = if play_resp.is_pointer_button_down_on() { 0.96 } else if play_resp.hovered() { 1.05 } else { 1.0 };
        ui.painter().add(big_play_shadow().as_shape(play_r, CornerRadius::same((play_d * 0.5) as u8)));
        ui.painter().circle_filled(play_r.center(), (play_d * 0.5) * scale, theme_accent);
        let is_playing = snapshot.state == PlaybackState::Playing;
        let play_ico = if is_playing { CnxIcon::PauseFilled } else { CnxIcon::PlayFilled };
        let glyph_c = if is_playing { play_r.center() } else { pos2(play_r.center().x + 1.0, play_r.center().y) };
        draw_cnx_icon(ui.painter(), Rect::from_center_size(glyph_c, vec2(24.0, 24.0)), play_ico, Color32::WHITE, 2.0);
        if play_resp.clicked() {
            if is_playing { command_sender(PlayerCommand::Pause { token: snapshot.token }); } else { command_sender(PlayerCommand::Play { token: snapshot.token }); }
        }

        let mut center_btns = vec![
            (-93.0, CnxIcon::Prev, "Previous", 0u8),
            (-51.0, CnxIcon::Replay10, "Replay 10s", 1u8),
            (50.0, CnxIcon::Forward10, "Forward 10s", 2u8),
            (93.0, CnxIcon::Next, "Next", 3u8),
        ];
        if !layout.is_narrow { center_btns.push((135.0, CnxIcon::StopSquare, "Stop", 4u8)); }
        for (dx, ico, tip, kind) in center_btns {
            let br = Rect::from_center_size(pos2(cx + dx, ctrl_y), vec2(40.0, 40.0));
            if cnx_icon_button(ui, Id::new(("ctr", kind)), br, ico, 22.0, false, true, 1.0, tip).clicked() {
                match kind {
                    0 => command_sender(PlayerCommand::Prev { token: snapshot.token }),
                    1 => {
                        let d = state.skip_secs.max(1.0);
                        crate::player_ui::issue_skip_rel(state, snapshot, -d, command_sender);
                        let new_pos = (snapshot.position_secs - d).max(0.0);
                        push_osd(state, &format!("-{:.0}s  ·  {} / {}", d, fmt_time_hms(new_pos, false), fmt_time_hms(snapshot.duration_secs, false)));
                    }
                    2 => {
                        let d = state.skip_secs.max(1.0);
                        crate::player_ui::issue_skip_rel(state, snapshot, d, command_sender);
                        let new_pos = (snapshot.position_secs + d).min(snapshot.duration_secs.max(0.0));
                        push_osd(state, &format!("+{:.0}s  ·  {} / {}", d, fmt_time_hms(new_pos, false), fmt_time_hms(snapshot.duration_secs, false)));
                    }
                    3 => command_sender(PlayerCommand::Next { token: snapshot.token }),
                    4 => {
                        command_sender(PlayerCommand::Pause { token: snapshot.token });
                        command_sender(PlayerCommand::Seek { token: snapshot.token, seconds: 0.0, exact: true });
                    }
                    _ => {}
                }
            }
        }

        ui.painter().rect_filled(layout.right_pill, CornerRadius::same(14), PILL_BG);
        let qual_pop_id = Id::new("cnx_quality_pop_open");
        let mut qual_pop_open: bool = ui.data(|d| d.get_temp(qual_pop_id)).unwrap_or(false);
        let mut right_btns: Vec<(CnxIcon, &str, bool, u8)> = Vec::new();
        if show_quality_btn {
            right_btns.push((CnxIcon::SpeedGauge, "Stream quality", qual_pop_open, 4));
        }
        if layout.is_narrow {
            right_btns.push((CnxIcon::Captions, "Subtitles & Audio", state.subtitles_popup_open, 1));
        } else {
            right_btns.push((CnxIcon::Bookmark, "Bookmarks (K / Ctrl+B)", state.panel == Some(PlayerPanel::Bookmarks), 0));
            right_btns.push((CnxIcon::Captions, "Subtitles & Audio (V / B)", state.subtitles_popup_open, 1));
        }
        right_btns.push((CnxIcon::Sliders, "Viewing options", state.panel == Some(PlayerPanel::Viewing), 2));
        right_btns.push((if state.is_fullscreen { CnxIcon::ExitFullscreen } else { CnxIcon::Fullscreen }, "Fullscreen (F)", false, 3));
        let mut qual_anchor_rect = layout.right_pill;
        for (idx, (ico, tip, act, kind)) in right_btns.iter().enumerate() {
            let br = Rect::from_min_size(pos2(layout.right_pill.left() + 5.0 + idx as f32 * 38.0, layout.right_pill.top() + 5.0), vec2(36.0, 36.0));
            if *kind == 4 {
                qual_anchor_rect = br;
            }
            if cnx_icon_button(ui, Id::new(("rp", *kind)), br, *ico, 20.0, *act, *act, 1.0, tip).clicked() {
                match kind {
                    0 => {
                        state.panel = if state.panel == Some(PlayerPanel::Bookmarks) { None } else { Some(PlayerPanel::Bookmarks) };
                        state.subtitles_popup_open = false;
                        qual_pop_open = false;
                        panel_just_opened = true;
                    }
                    1 => {
                        state.subtitles_popup_open = !state.subtitles_popup_open;
                        if state.subtitles_popup_open { state.panel = None; }
                        qual_pop_open = false;
                        panel_just_opened = true;
                    }
                    2 => {
                        state.panel = if state.panel == Some(PlayerPanel::Viewing) { None } else { Some(PlayerPanel::Viewing) };
                        state.subtitles_popup_open = false;
                        qual_pop_open = false;
                        panel_just_opened = true;
                    }
                    3 => {
                        state.is_fullscreen = !state.is_fullscreen;
                        action.toggle_fullscreen = Some(state.is_fullscreen);
                    }
                    4 => {
                        qual_pop_open = !qual_pop_open;
                        if qual_pop_open && show_quality_btn {
                            state.panel = None;
                            state.subtitles_popup_open = false;
                        }
                        panel_just_opened = true;
                    }
                    _ => {}
                }
            }
        }
        if qual_pop_open {
            let items: Vec<(String, usize)> = if !state.remote_resolutions.is_empty() {
                state
                    .remote_resolutions
                    .iter()
                    .enumerate()
                    .map(|(i, (lbl, _))| (lbl.clone(), i))
                    .collect()
            } else {
                vec![(
                    if snapshot.video_height > 0 {
                        format!("{}p (Original)", snapshot.video_height)
                    } else {
                        "Original".to_string()
                    },
                    0,
                )]
            };
            let qp_w = 196.0_f32;
            let qp_h = 34.0 + items.len() as f32 * 30.0 + 8.0;
            let qp_pos = pos2(
                (qual_anchor_rect.center().x - qp_w * 0.5).clamp(layout.video.left() + 8.0, layout.video.right() - qp_w - 8.0),
                layout.right_pill.top() - qp_h - 10.0,
            );
            let qp_rect = Rect::from_min_size(qp_pos, vec2(qp_w, qp_h));
            if !panel_just_opened && ui.input(|i| i.pointer.any_click()) {
                if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                    if !qp_rect.contains(p) {
                        qual_pop_open = false;
                    }
                }
            }
            egui::Area::new(Id::new("cnx_quality_pop"))
                .order(Order::Foreground)
                .fixed_pos(qp_pos)
                .show(ui.ctx(), |ui| {
                    ui.painter().rect_filled(qp_rect, CornerRadius::same(12), PILL_BG_SOLID);
                    ui.painter().rect_stroke(qp_rect, CornerRadius::same(12), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);
                    ui.painter().text(
                        pos2(qp_rect.left() + 12.0, qp_rect.top() + 16.0),
                        Align2::LEFT_CENTER,
                        "Quality",
                        font_outfit_semibold(12.0),
                        TEXT_SECONDARY,
                    );
                    // Auto row subtitle: where Auto landed + why (live
                    // throughput). Snapshot carries both from player core.
                    if snapshot.active_quality.eq_ignore_ascii_case("auto") || snapshot.auto_quality_height > 0 {
                        let sub = if snapshot.auto_quality_height > 0 {
                            format!("Auto · {}p · {:.1} Mbps", snapshot.auto_quality_height, snapshot.measured_bw_kbps as f64 / 1000.0)
                        } else if snapshot.measured_bw_kbps > 0 {
                            format!("Auto · {:.1} Mbps", snapshot.measured_bw_kbps as f64 / 1000.0)
                        } else {
                            "Auto".to_string()
                        };
                        ui.painter().text(
                            pos2(qp_rect.right() - 12.0, qp_rect.top() + 16.0),
                            Align2::RIGHT_CENTER,
                            sub,
                            font_mono(10.0),
                            TEXT_SECONDARY,
                        );
                    }
                    for (idx, (lbl, opt_idx)) in items.iter().enumerate() {
                        let br = Rect::from_min_size(pos2(qp_rect.left() + 6.0, qp_rect.top() + 30.0 + idx as f32 * 30.0), vec2(qp_w - 12.0, 26.0));
                        let resp = ui.allocate_rect(br, Sense::click());
                        let act = state.active_remote_resolution_idx == *opt_idx;
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                            ui.painter().rect_filled(br, CornerRadius::same(7), Color32::from_white_alpha(18));
                        }
                        if act {
                            ui.painter().rect_filled(br, CornerRadius::same(7), ACCENT_TINT);
                        }
                        let row_lbl = if lbl.eq_ignore_ascii_case("auto") && snapshot.auto_quality_height > 0 {
                            format!("Auto ({}p)", snapshot.auto_quality_height)
                        } else { lbl.clone() };
                        ui.painter().text(
                            pos2(br.left() + 10.0, br.center().y),
                            Align2::LEFT_CENTER,
                            &row_lbl,
                            font_outfit_medium(12.0),
                            if act { ACCENT } else { TEXT_PRIMARY },
                        );
                        if resp.clicked() {
                            if state.remote_resolutions.len() > 1 {
                                action.switch_remote_resolution = Some(*opt_idx);
                            }
                            qual_pop_open = false;
                        }
                    }
                });
        }
        ui.data_mut(|d| d.insert_temp(qual_pop_id, qual_pop_open));
        ui.set_opacity(opacity);
    }

    let selected_panel = active_player_panel(state);
    let panel_rect = if selected_panel == active_panel {
        layout.panel
    } else {
        compute_layout(win_rect, 1.0, full_layout, selected_panel, show_quality_btn).panel
    };
    if let (Some(pk), Some(p_rect)) = (selected_panel, panel_rect) {
        match pk {
            PanelKind::Viewing => show_viewing_panel(ui, p_rect, layout.is_sheet, snapshot, state, &mut action, command_sender, panel_just_opened),
            PanelKind::SubsAudio => show_subs_audio_panel(ui, p_rect, layout.is_sheet, snapshot, state, &mut action, command_sender, panel_just_opened),
            PanelKind::Queue => show_queue_panel(ui, p_rect, layout.is_sheet, snapshot, state, command_sender, panel_just_opened),
            PanelKind::Bookmarks => show_bookmarks_popover(ui, p_rect, snapshot, state, &mut action, command_sender, panel_just_opened),
        }
    }
    if state.licences_dialog_open {
        show_licences_dialog(ui, win_rect, state);
    }

    if state.panel == Some(PlayerPanel::Speed) {
        let sp_w = 68.0_f32;
        let sp_h = 236.0_f32;
        let sp_pos = pos2(layout.left_pill.right() - sp_w * 0.5 - 21.0, layout.left_pill.top() - sp_h - 10.0);
        let sp_rect = Rect::from_min_size(sp_pos, vec2(sp_w, sp_h));
        if !panel_just_opened && ui.input(|i| i.pointer.any_click()) {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                if !sp_rect.contains(p) {
                    state.panel = None;
                }
            }
        }
        egui::Area::new(Id::new("cnx_speed_pop"))
            .order(Order::Foreground)
            .fixed_pos(sp_pos)
            .show(ui.ctx(), |ui| {
                ui.painter().rect_filled(sp_rect, CornerRadius::same(14), SURFACE_PANEL);
                ui.painter().rect_stroke(sp_rect, CornerRadius::same(14), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);
                draw_cnx_icon(ui.painter(), Rect::from_center_size(pos2(sp_rect.center().x, sp_rect.top() + 18.0), vec2(15.0, 15.0)), CnxIcon::SpeedGauge, TEXT_SECONDARY, 1.5);
                for (idx, spd) in [0.5_f64, 0.75, 1.0, 1.25, 1.5, 2.0].iter().enumerate() {
                    let br = Rect::from_min_size(pos2(sp_rect.left() + 6.0, sp_rect.top() + 34.0 + idx as f32 * 32.0), vec2(sp_w - 12.0, 28.0));
                    let resp = ui.allocate_rect(br, Sense::click());
                    let act = (snapshot.speed - *spd).abs() < 0.05;
                    if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                    if act {
                        ui.painter().rect_filled(br, CornerRadius::same(8), ACCENT_CONTAINER);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(br, CornerRadius::same(8), SURFACE_HOVER);
                    }
                    ui.painter().text(br.center(), Align2::CENTER_CENTER, format!("{spd}×"), font_mono(12.0), if act { ACCENT_CONTAINER_TEXT } else { TEXT_PRIMARY });
                    if resp.clicked() {
                        command_sender(PlayerCommand::SetSpeed { token: snapshot.token, speed: *spd });
                        state.panel = None;
                    }
                }
            });
    }

    handle_cnx_segment_skip(ui, win_rect, &layout, snapshot, state, &mut action, command_sender, theme_accent);

    show_window_actions(ui, win_rect, state, &mut action);

    if let Some(raw_err) = error {
        match crate::playback_dialog::show(ui.ctx(), raw_err, false) {
            Some(crate::playback_dialog::Choice::Retry) => {
                action.retry_playback = true;
                command_sender(PlayerCommand::Retry { token: snapshot.token });
            }
            Some(crate::playback_dialog::Choice::Back) => action.leave = true,
            None => {}
        }
    }

    if ui.data(|d| d.get_temp::<bool>(debug_id)).unwrap_or(false) {
        let ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        let fps = if ms > 0.01 { (1000.0 / ms).min(999.0) } else { 999.0 };
        let hist_id = Id::new("cnx_ft_hist");
        let mut hist = ui.data(|d| d.get_temp::<Vec<f32>>(hist_id)).unwrap_or_default();
        hist.push(ms);
        if hist.len() > 60 { hist.remove(0); }
        ui.data_mut(|d| d.insert_temp(hist_id, hist.clone()));

        for (r, col) in [
            (layout.title_bar, Color32::YELLOW),
            (layout.video, Color32::from_rgb(56, 189, 248)),
            (layout.title_block, Color32::GREEN),
            (layout.top_pill, Color32::GREEN),
            (layout.seek_row, Color32::from_rgb(244, 114, 182)),
            (layout.left_pill, Color32::GREEN),
            (layout.center_cluster, Color32::GREEN),
            (layout.right_pill, Color32::GREEN),
        ] {
            ui.painter().rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, col), StrokeKind::Inside);
        }
        if let Some(pr) = layout.panel {
            ui.painter().rect_stroke(pr, CornerRadius::ZERO, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
        }
        let dbg_r = Rect::from_min_size(pos2(win_rect.left() + 12.0, layout.video.top() + 68.0), vec2(210.0, 66.0));
        ui.painter().rect_filled(dbg_r, CornerRadius::same(8), Color32::from_rgba_unmultiplied(0, 0, 0, 200));
        ui.painter().text(
            pos2(dbg_r.left() + 8.0, dbg_r.top() + 8.0),
            Align2::LEFT_TOP,
            format!("CPU: {ms:.2} ms  ({fps:.0} fps)  ppp:{cur_ppp:.2}"),
            font_mono(10.5),
            if ms < 16.0 { Color32::from_rgb(74, 222, 128) } else { Color32::from_rgb(248, 113, 113) },
        );
        for (i, v) in hist.iter().enumerate() {
            let bh = (*v / 16.6 * 28.0).clamp(2.0, 28.0);
            let bx = dbg_r.left() + 8.0 + i as f32 * 3.2;
            let bar_col = if *v < 8.0 { Color32::from_rgb(74, 222, 128) } else if *v < 16.0 { ACCENT } else { Color32::RED };
            ui.painter().rect_filled(Rect::from_min_size(pos2(bx, dbg_r.bottom() - 6.0 - bh), vec2(2.5, bh)), CornerRadius::ZERO, bar_col);
        }
    }

    action
}

pub(crate) fn show_viewing_panel(
    ui: &mut Ui,
    p_rect: Rect,
    is_sheet: bool,
    snapshot: &PlayerSnapshot,
    state: &mut PlayerUiState,
    action: &mut PlayerUiAction,
    command_sender: &mut dyn FnMut(PlayerCommand),
    just_opened: bool,
) {
    if !just_opened && ui.input(|i| i.pointer.any_click()) {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if !p_rect.contains(p) {
                state.panel = None;
                return;
            }
        }
    }

    let dragging_pic_id = Id::new("cnx_dragging_pic");
    let was_dragging = ui.data(|d| d.get_temp::<bool>(dragging_pic_id)).unwrap_or(false);
    let mut is_dragging_now = false;

    egui::Area::new(Id::new("cnx_viewing_panel"))
        .fade_in(false)
        .order(Order::Foreground)
        .fixed_pos(p_rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(p_rect);
            let (outer_r, _) = ui.allocate_exact_size(p_rect.size(), Sense::hover());
            ui.painter().add(panel_shadow().as_shape(outer_r, CornerRadius::same(R_PANEL)));
            ui.painter().rect_filled(outer_r, CornerRadius::same(R_PANEL), SURFACE_PANEL);
            ui.painter().rect_stroke(outer_r, CornerRadius::same(R_PANEL), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);

            let inner = outer_r.shrink(S18);
            let mut cui = ui.new_child(UiBuilder::new().max_rect(inner));
            cui.set_max_size(inner.size());

            if is_sheet {
                cui.horizontal(|ui| {
                    let (bk, b_resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(bk.center(), vec2(16.0, 16.0)), CnxIcon::Back, TEXT_PRIMARY, 1.75);
                    if b_resp.clicked() { state.panel = None; }
                    let hr = Rect::from_center_size(pos2(inner.center().x, bk.center().y), vec2(36.0, 4.0));
                    ui.painter().rect_filled(hr, CornerRadius::same(2), Color32::from_white_alpha(77));
                });
                cui.add_space(6.0);
            }

            let mut view_changed = false;
            let mut pic_changed = false;
            let mut tm_changed = false;
            let mut crop_changed = false;
            let mut settings_changed = false;

            let header_w = inner.width();
            let btns_w = if state.viewing_tab <= 1 { 104.0 } else { 36.0 };
            let text_max_w = (header_w - btns_w - 12.0).max(80.0);
            cui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(text_max_w, 44.0), Layout::top_down(Align::Min), |ui| {
                    ui.label(RichText::new("Viewing options").font(font_outfit_semibold(17.0)).color(TEXT_PRIMARY));
                    let fname = snapshot.title.clone().unwrap_or_else(|| "Current media".into());
                    let g = layout_single_line(ui.ctx(), &format!("Tweak how '{fname}' looks"), font_outfit_regular(11.0), TEXT_SECONDARY, text_max_w);
                    ui.painter().galley(ui.cursor().min, g, TEXT_SECONDARY);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cr, c_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                    if c_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                    ui.painter().circle_filled(cr.center(), 16.0, if c_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(cr.center(), vec2(14.0, 14.0)), CnxIcon::CloseX, TEXT_PRIMARY, 1.75);
                    if c_resp.clicked() { state.panel = None; }
                    if state.viewing_tab <= 1 {
                        ui.add_space(8.0);
                        let (rr, r_resp) = ui.allocate_exact_size(vec2(60.0, 30.0), Sense::click());
                        if r_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                        ui.painter().rect_filled(rr, CornerRadius::same(R_BTN), if r_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                        ui.painter().text(rr.center(), Align2::CENTER_CENTER, "Reset", font_outfit_semibold(12.0), TEXT_PRIMARY);
                        if r_resp.clicked() {
                            state.viewing_preset = "off".into();
                            state.picture_lighting = 0;
                            state.picture_contrast = 0;
                            state.picture_vibrance = 0;
                            state.picture_shadows = 0;
                            state.picture_sharpness = 0;
                            state.picture_hue = 0;
                            state.picture_deband = true;
                            state.picture_hdr_boost = 0;
                            state.picture_fit_mode = "fill".into();
                            state.view_aspect = "auto".into();
                            state.view_crop = "auto".into();
                            state.view_zoom = 0.0;
                            state.view_panscan = 1.0;
                            state.view_ab_a = None;
                            state.view_ab_b = None;
                            state.hdr_tm_enabled = true;
                            state.hdr_tm_strength = 1;
                            pic_changed = true;
                            view_changed = true;
                            tm_changed = true;
                            crop_changed = true;
                            settings_changed = true;
                        }
                    }
                });
            });
            cui.add_space(12.0);

            if let Some(next_t) = cnx_segmented(
                &mut cui,
                Id::new("view_tabs"),
                &[
                    (Some(CnxIcon::VideoTab), "Video"),
                    (Some(CnxIcon::PlaybackTab), "Playback"),
                    (Some(CnxIcon::ChaptersTab), "Chapters"),
                    (Some(CnxIcon::InfoTab), "Info"),
                ],
                state.viewing_tab as usize,
                inner.width(),
                false,
            ) {
                state.viewing_tab = next_t as u8;
            }
            cui.add_space(12.0);

            let body_h = cui.available_height().max(80.0);
            egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, false]).show(&mut cui, |ui| {
                match state.viewing_tab {
                    0 => {
                        if snapshot.is_dolby_vision || snapshot.is_hdr || snapshot.is_10bit {
                            ui.horizontal(|ui| {
                                let badge_txt = if snapshot.is_dolby_vision {
                                    "Dolby Vision"
                                } else if snapshot.is_hdr && snapshot.is_10bit {
                                    "10-bit HDR"
                                } else if snapshot.is_hdr {
                                    "HDR10"
                                } else {
                                    "10-bit"
                                };
                                egui::Frame::new()
                                    .fill(ACCENT_TINT)
                                    .stroke(Stroke::new(1.0, ACCENT))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(badge_txt).font(font_outfit_semibold(10.5)).color(ACCENT));
                                    });
                                if let Some(ref pf) = snapshot.pixel_format {
                                    ui.label(RichText::new(pf).font(font_mono(10.5)).color(TEXT_SECONDARY));
                                }
                            });
                            ui.add_space(10.0);
                        }
                        ui.label(RichText::new("Preset").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            for (id, lbl, l, c, v, g) in [
                                ("off", "Off", 0, 0, 0, 0),
                                ("cinema", "Cinema", -4, 10, 8, 4),
                                ("vivid", "Vivid", 4, 14, 24, 2),
                                ("darkroom", "Dark room", -8, 12, 4, 10),
                                ("sports", "Sports", 6, 10, 16, 0),
                            ] {
                                if cnx_chip_button(ui, lbl, state.viewing_preset == id, false) {
                                    state.viewing_preset = id.into();
                                    state.picture_lighting = l;
                                    state.picture_contrast = c;
                                    state.picture_vibrance = v;
                                    state.picture_shadows = g;
                                    pic_changed = true;
                                }
                            }
                        });
                        ui.add_space(14.0);

                        let dragging_any = ui.input(|i| i.pointer.primary_down());
                        ui.columns(2, |cols| {
                            if cnx_bipolar_slider(&mut cols[0], Id::new("sl_br"), "Brightness", &mut state.picture_lighting, -100, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }
                            cols[0].add_space(10.0);
                            if cnx_bipolar_slider(&mut cols[0], Id::new("sl_sat"), "Saturation", &mut state.picture_vibrance, -100, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }
                            cols[0].add_space(10.0);
                            if cnx_bipolar_slider(&mut cols[0], Id::new("sl_hue"), "Hue", &mut state.picture_hue, -100, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }
                            cols[0].add_space(10.0);
                            if cnx_bipolar_slider(&mut cols[0], Id::new("sl_sharp"), "Sharpness", &mut state.picture_sharpness, -100, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }

                            if cnx_bipolar_slider(&mut cols[1], Id::new("sl_con"), "Contrast", &mut state.picture_contrast, -100, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }
                            cols[1].add_space(10.0);
                            if cnx_bipolar_slider(&mut cols[1], Id::new("sl_gam"), "Gamma", &mut state.picture_shadows, -100, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }
                            cols[1].add_space(10.0);
                            if cnx_bipolar_slider(&mut cols[1], Id::new("sl_hdrb"), "HDR Boost", &mut state.picture_hdr_boost, 0, 100, false) {
                                pic_changed = true;
                                if dragging_any { is_dragging_now = true; }
                            }
                        });
                        if is_dragging_now && !was_dragging {
                            if snapshot.state == PlaybackState::Playing {
                                state.picture_was_playing_before_drag = true;
                                command_sender(PlayerCommand::Pause { token: snapshot.token });
                            }
                        } else if !dragging_any && was_dragging && state.picture_was_playing_before_drag {
                            state.picture_was_playing_before_drag = false;
                            command_sender(PlayerCommand::Play { token: snapshot.token });
                        }
                        ui.data_mut(|d| {
                            d.insert_temp(dragging_pic_id, dragging_any && (was_dragging || is_dragging_now));
                        });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.set_height(36.0);
                            ui.label(RichText::new("Deband (reduce banding)").font(font_outfit_medium(12.5)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("deband_tog"), &mut state.picture_deband) {
                                    pic_changed = true;
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.set_height(36.0);
                            ui.label(RichText::new("HDR Tone-Mapping").font(font_outfit_medium(12.5)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("hdr_tm_tog"), &mut state.hdr_tm_enabled) {
                                    tm_changed = true;
                                    settings_changed = true;
                                }
                            });
                        });
                        if state.hdr_tm_enabled {
                            ui.add_space(4.0);
                            if let Some(p) = cnx_segmented(
                                ui,
                                Id::new("hdr_tm_str_seg"),
                                &[(None, "Light"), (None, "Medium"), (None, "Strong")],
                                state.hdr_tm_strength.min(2) as usize,
                                ui.available_width(),
                                false,
                            ) {
                                state.hdr_tm_strength = p as u8;
                                tm_changed = true;
                                settings_changed = true;
                            }
                        }

                        ui.add_space(12.0);
                        ui.label(RichText::new("Picture fit (C)").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
                        ui.add_space(6.0);
                        let fit_idx = match state.picture_fit_mode.as_str() {
                            "fit" => 0, "fill" => 1, "100" => 2, "150" => 3, _ => 4,
                        };
                        if let Some(picked) = cnx_segmented(
                            ui,
                            Id::new("pic_fit_seg"),
                            &[(None, "Fit"), (None, "Fill"), (None, "100%"), (None, "150%"), (None, "Stretch")],
                            fit_idx,
                            ui.available_width(),
                            false,
                        ) {
                            let modes = ["fit", "fill", "100", "150", "stretch"];
                            state.picture_fit_mode = modes[picked].into();
                            match picked {
                                0 => { state.view_panscan = 0.0; state.view_zoom = 0.0; command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true }); }
                                1 => { state.view_panscan = 1.0; state.view_zoom = 0.0; command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true }); }
                                2 => { state.view_panscan = 0.0; state.view_zoom = 0.0; command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true }); }
                                3 => { state.view_panscan = 0.0; state.view_zoom = 0.585; command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true }); }
                                _ => { state.view_panscan = 0.0; state.view_zoom = 0.0; command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: false }); }
                            }
                            view_changed = true;
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.set_height(34.0);
                            ui.label(RichText::new("Zoom").font(font_outfit_medium(12.5)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_chip_button(ui, "Reset", (state.view_zoom).abs() < 0.01, false) {
                                    state.view_zoom = 0.0;
                                    view_changed = true;
                                }
                                if cnx_chip_button(ui, "+", false, false) {
                                    state.view_zoom = (state.view_zoom + 0.1).min(1.5);
                                    view_changed = true;
                                }
                                let zoom_pct = ((2.0_f64).powf(state.view_zoom) * 100.0).round();
                                ui.label(RichText::new(format!("{:.0}%", zoom_pct)).font(font_mono(11.5)).color(TEXT_SECONDARY));
                                if cnx_chip_button(ui, "-", false, false) {
                                    state.view_zoom = (state.view_zoom - 0.1).max(-0.6);
                                    view_changed = true;
                                }
                            });
                        });
                        if state.remote_resolutions.len() > 1 {
                            ui.add_space(12.0);
                            ui.label(RichText::new("Stream resolution").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                for (idx, (lbl, _)) in state.remote_resolutions.clone().iter().enumerate() {
                                    if cnx_chip_button(ui, lbl, state.active_remote_resolution_idx == idx, false) {
                                        action.switch_remote_resolution = Some(idx);
                                    }
                                }
                            });
                        }
                    }
                    1 => {
                        if state.remote_resolutions.len() > 1 {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Stream resolution").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some((cur_lbl, _)) = state.remote_resolutions.get(state.active_remote_resolution_idx) {
                                        ui.label(RichText::new(cur_lbl).font(font_mono(11.0)).color(ACCENT));
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                for (idx, (lbl, _)) in state.remote_resolutions.clone().iter().enumerate() {
                                    if cnx_chip_button(ui, lbl, state.active_remote_resolution_idx == idx, false) {
                                        action.switch_remote_resolution = Some(idx);
                                    }
                                }
                            });
                            ui.add_space(12.0);
                            ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                            ui.add_space(8.0);
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Playback speed").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(format!("{:.2}×", snapshot.speed)).font(font_mono(11.0)).color(ACCENT));
                            });
                        });
                        ui.add_space(8.0);
                        let speeds = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
                        let sp_idx = speeds.iter().position(|&s| (s - snapshot.speed).abs() < 0.05).unwrap_or(2);
                        if let Some(p) = cnx_segmented(
                            ui,
                            Id::new("pb_speed_seg"),
                            &[(None, "0.5×"), (None, "0.75×"), (None, "1×"), (None, "1.25×"), (None, "1.5×"), (None, "2×")],
                            sp_idx,
                            ui.available_width(),
                            true,
                        ) {
                            command_sender(PlayerCommand::SetSpeed { token: snapshot.token, speed: speeds[p] });
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.set_height(47.0);
                            ui.label(RichText::new("Repeat").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let cur = match snapshot.repeat { RepeatMode::Off => "Play next", RepeatMode::One => "Repeat one", RepeatMode::All => "Repeat all" };
                                if let Some(i) = cnx_select(ui, Id::new("rep_sel"), 208.0, 32.0, cur, &["Play next", "Repeat one", "Repeat all"], false) {
                                    let mode = match i { 1 => RepeatMode::One, 2 => RepeatMode::All, _ => RepeatMode::Off };
                                    command_sender(PlayerCommand::SetRepeat { token: snapshot.token, mode });
                                }
                            });
                        });
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                        ui.horizontal(|ui| {
                            ui.set_height(47.0);
                            ui.label(RichText::new("A-B repeat").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let has_a = state.view_ab_a.is_some();
                                let (br, b_resp) = ui.allocate_exact_size(vec2(104.0, 30.0), if has_a { Sense::click() } else { Sense::hover() });
                                ui.painter().rect_filled(br, CornerRadius::same(R_BTN), SURFACE_RAISED);
                                ui.painter().text(br.center(), Align2::CENTER_CENTER, "Set point B", font_outfit_medium(12.0), if has_a { TEXT_PRIMARY } else { TEXT_DISABLED });
                                if has_a && b_resp.clicked() { state.view_ab_b = Some(snapshot.position_secs); view_changed = true; }
                                ui.add_space(8.0);
                                let (ar, a_resp) = ui.allocate_exact_size(vec2(104.0, 30.0), Sense::click());
                                ui.painter().rect_filled(ar, CornerRadius::same(R_BTN), if a_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                                ui.painter().text(ar.center(), Align2::CENTER_CENTER, "Set point A", font_outfit_medium(12.0), TEXT_PRIMARY);
                                if a_resp.clicked() { state.view_ab_a = Some(snapshot.position_secs); view_changed = true; }
                            });
                        });
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                        ui.horizontal(|ui| {
                            ui.set_height(47.0);
                            ui.label(RichText::new("Audio Only").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("aud_only_tog"), &mut state.audio_only) {
                                    command_sender(PlayerCommand::SetAudioOnly { token: snapshot.token, enabled: state.audio_only });
                                }
                            });
                        });
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                        ui.horizontal(|ui| {
                            ui.set_height(44.0);
                            ui.label(RichText::new("Auto-skip Intro & Recap").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("auto_intro_tog"), &mut state.auto_skip_intro) {
                                    settings_changed = true;
                                }
                            });
                        });
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                        ui.horizontal(|ui| {
                            ui.set_height(44.0);
                            ui.label(RichText::new("Auto-skip Credits / Play Next").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("auto_outro_tog"), &mut state.auto_skip_outro) {
                                    settings_changed = true;
                                }
                            });
                        });
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                        ui.horizontal(|ui| {
                            ui.set_height(44.0);
                            ui.label(RichText::new("Timeline peek thumbnails").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("tl_peek_tog"), &mut state.timeline_peek) {
                                    settings_changed = true;
                                }
                            });
                        });
                        ui.painter().hline(ui.available_rect_before_wrap().x_range(), round_px(ui, ui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
                        ui.horizontal(|ui| {
                            ui.set_height(44.0);
                            ui.label(RichText::new("Ambiance glow").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if cnx_toggle(ui, Id::new("amb_glow_tog"), &mut state.ambiance_glow) {
                                    settings_changed = true;
                                }
                            });
                        });
                    }
                    2 => {
                        if snapshot.chapters.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| { ui.label(RichText::new("No chapters").font(font_outfit_regular(13.0)).color(TEXT_SECONDARY)); });
                        } else {
                            for ch in &snapshot.chapters {
                                let (rr, r_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                                let active = snapshot.position_secs >= ch.start_secs;
                                if active { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), ACCENT_TINT); }
                                else if r_resp.hovered() { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), SURFACE_HOVER); }
                                ui.painter().text(pos2(rr.left() + 12.0, rr.center().y), Align2::LEFT_CENTER, fmt_time_hms(ch.start_secs, false), font_mono(12.0), ACCENT);
                                let g = layout_single_line(ui.ctx(), &ch.title, font_outfit_medium(13.0), TEXT_PRIMARY, (rr.width() - 84.0).max(40.0));
                                ui.painter().galley(pos2(rr.left() + 72.0, rr.center().y - g.size().y * 0.5), g, TEXT_PRIMARY);
                                if r_resp.clicked() { command_sender(PlayerCommand::Seek { token: snapshot.token, seconds: ch.start_secs, exact: true }); }
                            }
                        }
                    }
                    _ => {
                        let fname = snapshot.path.as_ref().filter(|p| !valor_player::is_network_source(p))
                            .and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string())
                            .or_else(|| snapshot.title.clone()).unwrap_or_else(|| "—".into());
                        let loc = snapshot.path.as_ref().and_then(|p| p.parent()).map(|d| d.to_string_lossy().to_string()).unwrap_or_else(|| "—".into());
                        let size_s = if snapshot.file_size_bytes > 0 { format!("{:.2} GB", snapshot.file_size_bytes as f64 / 1_073_741_824.0) } else { "—".into() };
                        let dur_s = fmt_time_hms(snapshot.duration_secs, false);
                        let res_s = if snapshot.video_width > 0 { format!("{} × {}", snapshot.video_width, snapshot.video_height) } else { "—".into() };
                        let fps_s = if snapshot.video_fps > 0.0 { format!("{:.3} fps", snapshot.video_fps) } else { "—".into() };
                        let codec_s = snapshot.video_codec.clone().unwrap_or_else(|| "—".into());
                        let aud_s = snapshot.tracks.iter().filter(|t| t.kind == "audio").count().to_string();
                        let sub_s = snapshot.tracks.iter().filter(|t| t.kind == "sub").count().to_string();
                        let row_w = ui.available_width();
                        let val_max_w = (row_w - 132.0).max(80.0);
                        for (k, v) in [
                            ("File", fname), ("Location", loc), ("Size", size_s), ("Duration", dur_s),
                            ("Video resolution", res_s), ("Video framerate", fps_s), ("Video codec", codec_s),
                            ("Audio streams", aud_s), ("Text streams", sub_s),
                        ] {
                            let g = elide_middle(ui.ctx(), &v, font_outfit_medium(13.0), val_max_w);
                            let rh = (g.size().y + 16.0).max(44.0);
                            let (rr, r_resp) = ui.allocate_exact_size(vec2(row_w, rh), Sense::click());
                            if r_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                            ui.painter().text(pos2(rr.left(), rr.center().y), Align2::LEFT_CENTER, k, font_outfit_regular(12.0), TEXT_SECONDARY);
                            ui.painter().galley(pos2(rr.right() - g.size().x, rr.center().y - g.size().y * 0.5), g, TEXT_PRIMARY);
                            ui.painter().hline(rr.x_range(), round_px(ui, rr.bottom()), Stroke::new(1.0, BORDER_HAIRLINE));
                            if r_resp.clicked() {
                                ui.ctx().copy_text(v.clone());
                            }
                            r_resp.on_hover_text(v);
                        }
                        ui.add_space(10.0);
                        if ui.add(egui::Label::new(RichText::new("Open-source licences").font(font_outfit_medium(12.5)).color(ACCENT)).sense(Sense::click())).clicked() {
                            state.licences_dialog_open = true;
                        }
                    }
                }
            });

            if pic_changed {
                command_sender(PlayerCommand::SetPictureControls {
                    token: snapshot.token,
                    enabled: true,
                    lighting: state.picture_lighting,
                    shadows: state.picture_shadows,
                    contrast: state.picture_contrast,
                    sharpness: state.picture_sharpness,
                    vibrance: state.picture_vibrance,
                    hue: state.picture_hue,
                    deband: state.picture_deband,
                    hdr_boost: state.picture_hdr_boost,
                });
            }
            if view_changed {
                command_sender(PlayerCommand::SetViewingOptions {
                    token: snapshot.token,
                    aspect: state.view_aspect.clone(),
                    zoom: state.view_zoom,
                    panscan: state.view_panscan,
                    rotate: state.view_rotate,
                    hflip: state.view_hflip,
                    vflip: state.view_vflip,
                    ab_a: state.view_ab_a,
                    ab_b: state.view_ab_b,
                });
            }
            if tm_changed {
                command_sender(PlayerCommand::SetHdrToneMapping {
                    token: snapshot.token,
                    enabled: state.hdr_tm_enabled,
                    strength: state.hdr_tm_strength,
                });
            }
            if crop_changed {
                command_sender(PlayerCommand::SetCrop {
                    token: snapshot.token,
                    crop: state.view_crop.clone(),
                });
            }
            if settings_changed {
                action.viewing_settings_dirty = true;
            }
        });
}

pub(crate) fn show_subs_audio_panel(
    ui: &mut Ui,
    p_rect: Rect,
    is_sheet: bool,
    snapshot: &PlayerSnapshot,
    state: &mut PlayerUiState,
    action: &mut PlayerUiAction,
    command_sender: &mut dyn FnMut(PlayerCommand),
    just_opened: bool,
) {
    if !just_opened && ui.input(|i| i.pointer.any_click()) {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if !p_rect.contains(p) {
                state.subtitles_popup_open = false;
                return;
            }
        }
    }
    let single_pane = p_rect.width() < 560.0;

    egui::Area::new(Id::new("cnx_subs_audio_panel"))
        .order(Order::Foreground)
        .fixed_pos(p_rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(p_rect);
            let (outer_r, _) = ui.allocate_exact_size(p_rect.size(), Sense::hover());
            ui.painter().add(panel_shadow().as_shape(outer_r, CornerRadius::same(R_PANEL)));
            ui.painter().rect_filled(outer_r, CornerRadius::same(R_PANEL), SURFACE_PANEL);
            ui.painter().rect_stroke(outer_r, CornerRadius::same(R_PANEL), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);

            let inner = outer_r.shrink(S18);
            let mut cui = ui.new_child(UiBuilder::new().max_rect(inner));
            cui.set_max_size(inner.size());

            if is_sheet {
                cui.horizontal(|ui| {
                    let (bk, b_resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(bk.center(), vec2(16.0, 16.0)), CnxIcon::Back, TEXT_PRIMARY, 1.75);
                    if b_resp.clicked() { state.subtitles_popup_open = false; }
                    let hr = Rect::from_center_size(pos2(inner.center().x, bk.center().y), vec2(36.0, 4.0));
                    ui.painter().rect_filled(hr, CornerRadius::same(2), Color32::from_white_alpha(77));
                });
                cui.add_space(6.0);
            }

            cui.horizontal(|ui| {
                let cur_tab = if state.tracks_popover_tab == 0 { 1 } else { 0 };
                if let Some(picked) = cnx_segmented(
                    ui,
                    Id::new("sa_tabs"),
                    &[(Some(CnxIcon::Captions), "Subtitles"), (Some(CnxIcon::Volume), "Audio")],
                    cur_tab,
                    212.0,
                    false,
                ) {
                    state.tracks_popover_tab = if picked == 0 { 1 } else { 0 };
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cr, c_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                    if c_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                    ui.painter().circle_filled(cr.center(), 16.0, if c_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(cr.center(), vec2(14.0, 14.0)), CnxIcon::CloseX, TEXT_PRIMARY, 1.75);
                    if c_resp.clicked() { state.subtitles_popup_open = false; }
                    ui.add_space(8.0);
                    let (rr, r_resp) = ui.allocate_exact_size(vec2(60.0, 30.0), Sense::click());
                    if r_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                    ui.painter().rect_filled(rr, CornerRadius::same(R_BTN), if r_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                    ui.painter().text(rr.center(), Align2::CENTER_CENTER, "Reset", font_outfit_semibold(12.0), TEXT_PRIMARY);
                    if r_resp.clicked() {
                        state.audio_delay_secs = 0.0;
                        state.sub_delay_secs = 0.0;
                        state.sub_scale = 1.0;
                        state.sub_pos = 100;
                        state.sub_color = "#FFFFFFFF".into();
                        state.sub_bold = false;
                        state.sub_box_bg = false;
                        state.sub_text_style = 1;
                        state.eq_bands = [0.0; 10];
                        state.eq_preset = "Disabled".into();
                        command_sender(PlayerCommand::SetAudioDelay { token: snapshot.token, secs: 0.0 });
                        command_sender(PlayerCommand::SetSubDelay { token: snapshot.token, secs: 0.0 });
                        command_sender(PlayerCommand::SetSubtitleAppearance {
                            token: snapshot.token,
                            scale: state.sub_scale,
                            pos: state.sub_pos,
                            color: state.sub_color.clone(),
                            bold: state.sub_bold,
                            box_bg: state.sub_box_bg,
                        });
                        command_sender(PlayerCommand::SetEqualizer { token: snapshot.token, bands_db: [0.0; 10] });
                        command_sender(PlayerCommand::SetAudioDevice { token: snapshot.token, device: "auto".into() });
                        action.audio_device_changed = Some("auto".into());
                    }
                });
            });
            cui.add_space(12.0);
            cui.painter().hline(inner.x_range(), round_px(&cui, cui.cursor().top()), Stroke::new(1.0, BORDER_HAIRLINE));
            cui.add_space(12.0);

            let is_subs = state.tracks_popover_tab != 0;
            let kind = if is_subs { "sub" } else { "audio" };
            let tracks: Vec<&PlayerTrack> = snapshot.tracks.iter().filter(|t| t.kind == kind).collect();
            let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
            let track_labels: Vec<String> = tracks.iter().map(|tr| {
                let raw = format_track_label(tr, 1);
                let c = counts.entry(raw.clone()).or_insert(0);
                *c += 1;
                if *c > 1 { format!("{raw} ({c})") } else { raw }
            }).collect();

            let body_h = cui.available_height().max(80.0);
            if single_pane {
                let mut right_ui = cui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(cui.cursor().min, vec2(inner.width(), body_h))));
                egui::ScrollArea::vertical().max_height(body_h).auto_shrink([false, false]).show(&mut right_ui, |ui| {
                    let sel_lbl = tracks.iter().zip(track_labels.iter()).find(|(t, _)| t.selected).map(|(_, l)| l.as_str()).unwrap_or(if is_subs { "Off" } else { "Track" });
                    let opts: Vec<&str> = track_labels.iter().map(|s| s.as_str()).collect();
                    if let Some(i) = cnx_select(ui, Id::new("mob_tr_sel"), ui.available_width(), 34.0, sel_lbl, &opts, opts.is_empty()) {
                        if let Some(tr) = tracks.get(i) {
                            command_sender(PlayerCommand::SelectTrack { token: snapshot.token, id: tr.id, kind: kind.to_string() });
                        }
                    }
                    ui.add_space(16.0);
                    render_sa_right_pane(ui, is_subs, snapshot, state, action, command_sender);
                });
            } else {
                let left_rect = Rect::from_min_size(cui.cursor().min, vec2(200.0, body_h));
                let div_x = round_px(&cui, left_rect.right() + 8.0);
                cui.painter().vline(div_x, left_rect.top()..=left_rect.bottom(), Stroke::new(1.0, BORDER_HAIRLINE));
                let right_rect = Rect::from_min_max(pos2(div_x + 18.0, left_rect.top()), pos2(inner.right(), left_rect.bottom()));

                let mut left_ui = cui.new_child(UiBuilder::new().max_rect(left_rect));
                left_ui.set_max_size(left_rect.size());
                left_ui.label(RichText::new(if is_subs { "Subtitle track" } else { "Audio track" }).font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
                left_ui.add_space(8.0);
                let footer_h = if is_subs { 34.0 } else { 0.0 };
                let list_h = (left_ui.available_height() - footer_h).max(40.0);
                egui::ScrollArea::vertical().id_salt("sa_left_scroll").max_height(list_h).auto_shrink([false, false]).show(&mut left_ui, |ui| {
                    if is_subs {
                        let off_sel = !tracks.iter().any(|t| t.selected);
                        let (rr, r_resp) = ui.allocate_exact_size(vec2(196.0, 36.0), Sense::click());
                        if r_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                        if off_sel { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), ACCENT_CONTAINER); }
                        else if r_resp.hovered() { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), SURFACE_HOVER); }
                        ui.painter().text(pos2(rr.left() + 12.0, rr.center().y), Align2::LEFT_CENTER, "Off", font_outfit_medium(13.0), if off_sel { ACCENT_CONTAINER_TEXT } else { TEXT_PRIMARY });
                        if off_sel {
                            draw_cnx_icon(ui.painter(), Rect::from_center_size(pos2(rr.right() - 16.0, rr.center().y), vec2(16.0, 16.0)), CnxIcon::Check, ACCENT_CONTAINER_TEXT, 1.8);
                        }
                        if r_resp.clicked() { command_sender(PlayerCommand::DisableSubtitles { token: snapshot.token }); }
                        ui.add_space(4.0);
                    }
                    for (tr, lbl) in tracks.iter().zip(track_labels.iter()) {
                        let (rr, r_resp) = ui.allocate_exact_size(vec2(196.0, 36.0), Sense::click());
                        if r_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                        if tr.selected { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), ACCENT_CONTAINER); }
                        else if r_resp.hovered() { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), SURFACE_HOVER); }
                        let max_tw = if tr.selected { 154.0 } else { 172.0 };
                        let g = layout_single_line(ui.ctx(), lbl, font_outfit_medium(13.0), if tr.selected { ACCENT_CONTAINER_TEXT } else { TEXT_PRIMARY }, max_tw);
                        ui.painter().galley(pos2(rr.left() + 12.0, rr.center().y - g.size().y * 0.5), g, TEXT_PRIMARY);
                        if tr.selected {
                            draw_cnx_icon(ui.painter(), Rect::from_center_size(pos2(rr.right() - 16.0, rr.center().y), vec2(16.0, 16.0)), CnxIcon::Check, ACCENT_CONTAINER_TEXT, 1.8);
                        }
                        if r_resp.clicked() { command_sender(PlayerCommand::SelectTrack { token: snapshot.token, id: tr.id, kind: kind.to_string() }); }
                        ui.add_space(4.0);
                    }
                });
                if is_subs {
                    left_ui.add_space(6.0);
                    if left_ui.add(egui::Label::new(RichText::new("+ Add external subtitle").font(font_outfit_medium(13.0)).color(ACCENT)).sense(Sense::click())).clicked() {
                        action.choose_subtitle = true;
                        state.subtitles_popup_open = false;
                    }
                }

                let mut right_ui = cui.new_child(UiBuilder::new().max_rect(right_rect));
                right_ui.set_max_size(right_rect.size());
                egui::ScrollArea::vertical().id_salt("sa_right_scroll").max_height(right_rect.height()).auto_shrink([false, false]).show(&mut right_ui, |ui| {
                    render_sa_right_pane(ui, is_subs, snapshot, state, action, command_sender);
                });
            }
        });
}

fn render_sa_right_pane(
    ui: &mut Ui,
    is_subs: bool,
    snapshot: &PlayerSnapshot,
    state: &mut PlayerUiState,
    action: &mut PlayerUiAction,
    command_sender: &mut dyn FnMut(PlayerCommand),
) {
    let pane_w = ui.available_width();
    if is_subs {
        ui.horizontal(|ui| {
            ui.set_width(pane_w);
            ui.label(RichText::new("Subtitle delay").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (pr, p_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                ui.painter().circle_filled(pr.center(), 16.0, if p_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                draw_cnx_icon(ui.painter(), Rect::from_center_size(pr.center(), vec2(14.0, 14.0)), CnxIcon::Plus, TEXT_PRIMARY, 1.75);
                if p_resp.clicked() {
                    state.sub_delay_secs = (state.sub_delay_secs + 0.1).clamp(-30.0, 30.0);
                    command_sender(PlayerCommand::SetSubDelay { token: snapshot.token, secs: state.sub_delay_secs });
                }
                let (vr, _) = ui.allocate_exact_size(vec2(60.0, 32.0), Sense::hover());
                ui.painter().text(vr.center(), Align2::CENTER_CENTER, format!("{:.0} ms", state.sub_delay_secs * 1000.0), font_mono(11.0), ACCENT);
                let (mr, m_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                ui.painter().circle_filled(mr.center(), 16.0, if m_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                draw_cnx_icon(ui.painter(), Rect::from_center_size(mr.center(), vec2(14.0, 14.0)), CnxIcon::Minus, TEXT_PRIMARY, 1.75);
                if m_resp.clicked() {
                    state.sub_delay_secs = (state.sub_delay_secs - 0.1).clamp(-30.0, 30.0);
                    command_sender(PlayerCommand::SetSubDelay { token: snapshot.token, secs: state.sub_delay_secs });
                }
            });
        });
        ui.add_space(20.0);

        ui.horizontal(|ui| {
            ui.set_width(pane_w);
            let g = layout_single_line(ui.ctx(), "Subtitle style override", font_outfit_medium(13.0), TEXT_PRIMARY, (pane_w - 52.0).max(80.0));
            let (lr, _) = ui.allocate_exact_size(vec2((pane_w - 52.0).max(80.0), 22.0), Sense::hover());
            ui.painter().galley(pos2(lr.left(), lr.center().y - g.size().y * 0.5), g, TEXT_PRIMARY);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cnx_toggle(ui, Id::new("sub_ov_tog"), &mut state.sub_style_override);
            });
        });
        ui.add_space(20.0);

        ui.label(RichText::new("Text size").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
        ui.add_space(8.0);
        let mut look_changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(20.0, 0.0);
            for (sz, scale_v) in [(12.0_f32, 0.65_f64), (15.0, 0.85), (18.0, 1.0), (22.0, 1.3), (26.0, 1.65)] {
                let sel = (state.sub_scale - scale_v).abs() < 0.12;
                let (r, resp) = ui.allocate_exact_size(vec2(28.0, 32.0), Sense::click());
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "Aa", font_outfit_medium(sz), if sel { TEXT_PRIMARY } else { TEXT_SECONDARY });
                if sel {
                    ui.painter().line_segment([pos2(r.center().x - 7.0, r.bottom()), pos2(r.center().x + 7.0, r.bottom())], Stroke::new(2.0, ACCENT));
                }
                if resp.clicked() { state.sub_scale = scale_v; look_changed = true; }
            }
        });
        ui.add_space(20.0);

        ui.label(RichText::new("Text colour").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (hex, lbl, col) in [
                ("#FFFFFFFF", "Original", Color32::WHITE),
                ("#FFF8F8F8", "White", Color32::WHITE),
                ("#FFF5D547", "Yellow", Color32::from_rgb(0xF5, 0xD5, 0x47)),
                ("#FF4ADE80", "Green", Color32::from_rgb(0x4A, 0xDE, 0x80)),
                ("#FF60A5FA", "Blue", Color32::from_rgb(0x60, 0xA5, 0xFA)),
                ("#FFF87171", "Red", Color32::from_rgb(0xF8, 0x71, 0x71)),
            ] {
                ui.vertical(|ui| {
                    let (tr, resp) = ui.allocate_exact_size(vec2(42.0, 40.0), Sense::click());
                    ui.painter().rect_filled(tr, CornerRadius::same(R_ROW), SURFACE_RAISED);
                    if state.sub_color == hex { ui.painter().rect_stroke(tr, CornerRadius::same(R_ROW), Stroke::new(2.0, ACCENT), StrokeKind::Inside); }
                    ui.painter().text(tr.center(), Align2::CENTER_CENTER, "Aa", font_outfit_semibold(15.0), col);
                    ui.label(RichText::new(lbl).font(font_outfit_regular(10.0)).color(TEXT_SECONDARY));
                    if resp.clicked() { state.sub_color = hex.into(); look_changed = true; }
                });
            }
        });
        ui.add_space(20.0);

        ui.label(RichText::new("Text style").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            for (idx, lbl) in [(0u8, "Bold"), (1, "Outline"), (2, "Shadow"), (3, "Box")] {
                ui.vertical(|ui| {
                    let (tr, resp) = ui.allocate_exact_size(vec2(56.0, 40.0), Sense::click());
                    ui.painter().rect_filled(tr, CornerRadius::same(R_ROW), if idx == 3 { Color32::BLACK } else { SURFACE_RAISED });
                    if state.sub_text_style == idx { ui.painter().rect_stroke(tr, CornerRadius::same(R_ROW), Stroke::new(2.0, ACCENT), StrokeKind::Inside); }
                    ui.painter().text(tr.center(), Align2::CENTER_CENTER, "Aa", font_outfit_semibold(15.0), TEXT_PRIMARY);
                    ui.label(RichText::new(lbl).font(font_outfit_regular(10.0)).color(TEXT_SECONDARY));
                    if resp.clicked() {
                        state.sub_text_style = idx;
                        state.sub_bold = idx == 0;
                        state.sub_box_bg = idx == 3;
                        look_changed = true;
                    }
                });
            }
        });
        ui.add_space(20.0);

        let mut pos_i = state.sub_pos as i32;
        if cnx_bipolar_slider(ui, Id::new("sub_vpos"), "Vertical position", &mut pos_i, 50, 100, false) {
            state.sub_pos = i64::from(pos_i);
            look_changed = true;
        }
        ui.add_space(20.0);
        if look_changed {
            command_sender(PlayerCommand::SetSubtitleAppearance {
                token: snapshot.token,
                scale: state.sub_scale,
                pos: state.sub_pos,
                color: state.sub_color.clone(),
                bold: state.sub_bold,
                box_bg: state.sub_box_bg,
            });
        }
    } else {
        ui.horizontal(|ui| {
            ui.set_width(pane_w);
            ui.label(RichText::new("Audio delay").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (pr, p_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                ui.painter().circle_filled(pr.center(), 16.0, if p_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                draw_cnx_icon(ui.painter(), Rect::from_center_size(pr.center(), vec2(14.0, 14.0)), CnxIcon::Plus, TEXT_PRIMARY, 1.75);
                if p_resp.clicked() {
                    state.audio_delay_secs = (state.audio_delay_secs + 0.05).clamp(-10.0, 10.0);
                    command_sender(PlayerCommand::SetAudioDelay { token: snapshot.token, secs: state.audio_delay_secs });
                }
                let (vr, _) = ui.allocate_exact_size(vec2(60.0, 32.0), Sense::hover());
                ui.painter().text(vr.center(), Align2::CENTER_CENTER, format!("{:.0} ms", state.audio_delay_secs * 1000.0), font_mono(11.0), ACCENT);
                let (mr, m_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                ui.painter().circle_filled(mr.center(), 16.0, if m_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                draw_cnx_icon(ui.painter(), Rect::from_center_size(mr.center(), vec2(14.0, 14.0)), CnxIcon::Minus, TEXT_PRIMARY, 1.75);
                if m_resp.clicked() {
                    state.audio_delay_secs = (state.audio_delay_secs - 0.05).clamp(-10.0, 10.0);
                    command_sender(PlayerCommand::SetAudioDelay { token: snapshot.token, secs: state.audio_delay_secs });
                }
            });
        });
        ui.add_space(20.0);
        ui.horizontal(|ui| {
            ui.set_width(pane_w);
            ui.label(RichText::new("Equaliser").font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let presets = ["Disabled", "Cinema", "Music", "Voice", "Bass"];
                if let Some(i) = cnx_select(ui, Id::new("eq_pre_sel"), 208.0_f32.min(pane_w - 80.0), 32.0, &state.eq_preset, &presets, false) {
                    state.eq_preset = presets[i].into();
                    state.eq_bands = match i {
                        1 => [3.0, 2.0, 1.0, 0.0, 0.0, 1.0, 2.0, 2.0, 1.0, 1.0],
                        2 => [4.0, 3.0, 1.0, 0.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0],
                        3 => [-2.0, -1.0, 0.0, 2.0, 4.0, 4.0, 3.0, 1.0, 0.0, -1.0],
                        4 => [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                        _ => [0.0; 10],
                    };
                    command_sender(PlayerCommand::SetEqualizer { token: snapshot.token, bands_db: state.eq_bands });
                }
            });
        });
        ui.add_space(12.0);

        let freqs = ["32", "64", "125", "250", "500", "1K", "2K", "4K", "8K", "16K"];
        let mut eq_changed = false;
        let band_w = ((pane_w - 36.0) / 10.0).max(20.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
            for (i, fl) in freqs.iter().enumerate() {
                ui.vertical(|ui| {
                    let (sr, s_resp) = ui.allocate_exact_size(vec2(band_w, 80.0), Sense::click_and_drag());
                    if s_resp.dragged() || s_resp.clicked() {
                        if let Some(p) = ui.input(|inp| inp.pointer.interact_pos()) {
                            let frac = (1.0_f32 - (p.y - sr.top()) / 80.0).clamp(0.0, 1.0);
                            state.eq_bands[i] = (frac * 24.0 - 12.0).round();
                            state.eq_preset = "Custom".into();
                            eq_changed = true;
                        }
                    }
                    let cx = sr.center().x;
                    let cy = sr.center().y;
                    ui.painter().line_segment([pos2(cx, sr.top() + 4.0), pos2(cx, sr.bottom() - 4.0)], Stroke::new(3.0, TRACK_INACTIVE_SMALL));
                    let frac = ((state.eq_bands[i] + 12.0) / 24.0).clamp(0.0, 1.0);
                    let ty = sr.bottom() - 4.0 - frac * 72.0;
                    ui.painter().line_segment([pos2(cx, cy), pos2(cx, ty)], Stroke::new(3.0, ACCENT));
                    ui.painter().circle_filled(pos2(cx, ty), 7.0, THUMB_BG);
                    ui.painter().circle_filled(pos2(cx, ty), 2.5, ACCENT);
                    ui.painter().text(pos2(cx, sr.bottom() + 8.0), Align2::CENTER_CENTER, *fl, font_mono(10.0), TEXT_SECONDARY);
                });
            }
        });
        if eq_changed {
            command_sender(PlayerCommand::SetEqualizer { token: snapshot.token, bands_db: state.eq_bands });
        }
        ui.add_space(20.0);

        ui.label(RichText::new("Audio boost").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
        ui.add_space(4.0);
        let boost_opts = ["Off", "Light", "Standard", "Dynamic", "Night"];
        let boost_cur = match state.audio_boost_preset.as_str() {
            "light" => "Light", "standard" => "Standard", "dynamic" => "Dynamic", "night" => "Night", _ => "Off",
        };
        if let Some(i) = cnx_select(ui, Id::new("aud_boost_sel"), pane_w, 36.0, boost_cur, &boost_opts, false) {
            let ids = ["off", "light", "standard", "dynamic", "night"];
            state.audio_boost_preset = ids[i].into();
            command_sender(PlayerCommand::SetAudioBoostPreset { token: snapshot.token, preset: state.audio_boost_preset.clone() });
        }
        ui.add_space(16.0);
        ui.columns(2, |cols| {
            let cw0 = cols[0].available_width();
            cols[0].label(RichText::new("Audio channel / downmix").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
            let dm_cur = match state.audio_downmix.as_str() { "stereo" => "Stereo (2.0)", "mono" => "Mono", _ => "Default (System)" };
            if let Some(i) = cnx_select(&mut cols[0], Id::new("dm_sel"), cw0, 32.0, dm_cur, &["Default (System)", "Stereo (2.0)", "Mono"], false) {
                let modes = ["auto", "stereo", "mono"];
                state.audio_downmix = modes[i].into();
                command_sender(PlayerCommand::SetAudioDownmix { token: snapshot.token, mode: state.audio_downmix.clone() });
            }
            let cw1 = cols[1].available_width();
            cols[1].label(RichText::new("Audio device").font(font_outfit_regular(11.0)).color(TEXT_SECONDARY));
            let mut dev_entries: Vec<(String, String)> = Vec::new();
            if !snapshot.audio_devices.iter().any(|d| d.name == "auto") {
                dev_entries.push(("auto".into(), "Autoselect device".into()));
            }
            for dev in &snapshot.audio_devices {
                let desc = if dev.description.trim().is_empty() {
                    dev.name.clone()
                } else {
                    dev.description.clone()
                };
                dev_entries.push((dev.name.clone(), desc));
            }
            let cur_dev = if snapshot.audio_device.is_empty() {
                "auto"
            } else {
                snapshot.audio_device.as_str()
            };
            let cur_label = dev_entries
                .iter()
                .find(|(name, _)| name == cur_dev)
                .map(|(_, desc)| desc.as_str())
                .unwrap_or("Autoselect device");
            let dev_labels: Vec<&str> = dev_entries.iter().map(|(_, desc)| desc.as_str()).collect();
            if let Some(i) = cnx_select(&mut cols[1], Id::new("adev_sel"), cw1, 32.0, cur_label, &dev_labels, false) {
                if let Some((dev_name, _)) = dev_entries.get(i) {
                    command_sender(PlayerCommand::SetAudioDevice {
                        token: snapshot.token,
                        device: dev_name.clone(),
                    });
                    action.audio_device_changed = Some(dev_name.clone());
                }
            }
        });
    }
}

fn show_queue_panel(
    ui: &mut Ui,
    p_rect: Rect,
    is_sheet: bool,
    snapshot: &PlayerSnapshot,
    state: &mut PlayerUiState,
    command_sender: &mut dyn FnMut(PlayerCommand),
    just_opened: bool,
) {
    if !just_opened && !state.queue_pinned && ui.input(|i| i.pointer.any_click()) {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if !p_rect.contains(p) {
                state.panel = None;
                return;
            }
        }
    }

    egui::Area::new(Id::new("cnx_queue_panel"))
        .order(Order::Foreground)
        .fixed_pos(p_rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(p_rect);
            let (outer_r, _) = ui.allocate_exact_size(p_rect.size(), Sense::hover());
            ui.painter().add(panel_shadow().as_shape(outer_r, CornerRadius::same(R_PANEL)));
            ui.painter().rect_filled(outer_r, CornerRadius::same(R_PANEL), SURFACE_PANEL);
            ui.painter().rect_stroke(outer_r, CornerRadius::same(R_PANEL), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);

            let inner = outer_r.shrink(S18);
            let mut cui = ui.new_child(UiBuilder::new().max_rect(inner));
            cui.set_max_size(inner.size());

            if is_sheet {
                cui.horizontal(|ui| {
                    let (bk, b_resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(bk.center(), vec2(16.0, 16.0)), CnxIcon::Back, TEXT_PRIMARY, 1.75);
                    if b_resp.clicked() { state.panel = None; }
                    let hr = Rect::from_center_size(pos2(inner.center().x, bk.center().y), vec2(36.0, 4.0));
                    ui.painter().rect_filled(hr, CornerRadius::same(2), Color32::from_white_alpha(77));
                });
                cui.add_space(6.0);
            }

            cui.horizontal(|ui| {
                ui.set_height(36.0);
                ui.label(RichText::new("Queue").font(font_outfit_semibold(16.0)).color(TEXT_PRIMARY));
                ui.label(RichText::new(format!("({})", snapshot.queue.len())).font(font_mono(12.0)).color(TEXT_SECONDARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (pill_r, _) = ui.allocate_exact_size(vec2(96.0, 36.0), Sense::hover());
                    ui.painter().rect_filled(pill_r, CornerRadius::same(10), SURFACE_RAISED);
                    let shuf_r = Rect::from_min_size(pos2(pill_r.left() + 4.0, pill_r.top() + 4.0), vec2(28.0, 28.0));
                    let pin_r = Rect::from_min_size(pos2(pill_r.left() + 34.0, pill_r.top() + 4.0), vec2(28.0, 28.0));
                    let clr_r = Rect::from_min_size(pos2(pill_r.left() + 64.0, pill_r.top() + 4.0), vec2(28.0, 28.0));
                    if cnx_icon_button(ui, Id::new("q_shuf"), shuf_r, CnxIcon::Shuffle, 15.0, snapshot.shuffle, false, 1.0, "Shuffle").clicked() {
                        command_sender(PlayerCommand::SetShuffle { token: snapshot.token, enabled: !snapshot.shuffle });
                    }
                    if cnx_icon_button(ui, Id::new("q_pin"), pin_r, CnxIcon::Pin, 15.0, state.queue_pinned, false, 1.0, "Pin queue").clicked() {
                        state.queue_pinned = !state.queue_pinned;
                    }
                    let clr_resp = ui.allocate_rect(clr_r, Sense::click());
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(clr_r.center(), vec2(14.0, 14.0)), CnxIcon::CloseX, ACCENT, 1.75);
                    if clr_resp.clicked() { state.panel = None; }
                });
            });
            cui.add_space(12.0);

            let total = snapshot.queue.len();
            egui::ScrollArea::vertical().max_height(cui.available_height()).auto_shrink([false, false]).show_rows(&mut cui, 68.0, total, |ui, range| {
                for idx in range {
                    let item = &snapshot.queue[idx];
                    let is_cur = idx == snapshot.queue_index;
                    let (rr, r_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
                    if r_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                    if is_cur { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), ACCENT_TINT); }
                    else if r_resp.hovered() { ui.painter().rect_filled(rr, CornerRadius::same(R_ROW), SURFACE_HOVER); }

                    let thumb_r = Rect::from_min_size(pos2(rr.left() + 6.0, rr.top() + 5.0), vec2(76.0, 50.0));
                    ui.painter().rect_filled(thumb_r, CornerRadius::same(6), SURFACE_RAISED);
                    let cached_thumb = state.queue_thumbnails.get(&item.path).copied();
                    if let Some((tex_id, _)) = cached_thumb {
                        egui::Image::new(egui::load::SizedTexture::new(tex_id, thumb_r.size()))
                            .corner_radius(CornerRadius::same(6))
                            .paint_at(ui, thumb_r);
                    } else {
                        draw_cnx_icon(ui.painter(), Rect::from_center_size(thumb_r.center(), vec2(18.0, 18.0)), CnxIcon::VideoTab, TEXT_DISABLED, 1.5);
                    }
                    let dur_val = if is_cur && snapshot.duration_secs > 0.0 {
                        snapshot.duration_secs
                    } else {
                        item.duration_secs
                            .map(|d| d as f64)
                            .or_else(|| cached_thumb.and_then(|(_, d)| d))
                            .unwrap_or(0.0)
                    };
                    if is_cur && snapshot.duration_secs > 0.0 {
                        let p = (snapshot.position_secs / snapshot.duration_secs).clamp(0.0, 1.0) as f32;
                        ui.painter().rect_filled(Rect::from_min_size(pos2(thumb_r.left(), thumb_r.bottom() - 2.0), vec2(thumb_r.width() * p, 2.0)), CornerRadius::ZERO, ACCENT);
                    }
                    if dur_val > 0.0 {
                        let badge_r = Rect::from_min_max(pos2(thumb_r.right() - 42.0, thumb_r.bottom() - 16.0), pos2(thumb_r.right() - 3.0, thumb_r.bottom() - 3.0));
                        ui.painter().rect_filled(badge_r, CornerRadius::same(4), Color32::from_rgba_unmultiplied(0, 0, 0, 180));
                        ui.painter().text(badge_r.center(), Align2::CENTER_CENTER, fmt_time_hms(dur_val, false), font_mono(10.0), TEXT_PRIMARY);
                    }

                    let text_max_w = (rr.width() - 96.0).max(40.0);
                    let g1 = layout_single_line(ui.ctx(), &item.title, font_outfit_semibold(13.0), TEXT_PRIMARY, text_max_w);
                    ui.painter().with_clip_rect(rr).galley(pos2(thumb_r.right() + 12.0, rr.top() + 10.0), g1, TEXT_PRIMARY);
                    let sub = if is_cur {
                        format!("Playing · {}", fmt_time_hms(snapshot.position_secs, false))
                    } else {
                        item.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Media".into())
                    };
                    let g2 = layout_single_line(ui.ctx(), &sub, font_outfit_regular(12.0), if is_cur { ACCENT } else { TEXT_SECONDARY }, text_max_w);
                    ui.painter().with_clip_rect(rr).galley(pos2(thumb_r.right() + 12.0, rr.top() + 33.0), g2, TEXT_SECONDARY);

                    if r_resp.clicked() {
                        command_sender(PlayerCommand::JumpToQueue { token: snapshot.token, index: idx });
                    }
                    ui.add_space(8.0);
                }
            });
        });
}

fn show_bookmarks_popover(
    ui: &mut Ui,
    p_rect: Rect,
    snapshot: &PlayerSnapshot,
    state: &mut PlayerUiState,
    action: &mut PlayerUiAction,
    command_sender: &mut dyn FnMut(PlayerCommand),
    just_opened: bool,
) {
    if !just_opened && ui.input(|i| i.pointer.any_click()) {
        if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
            if !p_rect.contains(p) {
                state.panel = None;
                return;
            }
        }
    }

    egui::Area::new(Id::new("cnx_bookmarks_pop"))
        .order(Order::Foreground)
        .fixed_pos(p_rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(p_rect);
            let (outer_r, _) = ui.allocate_exact_size(p_rect.size(), Sense::hover());
            ui.painter().add(panel_shadow().as_shape(outer_r, CornerRadius::same(R_POPOVER)));
            ui.painter().rect_filled(outer_r, CornerRadius::same(R_POPOVER), SURFACE_PANEL);
            ui.painter().rect_stroke(outer_r, CornerRadius::same(R_POPOVER), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);

            let inner = outer_r.shrink(S16);
            let mut cui = ui.new_child(UiBuilder::new().max_rect(inner));
            cui.set_max_size(inner.size());

            cui.horizontal(|ui| {
                ui.label(RichText::new("Bookmarks").font(font_outfit_semibold(15.0)).color(TEXT_PRIMARY));
                ui.label(RichText::new(format!("{}", state.bookmarks.len())).font(font_mono(12.0)).color(TEXT_SECONDARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cr, c_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                    ui.painter().circle_filled(cr.center(), 16.0, if c_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(cr.center(), vec2(14.0, 14.0)), CnxIcon::CloseX, TEXT_PRIMARY, 1.75);
                    if c_resp.clicked() { state.panel = None; }
                });
            });
            cui.add_space(8.0);
            cui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                for (cat_id, label) in [
                    ("custom", "Custom"),
                    ("intro", "Intro"),
                    ("recap", "Recap"),
                    ("credits", "Outro"),
                    ("preview", "Preview"),
                ] {
                    let active = state.new_bookmark_category == cat_id;
                    let pill = egui::Button::new(
                        RichText::new(label)
                            .font(font_outfit_regular(11.0))
                            .color(if active { Color32::WHITE } else { TEXT_SECONDARY }),
                    )
                    .fill(if active { ACCENT } else { SURFACE_RAISED })
                    .corner_radius(CornerRadius::same(8));
                    if ui.add(pill).clicked() {
                        state.new_bookmark_category = cat_id.to_string();
                    }
                }
            });
            cui.add_space(8.0);
            let cat = state.new_bookmark_category.clone();
            let cat_label = match cat.as_str() {
                "intro" => "Intro",
                "recap" => "Recap",
                "credits" => "Outro",
                "preview" => "Preview",
                "scene" => "Scene",
                _ => "Bookmark",
            };
            let (br, b_resp) = cui.allocate_exact_size(vec2(inner.width(), 32.0), Sense::click());
            if b_resp.hovered() { cui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
            cui.painter().rect_filled(br, CornerRadius::same(R_BTN), ACCENT_BUTTON);
            cui.painter().text(br.center(), Align2::CENTER_CENTER, format!("+  Add {cat_label} at current position"), font_outfit_semibold(12.5), Color32::WHITE);
            if b_resp.clicked() {
                let bm = Bookmark {
                    id: format!("bm_{}", chrono::Utc::now().timestamp_millis()),
                    fingerprint: state.bookmark_fingerprint.clone().unwrap_or_default(),
                    title: format!("{cat_label} @ {}", fmt_time_hms(snapshot.position_secs, false)),
                    category: cat,
                    start_secs: snapshot.position_secs,
                    end_secs: None,
                    created_at: chrono::Utc::now(),
                };
                state.bookmarks.push(bm.clone());
                action.bookmarks_added.push(bm);
            }
            cui.add_space(12.0);
            if state.bookmarks.is_empty() {
                cui.label(RichText::new("No bookmarks yet.").font(font_outfit_regular(12.0)).color(TEXT_SECONDARY));
            } else {
                let mut del_id = None;
                let mut set_end_bm: Option<(String, f64)> = None;
                egui::ScrollArea::vertical().max_height(cui.available_height()).auto_shrink([false, false]).show(&mut cui, |ui| {
                    for bm in &state.bookmarks {
                        let (rr, r_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                        let cat_l = bm.category.to_ascii_lowercase();
                        let can_end = matches!(cat_l.as_str(), "intro" | "recap" | "credits" | "outro" | "preview")
                            && bm.end_secs.is_none()
                            && snapshot.position_secs > bm.start_secs + 1.0;
                        let dr = Rect::from_center_size(pos2(rr.right() - 12.0, rr.center().y), vec2(20.0, 20.0));
                        let mut text_right = dr.left() - 6.0;
                        if can_end {
                            let er = Rect::from_center_size(pos2(dr.left() - 28.0, rr.center().y), vec2(46.0, 20.0));
                            let e_resp = ui.interact(er, Id::new(("bm_e", &bm.id)), Sense::click());
                            if e_resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                            ui.painter().rect_filled(er, CornerRadius::same(5), if e_resp.hovered() { ACCENT_BUTTON } else { SURFACE_RAISED });
                            ui.painter().text(er.center(), Align2::CENTER_CENTER, "Set End", font_outfit_regular(10.0), TEXT_PRIMARY);
                            if e_resp.clicked() { set_end_bm = Some((bm.id.clone(), snapshot.position_secs)); }
                            text_right = er.left() - 6.0;
                        }
                        let stamp_txt = if let Some(es) = bm.end_secs {
                            format!("{}-{}", fmt_time_hms(bm.start_secs, false), fmt_time_hms(es, false))
                        } else {
                            fmt_time_hms(bm.start_secs, false)
                        };
                        let stamp_w = if bm.end_secs.is_some() { 92.0 } else { 56.0 };
                        ui.painter().text(pos2(rr.left(), rr.center().y), Align2::LEFT_CENTER, stamp_txt, font_mono(11.5), ACCENT);
                        let g = layout_single_line(ui.ctx(), &bm.title, font_outfit_regular(12.0), TEXT_PRIMARY, (text_right - (rr.left() + stamp_w)).max(40.0));
                        ui.painter().galley(pos2(rr.left() + stamp_w, rr.center().y - g.size().y * 0.5), g, TEXT_PRIMARY);
                        let d_resp = ui.interact(dr, Id::new(("bm_d", &bm.id)), Sense::click());
                        draw_cnx_icon(ui.painter(), Rect::from_center_size(dr.center(), vec2(12.0, 12.0)), CnxIcon::Trash, TEXT_SECONDARY, 1.5);
                        if d_resp.clicked() { del_id = Some(bm.id.clone()); }
                        else if r_resp.clicked() { command_sender(PlayerCommand::Seek { token: snapshot.token, seconds: bm.start_secs, exact: true }); }
                    }
                });
                if let Some((id, end_val)) = set_end_bm {
                    if let Some(bm) = state.bookmarks.iter_mut().find(|b| b.id == id) {
                        bm.end_secs = Some(end_val);
                        action.bookmarks_added.push(bm.clone());
                    }
                }
                if let Some(id) = del_id {
                    state.bookmarks.retain(|b| b.id != id);
                    action.bookmarks_deleted.push(id);
                }
            }
        });
}

fn segment_marker_color(cat_lower: &str, theme_accent: Color32) -> Color32 {
    match cat_lower {
        "intro" => Color32::from_rgb(123, 140, 255),
        "recap" => Color32::from_rgb(245, 158, 11),
        "credits" | "outro" => Color32::from_rgb(16, 185, 129),
        "preview" => Color32::from_rgb(167, 139, 250),
        _ => theme_accent,
    }
}

fn push_osd(state: &mut PlayerUiState, text: &str) {
    state.osd_message = Some((
        text.to_string(),
        Instant::now() + Duration::from_secs_f32(2.6),
    ));
}

fn cycle_subtitle_track(
    snapshot: &PlayerSnapshot,
    command_sender: &mut dyn FnMut(PlayerCommand),
) -> String {
    let subs: Vec<&PlayerTrack> = snapshot.tracks.iter().filter(|t| t.kind == "sub").collect();
    if subs.is_empty() {
        return "No subtitles".to_string();
    }
    let cur = subs.iter().position(|t| t.selected);
    match cur {
        None => {
            let t = subs[0];
            command_sender(PlayerCommand::SelectTrack {
                token: snapshot.token,
                id: t.id,
                kind: "sub".to_string(),
            });
            format!("Subtitles: {}", format_track_label(t, 0))
        }
        Some(idx) if idx + 1 < subs.len() => {
            let t = subs[idx + 1];
            command_sender(PlayerCommand::SelectTrack {
                token: snapshot.token,
                id: t.id,
                kind: "sub".to_string(),
            });
            format!("Subtitles: {}", format_track_label(t, idx + 1))
        }
        Some(_) => {
            command_sender(PlayerCommand::DisableSubtitles {
                token: snapshot.token,
            });
            "Subtitles: Off".to_string()
        }
    }
}

fn cycle_audio_track(
    snapshot: &PlayerSnapshot,
    command_sender: &mut dyn FnMut(PlayerCommand),
) -> String {
    let audio: Vec<&PlayerTrack> = snapshot.tracks.iter().filter(|t| t.kind == "audio").collect();
    if audio.is_empty() {
        return "No audio tracks".to_string();
    }
    let cur = audio.iter().position(|t| t.selected).unwrap_or(0);
    let next_idx = (cur + 1) % audio.len();
    let t = audio[next_idx];
    command_sender(PlayerCommand::SelectTrack {
        token: snapshot.token,
        id: t.id,
        kind: "audio".to_string(),
    });
    format!("Audio: {}", format_track_label(t, next_idx))
}

fn cycle_picture_fit_mode(
    state: &mut PlayerUiState,
    snapshot: &PlayerSnapshot,
    command_sender: &mut dyn FnMut(PlayerCommand),
) -> String {
    const MODES: [(&str, &str); 5] = [
        ("fit", "Fit"),
        ("fill", "Fill"),
        ("100", "100%"),
        ("150", "150%"),
        ("stretch", "Stretch"),
    ];
    let cur = MODES
        .iter()
        .position(|(m, _)| *m == state.picture_fit_mode)
        .unwrap_or(0);
    let next_idx = (cur + 1) % MODES.len();
    let (next_mode, next_lbl) = MODES[next_idx];
    state.picture_fit_mode = next_mode.to_string();
    match next_idx {
        0 => {
            state.view_panscan = 0.0;
            state.view_zoom = 0.0;
            command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true });
        }
        1 => {
            state.view_panscan = 1.0;
            state.view_zoom = 0.0;
            command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true });
        }
        2 => {
            state.view_panscan = 0.0;
            state.view_zoom = 0.0;
            command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true });
        }
        3 => {
            state.view_panscan = 0.0;
            state.view_zoom = 0.585;
            command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: true });
        }
        _ => {
            state.view_panscan = 0.0;
            state.view_zoom = 0.0;
            command_sender(PlayerCommand::SetKeepAspect { token: snapshot.token, keep: false });
        }
    }
    command_sender(PlayerCommand::SetViewingOptions {
        token: snapshot.token,
        aspect: state.view_aspect.clone(),
        zoom: state.view_zoom,
        panscan: state.view_panscan,
        rotate: state.view_rotate,
        hflip: state.view_hflip,
        vflip: state.view_vflip,
        ab_a: state.view_ab_a,
        ab_b: state.view_ab_b,
    });
    format!("Picture: {next_lbl}")
}

fn handle_cnx_segment_skip(
    ui: &mut Ui,
    win_rect: Rect,
    layout: &CnxLayout,
    snapshot: &PlayerSnapshot,
    state: &mut PlayerUiState,
    action: &mut PlayerUiAction,
    command_sender: &mut dyn FnMut(PlayerCommand),
    theme_accent: Color32,
) {
    use crate::skins::cinema::{segment_button, tokens::CinemaTokens};

    let mut prompt_rendered = false;
    let mut matched_seg: Option<(String, String, f64, bool, bool)> = None;

    if snapshot.state == PlaybackState::Playing && snapshot.duration_secs > 1.0 && !state.is_seeking {
        let cur_pos = snapshot.position_secs;
        for bm in &state.bookmarks {
            if state.skipped_segment_ids.contains(&bm.id) || state.dismissed_segment_ids.contains(&bm.id) {
                continue;
            }
            let cat = bm.category.to_ascii_lowercase();
            let (label, should_auto, is_credits, lead_secs, allow_open_end) = match cat.as_str() {
                "intro" => ("Intro", state.auto_skip_intro, false, 3.0, false),
                "recap" => ("Recap", state.auto_skip_intro, false, 3.0, false),
                "credits" | "outro" => ("Credits", state.auto_skip_outro, true, 0.0, true),
                "preview" => ("Preview", state.auto_skip_outro, false, 0.0, true),
                _ => continue,
            };
            let end_opt = state.segment_end(bm, snapshot.duration_secs).or_else(|| {
                if allow_open_end && !is_credits {
                    Some((snapshot.duration_secs - 0.5).max(bm.start_secs))
                } else {
                    None
                }
            });
            if let Some(end) = end_opt {
                let win_start = (bm.start_secs - lead_secs).max(0.0);
                if end > bm.start_secs + 1.0 && cur_pos >= win_start && cur_pos < end - 0.5 {
                    matched_seg = Some((bm.id.clone(), label.to_string(), end, is_credits, should_auto));
                    break;
                }
            }
        }
    }

    // The same end-of-episode window used by the cinema player when
    // there is no explicit credits marker.
    if matched_seg.is_none() && snapshot.state == PlaybackState::Playing && !state.is_seeking
        && snapshot.queue_index + 1 < snapshot.queue.len()
        && !state.bookmarks.iter().any(|b| matches!(b.category.to_ascii_lowercase().as_str(), "outro" | "credits"))
        && !state.no_outro
        && !state.dismissed_segment_ids.contains("episode-credits")
        && !state.skipped_segment_ids.contains("episode-credits")
        && state.series_data.as_ref().is_some_and(|series| series.next_episode.is_some()
            && series.effective_credits_start(snapshot.duration_secs).is_some_and(|t| snapshot.position_secs >= t))
    {
        matched_seg = Some(("episode-credits".into(), "Credits".into(), snapshot.duration_secs, true, state.auto_skip_outro));
    }

    if let Some((seg_id, label, end_secs, is_credits, should_auto)) = matched_seg {
        let target = end_secs.min((snapshot.duration_secs - 0.5).max(0.0));
        let terminal = is_credits && end_secs >= snapshot.duration_secs - 0.5;
        let started_at = match &state.active_skip_prompt_started {
            Some((id, ts)) if id == &seg_id => *ts,
            _ => {
                let now = Instant::now();
                state.active_skip_prompt_started = Some((seg_id.clone(), now));
                now
            }
        };
        let elapsed = started_at.elapsed().as_secs_f32();
        let total_secs = 5.0_f32;
        if elapsed >= total_secs {
            state.active_skip_prompt_started = None;
            // ZIP intro skips run on media time. A five-second wall-clock
            // prompt starting three seconds early must not cancel that skip.
            if !is_credits && should_auto && snapshot.path.as_deref().and_then(|p| p.to_str())
                .is_some_and(|p| p.starts_with("http://127.0.0.1:") && p.contains("/valor-zip/"))
            {
                state.active_skip_prompt_started = Some((seg_id, started_at));
            } else if is_credits && should_auto {
                state.skipped_segment_ids.insert(seg_id);
                action.skips_delta = action.skips_delta.saturating_add(1);
                if terminal && snapshot.queue_index + 1 < snapshot.queue.len() {
                    command_sender(PlayerCommand::Next { token: snapshot.token });
                } else {
                    crate::player_ui::issue_skip(state, snapshot, target, true, command_sender);
                }
            } else {
                state.dismissed_segment_ids.insert(seg_id);
            }
        } else if !state.locked_mode {
            prompt_rendered = true;
            let tk = CinemaTokens::for_viewport(win_rect, theme_accent);
            let scale = tk.scale.clamp(0.7, 1.35).min(win_rect.width() / 460.);
            let size = vec2(202., 56.) * scale;
            let bottom = (layout.seek_row.top() - 22. * scale)
                .min(win_rect.bottom() - 32. * scale).max(win_rect.top() + size.y);
            let right = win_rect.right() - 36. * scale;
            let primary = Rect::from_min_size(pos2(right - size.x, bottom - size.y), size);
            let next = terminal && snapshot.queue_index + 1 < snapshot.queue.len();
            let caption = if next { "Next Episode".to_owned() } else { format!("Skip {label}") };
            let remaining = (1. - elapsed / total_secs).clamp(0., 1.);
            let secs_left = (total_secs - elapsed).ceil().max(0.) as u32;
            let mut watch = false;
            let mut skip = false;
            if next {
                // Netflix-style Next Episode end screen: dimmed backdrop around a
                // small top-left live-video PiP cutout, next episode info, circular
                // 5-second countdown button, Watch Credits pill, and 0-5 star rating.
                let next_ep = state.series_data.as_ref().and_then(|s| s.next_episode.as_ref());
                let cur_season = state.series_data.as_ref().map(|s| s.current_season).unwrap_or(1);
                let next_title = next_ep
                    .map(|e| format!("S{:02}E{:02} · {}", cur_season, e.number, e.title))
                    .or_else(|| {
                        snapshot
                            .queue
                            .get(snapshot.queue_index + 1)
                            .map(|q| q.title.clone())
                            .filter(|s| !s.trim().is_empty())
                    })
                    .unwrap_or_else(|| "Next Episode".to_owned());
                let next_desc = next_ep
                    .map(|e| e.description.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Playing next automatically when the countdown ends.")
                    .to_owned();
                let rating_key = Id::new("cnx_episode_rating").with(
                    snapshot
                        .path
                        .as_ref()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                let mut rating = ui
                    .ctx()
                    .data(|d| d.get_temp::<u8>(rating_key))
                    .unwrap_or(0);
                let pip_w = (win_rect.width() * 0.24).clamp(180., 340.);
                let pip_h = pip_w * 9. / 16.;
                let pip_rect = Rect::from_min_size(
                    win_rect.min + vec2(32. * scale, 28. * scale),
                    vec2(pip_w, pip_h),
                );
                // Dim around the PiP cutout so the live credits keep playing visibly in the corner.
                let dim = Color32::from_black_alpha(206);
                let bg = ui.ctx().layer_painter(egui::LayerId::new(
                    Order::Middle,
                    Id::new("cnx_next_ep_backdrop"),
                ));
                // Top strip above PiP
                bg.rect_filled(
                    Rect::from_min_max(win_rect.min, pos2(win_rect.right(), pip_rect.top())),
                    0,
                    dim,
                );
                // Left strip beside PiP
                bg.rect_filled(
                    Rect::from_min_max(
                        pos2(win_rect.left(), pip_rect.top()),
                        pos2(pip_rect.left(), pip_rect.bottom()),
                    ),
                    0,
                    dim,
                );
                // Right region beside PiP
                bg.rect_filled(
                    Rect::from_min_max(
                        pos2(pip_rect.right(), pip_rect.top()),
                        pos2(win_rect.right(), pip_rect.bottom()),
                    ),
                    0,
                    dim,
                );
                // Bottom region below PiP
                bg.rect_filled(
                    Rect::from_min_max(
                        pos2(win_rect.left(), pip_rect.bottom()),
                        win_rect.max,
                    ),
                    0,
                    dim,
                );
                bg.rect_stroke(
                    pip_rect,
                    8.0,
                    Stroke::new(1.5, Color32::from_white_alpha(70)),
                    egui::StrokeKind::Outside,
                );
                egui::Area::new(Id::new("cnx_next_ep_pip"))
                    .order(Order::Foreground)
                    .fixed_pos(pip_rect.min)
                    .movable(false)
                    .constrain(false)
                    .show(ui.ctx(), |ui| {
                        let resp = ui.allocate_rect(pip_rect, Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Click to return to credits");
                        let pill = Rect::from_min_size(
                            pip_rect.right_bottom() - vec2(114., 32.),
                            vec2(104., 24.),
                        );
                        ui.painter().rect_filled(pill, 12.0, Color32::from_black_alpha(175));
                        ui.painter().text(
                            pill.center(),
                            Align2::CENTER_CENTER,
                            "Watch Credits",
                            FontId::proportional(11.5),
                            Color32::WHITE,
                        );
                        if resp.clicked() {
                            watch = true;
                        }
                    });

                let panel_pos = pos2(pip_rect.left(), (pip_rect.bottom() + 26. * scale).min(win_rect.bottom() - 210.));
                let panel_w = (win_rect.width() - 64. * scale).clamp(320., 560.);
                egui::Area::new(Id::new("cnx_segment_actions"))
                    .order(Order::Foreground)
                    .fixed_pos(panel_pos)
                    .movable(false)
                    .constrain(false)
                    .show(ui.ctx(), |ui| {
                        ui.set_width(panel_w);
                        ui.spacing_mut().item_spacing = vec2(10., 10.);
                        ui.label(
                            RichText::new("NEXT EPISODE")
                                .size(11.5 * scale)
                                .strong()
                                .color(theme_accent),
                        );
                        ui.label(
                            RichText::new(&next_title)
                                .size(26. * scale)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.label(
                            RichText::new(&next_desc)
                                .size(13.5 * scale)
                                .color(Color32::from_gray(195)),
                        );
                        ui.add_space(6. * scale);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12. * scale;
                            let btn_size = vec2(204., 48.) * scale;
                            let (btn_rect, btn_resp) =
                                ui.allocate_exact_size(btn_size, Sense::click());
                            let btn_resp = btn_resp.on_hover_cursor(CursorIcon::PointingHand);
                            let p = ui.painter();
                            p.rect_filled(
                                btn_rect,
                                8.0,
                                if btn_resp.hovered() {
                                    Color32::from_rgb(235, 235, 235)
                                } else {
                                    Color32::WHITE
                                },
                            );
                            // Circular countdown animation ring
                            let ring_center = btn_rect.left_center() + vec2(26. * scale, 0.);
                            let ring_r = 13. * scale;
                            p.circle_stroke(
                                ring_center,
                                ring_r,
                                Stroke::new(2.5, Color32::from_gray(205)),
                            );
                            let segs = 32usize;
                            let active_segs = ((segs as f32) * remaining).round() as usize;
                            if active_segs > 1 {
                                let pts: Vec<egui::Pos2> = (0..=active_segs)
                                    .map(|i| {
                                        let a = -std::f32::consts::FRAC_PI_2
                                            + (i as f32 / segs as f32) * std::f32::consts::TAU;
                                        ring_center + vec2(a.cos(), a.sin()) * ring_r
                                    })
                                    .collect();
                                p.add(egui::Shape::line(pts, Stroke::new(3.0, theme_accent)));
                            }
                            p.text(
                                ring_center,
                                Align2::CENTER_CENTER,
                                format!("{secs_left}"),
                                FontId::proportional(11.5 * scale),
                                Color32::BLACK,
                            );
                            p.text(
                                btn_rect.center() + vec2(14. * scale, 0.),
                                Align2::CENTER_CENTER,
                                &caption,
                                FontId::proportional(16. * scale),
                                Color32::BLACK,
                            );
                            if btn_resp.clicked() {
                                skip = true;
                            }

                            let wc_size = vec2(148., 48.) * scale;
                            let wc = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Watch Credits")
                                            .size(14.5 * scale)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_white_alpha(28))
                                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(70)))
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(wc_size),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if wc.clicked() {
                                watch = true;
                            }
                        });
                        ui.add_space(6. * scale);
                        // 0-5 star rating icons
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6. * scale;
                            ui.label(
                                RichText::new("Rate this episode")
                                    .size(12.5 * scale)
                                    .color(Color32::from_gray(175)),
                            );
                            for star in 1..=5u8 {
                                let filled = star <= rating;
                                let glyph = if filled { "★" } else { "☆" };
                                let color = if filled {
                                    Color32::from_rgb(255, 204, 51)
                                } else {
                                    Color32::from_gray(140)
                                };
                                let r = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(glyph).size(19. * scale).color(color),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE)
                                        .min_size(vec2(24., 24.) * scale),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text(format!("Rate {star}/5"));
                                if r.clicked() {
                                    rating = if rating == star { 0 } else { star };
                                    ui.ctx().data_mut(|d| d.insert_temp(rating_key, rating));
                                }
                            }
                            if rating > 0 {
                                ui.label(
                                    RichText::new(format!("{rating}/5"))
                                        .size(11.5 * scale)
                                        .color(Color32::from_gray(175)),
                                );
                            }
                        });
                    });
            } else {
                egui::Area::new(Id::new("cnx_segment_actions"))
                    .order(Order::Foreground)
                    .fixed_pos(if is_credits { primary.min - vec2(214. * scale, 0.) } else { primary.min })
                    .movable(false)
                    .constrain(false)
                    .show(ui.ctx(), |ui| {
                        ui.set_min_size(vec2(if is_credits { 416. } else { 202. }, 56.) * scale);
                        if is_credits {
                            let secondary = primary.translate(vec2(-214. * scale, 0.));
                            watch = segment_button(ui, secondary, Id::new("cnx_watch_credits"),
                                "Watch Credits", 22. * scale, &tk).clicked();
                        }
                        skip = segment_button(ui, primary, Id::new("cnx_skip_segment"),
                            &caption, 22. * scale, &tk).clicked();
                        let bar = Rect::from_min_size(primary.left_bottom() - vec2(0., 3.),
                            vec2(primary.width() * remaining, 3.));
                        ui.painter().rect_filled(bar, 0, theme_accent);
                    });
            }
            if watch {
                state.dismissed_segment_ids.insert(seg_id.clone());
                state.active_skip_prompt_started = None;
            } else if skip {
                state.skipped_segment_ids.insert(seg_id.clone());
                state.active_skip_prompt_started = None;
                action.skips_delta = action.skips_delta.saturating_add(1);
                if next {
                    command_sender(PlayerCommand::Next { token: snapshot.token });
                } else {
                    crate::player_ui::issue_skip(state, snapshot, target, true, command_sender);
                }
            }
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    } else {
        state.active_skip_prompt_started = None;
    }

    if !prompt_rendered {
        let now = Instant::now();
        state.osd_message.take_if(|(_, expires)| now >= *expires);
        state.skip_toast.take_if(|(_, ts)| ts.elapsed().as_secs_f32() >= 2.6);
        if let Some((msg, _)) = state.osd_message.as_ref().or(state.skip_toast.as_ref()) {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
            let offset = 56.0_f32.min(win_rect.height() - 40.0).max(0.0);
            egui::Area::new(Id::new("cnx_player_notice"))
                .order(Order::Foreground)
                .anchor(Align2::CENTER_TOP, vec2(0.0, offset))
                .interactable(false)
                .show(ui.ctx(), |ui| crate::player_ui::player_notice(ui, msg, theme_accent));
        }
    }
}

fn show_licences_dialog(ui: &mut Ui, win_rect: Rect, state: &mut PlayerUiState) {
    ui.painter().rect_filled(win_rect, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 140));
    let dw = 740.0_f32.min(win_rect.width() - 32.0);
    let dh = 640.0_f32.min(win_rect.height() - 48.0);
    let d_rect = Rect::from_center_size(win_rect.center(), vec2(dw, dh));

    egui::Area::new(Id::new("cnx_licences_dlg"))
        .order(Order::Tooltip)
        .fixed_pos(d_rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_clip_rect(d_rect);
            let (outer_r, _) = ui.allocate_exact_size(d_rect.size(), Sense::hover());
            ui.painter().add(panel_shadow().as_shape(outer_r, CornerRadius::same(R_DIALOG)));
            ui.painter().rect_filled(outer_r, CornerRadius::same(R_DIALOG), SURFACE_PANEL);
            ui.painter().rect_stroke(outer_r, CornerRadius::same(R_DIALOG), Stroke::new(1.0, BORDER_HAIRLINE), StrokeKind::Inside);

            let inner = outer_r.shrink(S24);
            let mut cui = ui.new_child(UiBuilder::new().max_rect(inner));
            cui.set_max_size(inner.size());

            cui.horizontal(|ui| {
                let (tr, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                ui.painter().rect_filled(tr, CornerRadius::same(12), ACCENT_TINT);
                draw_cnx_icon(ui.painter(), Rect::from_center_size(tr.center(), vec2(20.0, 20.0)), CnxIcon::Doc, ACCENT, 1.75);
                ui.add_space(12.0);
                ui.label(RichText::new("Open-source licences").font(font_outfit_semibold(16.0)).color(TEXT_PRIMARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cr, c_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                    ui.painter().rect_filled(cr, CornerRadius::same(10), if c_resp.hovered() { SURFACE_HOVER } else { SURFACE_RAISED });
                    draw_cnx_icon(ui.painter(), Rect::from_center_size(cr.center(), vec2(14.0, 14.0)), CnxIcon::CloseX, TEXT_PRIMARY, 1.75);
                    if c_resp.clicked() { state.licences_dialog_open = false; }
                });
            });
            cui.add_space(18.0);
            egui::ScrollArea::vertical().max_height(cui.available_height()).auto_shrink([false, false]).show(&mut cui, |ui| {
                for (name, ver, lic, url) in [
                    ("mpv", "0.40.0", "GPL-2.0 / LGPL-2.1", "https://mpv.io"),
                    ("libplacebo", "7.399.0", "LGPL-2.1", "https://libplacebo.org"),
                    ("FFmpeg", "7.1", "LGPL-2.1 / GPL-2.0", "https://ffmpeg.org"),
                    ("egui / eframe", "0.31", "MIT / Apache-2.0", "https://github.com/emilk/egui"),
                    ("Outfit Font", "1.0", "OFL-1.1", "https://github.com/Outfitio/Outfit-Fonts"),
                    ("JetBrains Mono", "2.304", "OFL-1.1", "https://github.com/JetBrains/JetBrainsMono"),
                ] {
                    ui.label(RichText::new(format!("▪ {name} {ver} — {lic}")).font(font_outfit_medium(13.0)).color(TEXT_PRIMARY));
                    if ui.add(egui::Label::new(RichText::new(url).font(font_outfit_regular(13.0)).color(ACCENT).underline()).sense(Sense::click())).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                    ui.add_space(14.0);
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_layout_has_no_overlaps_and_stays_inside_window() {
        for (w, h) in [
            (480.0_f32, 360.0_f32),
            (720.0, 480.0),
            (1280.0, 720.0),
            (1920.0, 1080.0),
            (2576.0, 1042.0),
            (3840.0, 2160.0),
        ] {
            let win = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            for pk in [
                None,
                Some(PanelKind::Viewing),
                Some(PanelKind::SubsAudio),
                Some(PanelKind::Queue),
                Some(PanelKind::Bookmarks),
            ] {
                let l = compute_layout(win, 1.0, false, pk, true);
                assert!(win.contains_rect(l.title_bar), "title_bar outside {w}x{h}");
                assert!(win.contains_rect(l.video), "video outside {w}x{h}");
                assert!(win.contains_rect(l.top_pill), "top_pill outside {w}x{h}");
                assert!(win.contains_rect(l.title_block), "title_block outside {w}x{h}");
                assert!(!l.title_block.intersects(l.top_pill), "title_block overlaps top_pill at {w}x{h}");
                if let Some(pr) = l.panel {
                    assert!(win.contains_rect(pr), "panel {:?} outside {w}x{h}: {:?}", pk, pr);
                    assert!(!pr.intersects(l.top_pill), "panel {:?} overlaps top_pill at {w}x{h}", pk);
                }
            }
        }
    }

    #[test]
    fn static_sub_margin_sits_above_timeline_across_resolutions() {
        for (w, h) in [(1280.0_f32, 720.0_f32), (1920.0, 1080.0), (2560.0, 1440.0), (3840.0, 2160.0)] {
            let win = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let l_windowed = compute_layout(win, 1.0, false, None, true);
            let l_fullscreen = compute_layout(win, 1.0, true, None, true);
            assert_eq!(l_fullscreen.control_row.bottom(), win.bottom() - 5.);
            assert_eq!(l_fullscreen.seek_row.top(), l_windowed.seek_row.top() + 10.);
            let margin = compute_static_sub_margin_y(&l_fullscreen);
            let scaled_px = (margin as f32) * (h / 720.0);
            let timeline_from_bottom = l_fullscreen.video.bottom() - l_fullscreen.seek_row.top();
            assert!(
                scaled_px > timeline_from_bottom,
                "subtitle margin ({scaled_px}px) must sit above timeline ({timeline_from_bottom}px) at {w}x{h}"
            );
        }
    }

    #[test]
    fn viewing_button_registers_panel_on_release_frame() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 720.0));
        let layout = compute_layout(rect, 1.0, false, None, false);
        let button = layout.right_pill.min + vec2(5.0 + 2.0 * 38.0 + 18.0, 23.0);
        let mut state = PlayerUiState::default();
        let snapshot = PlayerSnapshot { state: PlaybackState::Paused, ..Default::default() };
        let tokens = crate::shell_tokens::ShellTokens::default();
        for press in [None, Some(true), Some(false)] {
            let mut events = vec![egui::Event::PointerMoved(button)];
            if let Some(pressed) = press {
                events.push(egui::Event::PointerButton {
                    pos: button, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                });
            }
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), events, ..Default::default() }, |ui| {
                show_cnx_player(ui, &snapshot, &tokens, None, &mut state, None, &mut |_| {});
            });
            out.textures_delta.clear();
        }
        assert_eq!(state.panel, Some(PlayerPanel::Viewing));
        assert!(ctx.memory(|m| m.area_rect(Id::new("cnx_viewing_panel")).is_some()));
    }

    #[test]
    fn locked_mode_blocks_all_commands_and_actions() {
        let ctx = egui::Context::default();
        let tokens = crate::shell_tokens::ShellTokens::default();
        let snapshot = PlayerSnapshot {
            token: 42,
            state: PlaybackState::Playing,
            duration_secs: 120.0,
            position_secs: 10.0,
            volume: 60.0,
            ..Default::default()
        };
        let mut ui_state = PlayerUiState {
            locked_mode: true,
            active_path: None,
            ..Default::default()
        };

        let events = vec![
            egui::Event::Key { key: Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::ArrowLeft, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::ArrowRight, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::ArrowUp, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::M, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::Backspace, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: pos2(400.0, 300.0), button: PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: pos2(400.0, 300.0), button: PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos: pos2(400.0, 300.0), button: PointerButton::Extra1, pressed: true, modifiers: egui::Modifiers::NONE },
        ];
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            events,
            ..Default::default()
        };

        let mut sent = Vec::new();
        let mut action = PlayerUiAction::default();
        ctx.begin_pass(raw);
        egui::Area::new(Id::unique("test_locked_area"))
            .fixed_pos(pos2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.set_min_size(vec2(1280.0, 720.0));
                ui.set_max_size(vec2(1280.0, 720.0));
                action = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                    sent.push(cmd);
                });
            });
        let mut out = ctx.end_pass();
        out.textures_delta.clear();

        assert!(sent.is_empty(), "locked mode must execute zero commands, got: {sent:?}");
        assert!(!action.leave, "locked mode must not leave");
        assert!(action.toggle_fullscreen.is_none(), "locked mode must not toggle fullscreen");
        assert!(!action.toggle_pip, "locked mode must not toggle PiP");
        assert!(ui_state.locked_mode, "unlock must only happen on Unlock button click or W key");
    }

    #[test]
    fn w_key_toggles_lock_mode_on_and_off() {
        let ctx = egui::Context::default();
        let tokens = crate::shell_tokens::ShellTokens::default();
        let snapshot = PlayerSnapshot {
            token: 99,
            state: PlaybackState::Playing,
            duration_secs: 120.0,
            position_secs: 15.0,
            volume: 60.0,
            ..Default::default()
        };
        let mut ui_state = PlayerUiState {
            active_path: None,
            ..Default::default()
        };

        let run_frame = |ui_state: &mut PlayerUiState, events: Vec<egui::Event>| -> (PlayerUiAction, Vec<PlayerCommand>) {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
                events,
                ..Default::default()
            };
            let mut sent = Vec::new();
            let mut action = PlayerUiAction::default();
            ctx.begin_pass(raw);
            egui::Area::new(Id::unique("test_w_lock_area"))
                .fixed_pos(pos2(0.0, 0.0))
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(1280.0, 720.0));
                    ui.set_max_size(vec2(1280.0, 720.0));
                    action = show_cnx_player(ui, &snapshot, &tokens, None, ui_state, None, &mut |cmd| {
                        sent.push(cmd);
                    });
                });
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
            (action, sent)
        };

        let w_key = || vec![egui::Event::Key {
            key: Key::W,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }];

        let _ = run_frame(&mut ui_state, Vec::new());

        let (act1, sent1) = run_frame(&mut ui_state, w_key());
        assert!(ui_state.locked_mode);
        assert!(sent1.is_empty(), "expected no commands on W lock, got: {sent1:?}");
        assert!(!act1.leave);

        let (_, sent_space) = run_frame(
            &mut ui_state,
            vec![egui::Event::Key {
                key: Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(ui_state.locked_mode);
        assert!(sent_space.is_empty());

        let (_, sent2) = run_frame(&mut ui_state, w_key());
        assert!(!ui_state.locked_mode);
        assert!(sent2.is_empty());
    }

    #[test]
    fn dragging_timeline_commits_once_without_toggling_playback() {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.,720.));
        let y = compute_layout(rect,1.,false,None,false).seek_row.center().y;
        for playback in [PlaybackState::Playing, PlaybackState::Paused] {
            let ctx = egui::Context::default();
            let tokens = crate::shell_tokens::ShellTokens::default();
            let snapshot = PlayerSnapshot { token:55, state:playback, duration_secs:600.,
                position_secs:100., ..Default::default() };
            let mut state = PlayerUiState { overlays_visible:true, ..Default::default() };
            let mut sent = Vec::new();
            for (frame,x) in [300.,300.,300.,500.,720.,920.,920.].into_iter().enumerate() {
                let pos = pos2(x,y);
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if frame==2 || frame==6 {
                    events.push(egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,
                        pressed:frame==2,modifiers:Default::default()});
                }
                let mut out = ctx.run_ui(egui::RawInput{screen_rect:Some(rect),events,
                    time:Some(frame as f64 * 0.1),..Default::default()}, |ui|{
                    let _ = show_cnx_player(ui,&snapshot,&tokens,None,&mut state,None,&mut |cmd|sent.push(cmd));
                });
                out.textures_delta.clear();
                assert!(!sent.iter().any(|c| matches!(c,PlayerCommand::Pause{..}|PlayerCommand::Play{..})));
                let seeks: Vec<_> = sent.iter().filter_map(|c| match c {
                    PlayerCommand::Seek{seconds,exact:false,..} => Some(*seconds), _=>None
                }).collect();
                assert_eq!(seeks.len(),usize::from(frame==6),"frame {frame}");
                if frame==6 {assert!(seeks[0]>400.);}
            }
        }
    }

    #[test]
    fn smooth_seek_rel_pins_dot_and_compounds_deltas() {
        let ctx = egui::Context::default();
        let tokens = crate::shell_tokens::ShellTokens::default();
        let snapshot = PlayerSnapshot {
            token: 55,
            state: PlaybackState::Playing,
            duration_secs: 600.0,
            position_secs: 100.0,
            volume: 80.0,
            ..Default::default()
        };
        let mut ui_state = PlayerUiState {
            skip_secs: 10.0,
            ..Default::default()
        };

        let mut sent = Vec::new();
        for evs in [
            Vec::new(),
            vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            vec![egui::Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        ] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
                events: evs,
                ..Default::default()
            };
            ctx.begin_pass(raw);
            egui::Area::new(Id::unique("test_smooth_seek_area"))
                .fixed_pos(pos2(0.0, 0.0))
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(1280.0, 720.0));
                    ui.set_max_size(vec2(1280.0, 720.0));
                    let _ = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                        sent.push(cmd);
                    });
                });
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
        }

        let seek_targets: Vec<f64> = sent
            .iter()
            .filter_map(|c| match c {
                // Arrow-key skips now run through the Netflix-style
                // transition (SkipRel) instead of a plain relative seek.
                PlayerCommand::SkipRel { seconds, .. } => Some(*seconds),
                PlayerCommand::Seek { seconds, .. } => Some(*seconds),
                _ => None,
            })
            .collect();
        assert_eq!(seek_targets, vec![10.0, 10.0], "rapid skips must compound cleanly via seek_hold");
        assert_eq!(ui_state.seek_hold.map(|(p, _)| p), Some(120.0));
    }

    #[test]
    fn sub_margin_stays_above_timeline_when_controls_fade() {
        let ctx = egui::Context::default();
        let tokens = crate::shell_tokens::ShellTokens::default();
        let snapshot = PlayerSnapshot {
            token: 7,
            state: PlaybackState::Playing,
            duration_secs: 600.0,
            ..Default::default()
        };
        let mut ui_state = PlayerUiState {
            overlays_visible: true,
            ..Default::default()
        };

        let mut sent_margins = Vec::new();
        for frame in 0..60 {
            let visible = !(5..32).contains(&frame);
            ui_state.overlays_visible = visible;
            ui_state.last_activity = if visible {
                Instant::now()
            } else {
                Instant::now() - Duration::from_secs(10)
            };
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
                ..Default::default()
            };
            ctx.begin_pass(raw);
            egui::Area::new(Id::unique("test_sub_area"))
                .fixed_pos(pos2(0.0, 0.0))
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(1280.0, 720.0));
                    ui.set_max_size(vec2(1280.0, 720.0));
                    let _ = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                        if let PlayerCommand::SetSubMarginY { margin_y, .. } = cmd {
                            sent_margins.push(margin_y);
                        }
                    });
                });
            let mut out = ctx.end_pass();
            out.textures_delta.clear();
        }

        assert_eq!(sent_margins, [106]);

        // A 720px framebuffer cropped by 90px on both sides and scaled back to 720.
        set_subtitle_transform(&ctx, 7, 90., 0.75, 90.);
        ctx.begin_pass(Default::default());
        egui::Area::new(Id::unique("crop")).show(&ctx, |ui| {
            assert!(matches!(subtitle_margin_change(ui, 7, 106),
                Some(PlayerCommand::SetSubMarginY { margin_y: 170, .. })));
            // Fill crops 90 units off each side vertically. The same
            // screen-space margin must survive switching back to Off.
            set_subtitle_transform(&ctx, 7, 0., 1., 0.);
            assert!(matches!(subtitle_margin_change(ui, 7, 106),
                Some(PlayerCommand::SetSubMarginY { margin_y: 106, .. })));
            assert!(matches!(subtitle_margin_change(ui, 8, 106),
                Some(PlayerCommand::SetSubMarginY { margin_y: 106, .. })));
        });
        let _ = ctx.end_pass();
    }

    #[test]
    fn split_credits_preserve_post_credits_scenes() {
        let mut credits = valor_core::models::Bookmark {
            id:"credits".into(),fingerprint:"movie".into(),title:"Credits".into(),
            start_secs:100.,end_secs:None,category:"credits".into(),created_at:chrono::Utc::now()
        };
        let mut scene=credits.clone();
        scene.category="post_credits".into();
        scene.start_secs=150.;
        scene.end_secs=Some(175.);
        let state = PlayerUiState {bookmarks:vec![scene],..Default::default()};
        assert_eq!(state.segment_end(&credits,200.),Some(150.));
        credits.start_secs=155.;
        assert_eq!(state.segment_end(&credits,200.),None);
        credits.start_secs=175.;
        assert_eq!(state.segment_end(&credits,200.),Some(200.));
    }

    #[test]
    fn credits_prompt_waits_5s_and_plays_next_after_timeout() {
        let ctx = egui::Context::default();
        let tokens = crate::shell_tokens::ShellTokens::default();
        let snapshot = PlayerSnapshot {
            token: 9,
            state: PlaybackState::Playing,
            position_secs: 3640.0,
            duration_secs: 3720.0,
            queue: vec![
                valor_player::PlayerQueueEntry { path: "ep1.mkv".into(), title: "Ep 1".into(), duration_secs: Some(3720) },
                valor_player::PlayerQueueEntry { path: "ep2.mkv".into(), title: "Ep 2".into(), duration_secs: Some(3720) },
            ],
            queue_index: 0,
            ..Default::default()
        };
        let mut ui_state = PlayerUiState {
            auto_skip_outro: true,
            bookmarks: vec![valor_core::models::Bookmark {
                id: "tidb-fp-credits-0".to_string(),
                fingerprint: "fp".to_string(),
                title: "Outro / Credits".to_string(),
                start_secs: 3630.0,
                end_secs: None,
                category: "credits".to_string(),
                created_at: chrono::Utc::now(),
            }],
            ..Default::default()
        };

        let mut sent_next = 0usize;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        ctx.begin_pass(raw.clone());
        let mut action = PlayerUiAction::default();
        egui::Area::new(Id::unique("test_credits_prompt"))
            .fixed_pos(pos2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.set_min_size(vec2(1280.0, 720.0));
                ui.set_max_size(vec2(1280.0, 720.0));
                action = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                    if matches!(cmd, PlayerCommand::Next { .. }) {
                        sent_next += 1;
                    }
                });
            });
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        assert_eq!(sent_next, 0, "must wait 5s with Watch Credits button before playing next");
        assert!(ui_state.active_skip_prompt_started.is_some());

        ui_state.active_skip_prompt_started = Some((
            "tidb-fp-credits-0".to_string(),
            Instant::now() - Duration::from_secs_f32(5.1),
        ));
        ctx.begin_pass(raw);
        egui::Area::new(Id::unique("test_credits_timeout"))
            .fixed_pos(pos2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.set_min_size(vec2(1280.0, 720.0));
                ui.set_max_size(vec2(1280.0, 720.0));
                action = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                    if matches!(cmd, PlayerCommand::Next { .. }) {
                        sent_next += 1;
                    }
                });
            });
        let mut out = ctx.end_pass();
        out.textures_delta.clear();

        assert_eq!(sent_next, 1);
        assert_eq!(action.skips_delta, 1);
        assert!(ui_state.skipped_segment_ids.contains("tidb-fp-credits-0"));
    }

    #[test]
    fn intro_prompt_shows_3s_before_and_keeps_playing_after_5s_timeout() {
        check_intro_timeout(false);
    }

    #[test]
    fn zip_intro_timeout_leaves_auto_skip_armed() {
        check_intro_timeout(true);
    }

    fn check_intro_timeout(zip: bool) {
        let ctx = egui::Context::default();
        let tokens = crate::shell_tokens::ShellTokens::default();
        let snapshot = PlayerSnapshot {
            token: 11,
            path: zip.then(|| "http://127.0.0.1:8000/valor-zip/a/episode.mkv".into()),
            state: PlaybackState::Playing,
            position_secs: 58.0,
            duration_secs: 1500.0,
            ..Default::default()
        };
        let mut ui_state = PlayerUiState {
            auto_skip_intro: true,
            bookmarks: vec![valor_core::models::Bookmark {
                id: "tidb-fp-intro-0".to_string(),
                fingerprint: "fp".to_string(),
                title: "Intro".to_string(),
                start_secs: 60.0,
                end_secs: Some(145.0),
                category: "intro".to_string(),
                created_at: chrono::Utc::now(),
            }],
            ..Default::default()
        };

        let mut seeks = Vec::new();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
            ..Default::default()
        };
        ctx.begin_pass(raw.clone());
        egui::Area::new(Id::unique("test_intro_start"))
            .fixed_pos(pos2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.set_min_size(vec2(1280.0, 720.0));
                ui.set_max_size(vec2(1280.0, 720.0));
                let _ = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                    if let PlayerCommand::Seek { seconds, .. } = cmd {
                        seeks.push(seconds);
                    }
                });
            });
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        assert_eq!(
            ui_state.active_skip_prompt_started.as_ref().map(|(id, _)| id.as_str()),
            Some("tidb-fp-intro-0")
        );
        assert!(seeks.is_empty());

        ui_state.active_skip_prompt_started = Some((
            "tidb-fp-intro-0".to_string(),
            Instant::now() - Duration::from_secs_f32(5.1),
        ));
        ctx.begin_pass(raw);
        egui::Area::new(Id::unique("test_intro_timeout"))
            .fixed_pos(pos2(0.0, 0.0))
            .show(&ctx, |ui| {
                ui.set_min_size(vec2(1280.0, 720.0));
                ui.set_max_size(vec2(1280.0, 720.0));
                let _ = show_cnx_player(ui, &snapshot, &tokens, None, &mut ui_state, None, &mut |cmd| {
                    if let PlayerCommand::Seek { seconds, .. } = cmd {
                        seeks.push(seconds);
                    }
                });
            });
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        assert!(seeks.is_empty(), "intro must keep playing when 5s expires unclicked");
        assert_eq!(ui_state.dismissed_segment_ids.contains("tidb-fp-intro-0"), !zip);
        if zip {
            let at_skip = PlayerSnapshot { position_secs: 63., ..snapshot };
            let mut commands = Vec::new();
            ui_state.zip_auto_skip(&at_skip, &mut |cmd| commands.push(cmd));
            assert!(matches!(commands.as_slice(), [PlayerCommand::Skip { seconds: 145., .. }]));
        }
    }

    #[test]
    fn shortcuts_v_b_c_cycle_subs_audio_and_crop_with_osd() {
        let mut cmds = Vec::new();
        let snap = PlayerSnapshot {
            token: 3,
            tracks: vec![
                PlayerTrack { id: 1, kind: "audio".into(), language: Some("jpn".into()), selected: true, ..Default::default() },
                PlayerTrack { id: 2, kind: "audio".into(), language: Some("eng".into()), selected: false, ..Default::default() },
                PlayerTrack { id: 10, kind: "sub".into(), language: Some("eng".into()), selected: false, ..Default::default() },
            ],
            ..Default::default()
        };
        let mut ui_state = PlayerUiState::default();
        let s_lbl = cycle_subtitle_track(&snap, &mut |c| cmds.push(c));
        assert!(s_lbl.contains("English"), "got {s_lbl}");
        let a_lbl = cycle_audio_track(&snap, &mut |c| cmds.push(c));
        assert!(a_lbl.contains("English"), "got {a_lbl}");
        let c_lbl = cycle_picture_fit_mode(&mut ui_state, &snap, &mut |c| cmds.push(c));
        assert_eq!(ui_state.picture_fit_mode, "fill");
        assert_eq!(c_lbl, "Picture: Fill");
        assert_eq!(cmds.len(), 4);
    }

    #[test]
    fn local_file_layout_shrinks_right_pill_by_one_quality_button() {
        // Local files have no stream-quality selector: the right pill
        // must be exactly one 36px button (+2px gap) narrower than the
        // streaming layout at every window size tested.
        for (w, h) in [(480.0_f32, 360.0_f32), (1280.0, 720.0), (1920.0, 1080.0)] {
            let win = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let streaming = compute_layout(win, 1.0, false, None, true);
            let local = compute_layout(win, 1.0, false, None, false);
            assert!(
                (streaming.right_pill.width() - local.right_pill.width() - 38.0).abs() < 0.01,
                "right pill must shrink by one button at {w}x{h}: {} vs {}",
                streaming.right_pill.width(),
                local.right_pill.width()
            );
            // Right edge stays anchored; the freed space goes to the left.
            assert!((streaming.right_pill.right() - local.right_pill.right()).abs() < 0.01);
            assert!(local.right_pill.left() > streaming.right_pill.left());
        }
    }

    #[test]
    fn queue_panel_fills_video_height_in_compact_window() {
        let win = Rect::from_min_size(pos2(0.0, 0.0), vec2(540.0, 420.0));
        let l = compute_layout(win, 1.0, false, Some(PanelKind::Queue), true);
        let q = l.panel.expect("queue rect");
        assert_eq!(q.height(), l.video.height());
        assert_eq!(q.top(), l.video.top());
    }

    #[test]
    fn netflix_backward_cache_tints_track_dark_red_with_nothing_underneath() {
        let ctx = egui::Context::default();
        let accent = Color32::from_rgb(0xE5, 0x09, 0x14); // Netflix red
        let track = Rect::from_min_size(pos2(0.0, 100.0), vec2(1000.0, 4.0));
        let played_x = 400.0;
        let snapshot = PlayerSnapshot {
            duration_secs: 1000.0,
            position_secs: 400.0,
            disk_ranges: vec![(200.0, 600.0)],
            ram_ranges: vec![(320.0, 420.0)],
            ..PlayerSnapshot::default()
        };

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_cached_back_tint(ui, track, played_x, &snapshot, accent, 1.0);
        });
        output.textures_delta.clear();
        let rects: Vec<(Rect, Color32)> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Rect(r) => Some((r.rect, r.fill)),
                _ => None,
            })
            .collect();

        assert_eq!(rects.len(), 2, "expected disk + ram backward tint rects");
        for (rect, fill) in &rects {
            // Strictly inside the played segment and exact track height — nothing below track.bottom().
            assert!(rect.top() >= track.top() && rect.bottom() <= track.bottom());
            assert!(rect.left() >= track.left() && rect.right() <= played_x);
            // Dark red tint (strictly darker than Netflix red, never white/grey).
            assert!(fill.r() > 0 && fill.r() < accent.r());
            assert!(fill.g() <= accent.g() && fill.b() <= accent.b());
            assert!(fill.r() > fill.g() * 4 && fill.r() > fill.b() * 4);
        }
        assert_eq!(rects[0].0, Rect::from_min_max(pos2(200.0, 100.0), pos2(400.0, 104.0)));
        assert_eq!(rects[0].1, Color32::from_rgb(128, 5, 11)); // #80050B disk dark red
        assert_eq!(rects[1].0, Rect::from_min_max(pos2(320.0, 100.0), pos2(400.0, 104.0)));
        assert_eq!(rects[1].1, Color32::from_rgb(92, 4, 8)); // #5C0408 RAM deeper dark red
    }
}

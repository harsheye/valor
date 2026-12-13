use crate::history::data::{format_duration_short, HistoryItem};
use crate::texture_cache::LruTextureCache;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// VALOR History row design tokens (Phase 2 — pixel match to reference)
// ---------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0F);
/// Secondary page surface: #101012
pub const BG2: Color32 = Color32::from_rgb(0x10, 0x10, 0x12);
/// Standard collapsed row background: #141416
pub const ROW_BG: Color32 = Color32::from_rgb(0x16, 0x16, 0x18);
/// Expanded header background (slightly lighter): #19191C
pub const ROW_BG_EXPANDED: Color32 = Color32::from_rgb(0x19, 0x19, 0x1C);
/// Expanded inner panel background: #19191C
pub const PANEL_BG: Color32 = Color32::from_rgb(0x19, 0x19, 0x1C);
pub const CARD: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
pub const HOVER: Color32 = Color32::from_rgb(0x24, 0x24, 0x27);
/// Elevated control surface: #202023
pub const ELEVATED_SURFACE: Color32 = Color32::from_rgb(0x20, 0x20, 0x23);
/// Row border: #27272B
pub const BORDER: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
/// Expanded inner panel border: #27272B
pub const PANEL_BORDER: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
pub const TEXT: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF5);
/// Metadata text: #B0B0B5 (secondary) / #85858C (muted)
pub const SECONDARY_TEXT: Color32 = Color32::from_rgb(0xB0, 0xB0, 0xB5);
pub const MUTED: Color32 = Color32::from_rgb(0x85, 0x85, 0x8C);
/// Muted text inside expanded panel (slightly lighter)
pub const MUTED_DETAIL: Color32 = Color32::from_rgb(0xA8, 0xA8, 0xAD);
/// Accent / rating / flame: #FF3045
pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);
/// Progress fill: #FF3045
pub const PROGRESS: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);
/// Progress track bg: #303033
pub const TRACK: Color32 = Color32::from_rgb(0x30, 0x30, 0x33);
/// Resume button base: #A51C30
pub const RESUME_BG: Color32 = Color32::from_rgb(0xA5, 0x1C, 0x30);
/// Resume button hover: #C92539
pub const RESUME_HOVER: Color32 = Color32::from_rgb(0xC9, 0x25, 0x39);
/// Resume button pressed: #891626
pub const RESUME_PRESSED: Color32 = Color32::from_rgb(0x89, 0x16, 0x26);
/// Pill background: #202023
pub const PILL_BG: Color32 = Color32::from_rgb(0x20, 0x20, 0x23);
/// Pill border: #27272B
pub const PILL_BORDER: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
/// Dark neutral placeholder for missing artwork
pub const THUMB_PLACEHOLDER: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x1F);
pub const SUCCESS: Color32 = Color32::from_rgb(0x6F, 0xCF, 0x97);

// Phase 1 upper-section aliases (header / toolbar / stat cards). These do not
// affect the Phase 2 row rendering above.
pub const ELEVATED: Color32 = Color32::from_rgb(0x19, 0x19, 0x1B);
pub const CONTROL: Color32 = Color32::from_rgb(0x17, 0x17, 0x19);
pub const SECONDARY: Color32 = Color32::from_rgb(0xBD, 0xBD, 0xBF);
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(0xA7, 0x1D, 0x30);
pub const ACCENT_SURFACE: Color32 = Color32::from_rgb(0x30, 0x15, 0x19);

/// Collapsed row height (comfortable desktop minimum; content-driven — rows
/// grow when metadata wraps at narrow widths).
pub const ROW_H: f32 = 112.0;
/// Expanded *detail* height (description now allows three readable lines and
/// two wrapping metadata lines).
pub const EXPANDED_H: f32 = 190.0;
/// Expanded row *header* height (same thumbnail as collapsed rows).
pub const EXPANDED_HEADER_H: f32 = 112.0;
/// Vertical gap between rows inside a date group.
pub const ROW_GAP: f32 = 8.0;
/// expanded header and its detail panel share one outer container; 0 = flush.
pub const PANEL_GAP: f32 = 0.0;

// Scale-independent (reference-scale) geometry. All multiplied by `s` (scale)
// at paint time so 1.0 == reference pixels. Thumbnails are 16:9 and are
// IDENTICAL for collapsed and expanded-header states.
pub const THUMB_W: f32 = 176.0;
pub const THUMB_H: f32 = 99.0;
pub const THUMB_W_EXPANDED: f32 = 176.0;
pub const THUMB_H_EXPANDED: f32 = 99.0;
pub const DETAIL_THUMB_W: f32 = 224.0;
pub const DETAIL_THUMB_H: f32 = 126.0;
pub const RESUME_W: f32 = 100.0;
pub const RESUME_H: f32 = 36.0;
pub const PROGRESS_W: f32 = 140.0;
pub const PROGRESS_H: f32 = 6.0;
pub const OVERFLOW_HIT: f32 = 32.0;
pub const CHEVRON_HIT: f32 = 32.0;
pub const ROW_RADIUS: f32 = 10.0;
pub const THUMB_RADIUS: f32 = 6.0;
pub const PILL_H: f32 = 23.0;
pub const ACTION_BTN_W: f32 = 42.0;
pub const ACTION_BTN_H: f32 = 36.0;
pub const TRAKT_BTN_W: f32 = 96.0;

fn r(v: f32) -> CornerRadius {
    CornerRadius::same(v.round() as u8)
}

/// Attach a hover tooltip to an already-painted text rect (egui 0.37
/// `Painter::text` returns a `Rect`, which has no `on_hover_text`).
fn hover_text(ui: &Ui, rect: Rect, text: impl Into<String>) {
    let resp = ui.interact(rect, ui.id().with(("hist_tip", rect.min.x.to_bits(), rect.min.y.to_bits())), Sense::hover());
    let _ = resp.on_hover_text(text.into());
}

fn pct(item: &HistoryItem) -> u32 {
    (item.progress.clamp(0.0, 1.0) * 100.0).round() as u32
}

fn play_label(item: &HistoryItem) -> &'static str {
    if item.progress >= 0.90 { "Replay" } else if item.paused_at_secs == 0 { "Play" } else { "Resume" }
}

fn resume_start(item: &HistoryItem) -> f64 {
    if item.progress >= 0.90 { 0.0 } else { item.paused_at_secs as f64 }
}

fn font_semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("OutfitSemiBold".into()))
}

fn font_reg(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("OutfitRegular".into()))
}

fn font_med(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("OutfitMedium".into()))
}

fn text_w(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.ctx().fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, TEXT).size().x)
}

fn ellipsize(ui: &Ui, text: &str, font: FontId, max_w: f32) -> String {
    if max_w < 24.0 {
        return String::new();
    }
    if text_w(ui, text, font.clone()) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 1usize;
    let mut hi = chars.len();
    let mut best = "\u{2026}".to_string();
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let take: String = chars.iter().take(mid).collect();
        let cand = format!("{take}\u{2026}");
        if text_w(ui, &cand, font.clone()) <= max_w {
            best = cand;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    best
}

/// Confirmation colour: real playback progress (paused / duration), never
/// accumulated watch time.
fn is_completed(item: &HistoryItem) -> bool {
    item.marked_done || item.progress >= 0.90
}

// ---------------------------------------------------------------------------
// Thumbnail painting (cover-crop, cached textures only — never re-decodes)
// ---------------------------------------------------------------------------

/// Paint `item`'s artwork cover-cropped into `rect`, clipped to `rad`.
/// Cached backdrop/poster texture first (same key as before), then the local
/// history thumbnail. Missing/blank art falls back to a dark neutral
/// placeholder (spec §5) — never a bright rectangle.
fn paint_thumb(ui: &mut Ui, textures: &mut LruTextureCache, rect: Rect, item: &HistoryItem, rad: CornerRadius) {
    let key = if item.fingerprint.is_empty() {
        format!("hist:{}", item.session_id)
    } else {
        item.fingerprint.clone()
    };
    let mut tex: Option<egui::TextureHandle> = None;
    if let Some(p) = item.backdrop_path.as_ref().or(item.poster_path.as_ref()) {
        tex = textures.get_or_request(ui.ctx(), &format!("{key}:art"), Some(p)).cloned();
    }
    if tex.is_none() {
        if let Some(p) = &item.thumbnail_path {
            tex = textures.get_or_request(ui.ctx(), &format!("history-thumb:{key}"), Some(p)).cloned();
        }
    }
    let painter = ui.painter();
    if let Some(h) = tex {
        let ts = h.size_vec2();
        let (uv_min, uv_max) = if ts.x > 0.0 && ts.y > 0.0 && rect.height() > 0.0 {
            let tr = rect.width() / rect.height();
            let sr = ts.x / ts.y;
            if sr > tr {
                let m = (1.0 - tr / sr) * 0.5;
                (egui::pos2(m, 0.0), egui::pos2(1.0 - m, 1.0))
            } else {
                let m = (1.0 - sr / tr) * 0.5;
                (egui::pos2(0.0, m), egui::pos2(1.0, 1.0 - m))
            }
        } else {
            (egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
        };
        egui::Image::new(egui::load::SizedTexture::from_handle(&h))
            .uv(Rect::from_min_max(uv_min, uv_max))
            .corner_radius(rad)
            .paint_at(ui, rect);
    } else {
        painter.rect_filled(rect, rad, THUMB_PLACEHOLDER);
    }
}

// ---------------------------------------------------------------------------
// Icon glyphs (hand-drawn, sized to the reference)
// ---------------------------------------------------------------------------

/// Consistent Lucide-style stroke weight (egui 0.37 Stroke is width+color).
fn icon_stroke(color: Color32, w: f32) -> Stroke {
    Stroke::new(w, color)
}

fn draw_play(painter: &egui::Painter, rect: Rect, color: Color32) {
    let s = rect.height().min(14.0);
    let cx = rect.center().x - s * 0.18;
    let cy = rect.center().y;
    let pts = vec![
        pos2(cx - s * 0.5, cy - s * 0.62),
        pos2(cx - s * 0.5, cy + s * 0.62),
        pos2(cx + s * 0.72, cy),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn draw_star(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
        let rad = if i % 2 == 0 { radius } else { radius * 0.45 };
        pts.push(pos2(center.x + ang.cos() * rad, center.y + ang.sin() * rad));
    }
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn draw_chevron(painter: &egui::Painter, rect: Rect, color: Color32, up: bool) {
    // Lucide chevron (14-16px glyph): one polyline so the apex joins cleanly.
    let c = rect.center();
    let w = 7.0f32;
    let h = 4.5f32;
    let tip_y = if up { c.y - h } else { c.y + h };
    let end_y = if up { c.y + h } else { c.y - h };
    painter.add(egui::Shape::line(
        vec![pos2(c.x - w, end_y), pos2(c.x, tip_y), pos2(c.x + w, end_y)],
        icon_stroke(color, 1.8),
    ));
}

/// Vertical three-dot overflow glyph.
fn draw_dots_vertical(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    for i in -1i32..=1 {
        painter.circle_filled(pos2(center.x, center.y + i as f32 * 6.0), 1.9, color);
    }
}

/// Vertical three-dot overflow glyph (reference: vertical ellipsis).
#[allow(dead_code)]
fn draw_dots(painter: &egui::Painter, rect: Rect, color: Color32) {
    draw_dots_vertical(painter, rect.center(), color);
}

fn draw_bookmark(painter: &egui::Painter, rect: Rect, color: Color32, filled: bool) {
    // Lucide `bookmark`: rounded outline with a V notch.
    let w = 12.0f32;
    let h = 17.0f32;
    let x0 = rect.center().x - w * 0.5;
    let y0 = rect.center().y - h * 0.5;
    let rr = 2.0;
    let notch_y = y0 + h * 0.68;
    let pts = vec![
        pos2(x0 + rr, y0),
        pos2(x0 + w - rr, y0),
        pos2(x0 + w, y0 + rr),
        pos2(x0 + w, y0 + h - rr),
        pos2(x0 + w - rr, y0 + h),
        pos2(x0 + w * 0.5, notch_y),
        pos2(x0, y0 + h),
        pos2(x0, y0 + rr),
    ];
    if filled {
        painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        painter.add(egui::Shape::closed_line(pts, icon_stroke(color, 1.8)));
    }
}

/// Lucide `heart`: parametric heart curve sampled as a smooth closed path
/// (recognisable rounded heart, not a hexagon).
fn heart_points(c: egui::Pos2, s: f32) -> Vec<egui::Pos2> {
    let mut pts = Vec::with_capacity(28);
    for i in 0..28 {
        let t = (i as f32 / 28.0) * std::f32::consts::TAU;
        let (sin, cos) = t.sin_cos();
        let x = 16.0 * sin.powi(3);
        let y = 13.0 * cos - 5.0 * cos.powi(2) - 2.0 * cos.powi(3) - cos.powi(4);
        pts.push(pos2(c.x + x * s / 16.0, c.y - y * s / 16.0 + s * 0.15));
    }
    pts
}

fn draw_heart(painter: &egui::Painter, rect: Rect, color: Color32, filled: bool) {
    let c = rect.center();
    let s = (rect.width().min(18.0) * 0.5).max(5.0);
    let pts = heart_points(c, s);
    if filled {
        painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        painter.add(egui::Shape::closed_line(pts, icon_stroke(color, 1.8)));
    }
}

fn draw_external(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let st = Stroke::new(1.6, color);
    painter.line_segment([pos2(c.x - 7.0, c.y - 1.0), pos2(c.x - 7.0, c.y + 7.0)], st);
    painter.line_segment([pos2(c.x - 7.0, c.y + 7.0), pos2(c.x + 2.0, c.y + 7.0)], st);
    painter.line_segment([pos2(c.x + 7.0, c.y + 3.0), pos2(c.x + 7.0, c.y + 7.0)], st);
    painter.line_segment([pos2(c.x - 1.0, c.y + 2.0), pos2(c.x + 7.0, c.y - 7.0)], st);
    painter.line_segment([pos2(c.x + 2.0, c.y - 7.0), pos2(c.x + 7.0, c.y - 7.0)], st);
    painter.line_segment([pos2(c.x + 7.0, c.y - 7.0), pos2(c.x + 7.0, c.y - 2.0)], st);
}

fn draw_calendar(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.4, color);
    let icon_r = Rect::from_center_size(rect.center(), vec2(13.0, 12.0));
    painter.rect_stroke(icon_r, r(2.0), st, StrokeKind::Inside);
    painter.line_segment([pos2(icon_r.min.x, icon_r.min.y + 4.0), pos2(icon_r.max.x, icon_r.min.y + 4.0)], st);
    painter.line_segment([pos2(icon_r.min.x + 3.5, icon_r.min.y - 1.5), pos2(icon_r.min.x + 3.5, icon_r.min.y + 2.5)], st);
    painter.line_segment([pos2(icon_r.max.x - 3.5, icon_r.min.y - 1.5), pos2(icon_r.max.x - 3.5, icon_r.min.y + 2.5)], st);
}

fn draw_clock(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.4, color);
    let c = rect.center();
    painter.circle_stroke(c, 6.5, st);
    painter.line_segment([c, pos2(c.x, c.y - 4.0)], st);
    painter.line_segment([c, pos2(c.x + 3.0, c.y + 1.0)], st);
}

fn draw_monitor(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.4, color);
    let icon_r = Rect::from_center_size(rect.center() + vec2(0.0, -1.0), vec2(15.0, 10.0));
    painter.rect_stroke(icon_r, r(2.0), st, StrokeKind::Inside);
    painter.line_segment([pos2(icon_r.center().x, icon_r.max.y), pos2(icon_r.center().x, icon_r.max.y + 3.0)], st);
    painter.line_segment([pos2(icon_r.min.x + 3.0, icon_r.max.y + 3.0), pos2(icon_r.max.x - 3.0, icon_r.max.y + 3.0)], st);
}

fn draw_display(painter: &egui::Painter, rect: Rect, color: Color32) {
    // Reference uses a small monitor/display glyph for resolution.
    draw_monitor(painter, rect, color);
}

fn draw_video(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.4, color);
    let c = rect.center();
    let icon_r = Rect::from_center_size(c + vec2(-1.5, 0.0), vec2(11.0, 9.0));
    painter.rect_stroke(icon_r, r(2.0), st, StrokeKind::Inside);
    let tip = pos2(icon_r.max.x + 5.5, c.y);
    painter.line_segment([pos2(icon_r.max.x, icon_r.min.y + 1.0), tip], st);
    painter.line_segment([tip, pos2(icon_r.max.x, icon_r.max.y - 1.0)], st);
}

fn draw_speaker(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.4, color);
    let c = rect.center();
    let pts = vec![
        pos2(c.x - 6.0, c.y - 2.0),
        pos2(c.x - 3.0, c.y - 2.0),
        pos2(c.x + 2.0, c.y - 6.5),
        pos2(c.x + 2.0, c.y + 6.5),
        pos2(c.x - 3.0, c.y + 2.0),
        pos2(c.x - 6.0, c.y + 2.0),
    ];
    painter.add(egui::Shape::closed_line(pts, st));
    painter.line_segment([pos2(c.x + 4.5, c.y - 3.5), pos2(c.x + 7.0, c.y - 6.0)], st);
    painter.line_segment([pos2(c.x + 4.5, c.y + 3.5), pos2(c.x + 7.0, c.y + 6.0)], st);
}

fn draw_file(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.4, color);
    let icon_r = Rect::from_center_size(rect.center(), vec2(10.0, 13.0));
    painter.rect_stroke(icon_r, r(1.5), st, StrokeKind::Inside);
}

/// Small 14-15px outlined icon used in the expanded metadata lines.
fn detail_icon(painter: &egui::Painter, center: egui::Pos2, kind: &str, color: Color32) {
    let rect = Rect::from_center_size(center, vec2(15.0, 15.0));
    match kind {
        "calendar" => draw_calendar(painter, rect, color),
        "clock" => draw_clock(painter, rect, color),
        "monitor" => draw_monitor(painter, rect, color),
        "display" => draw_display(painter, rect, color),
        "video" => draw_video(painter, rect, color),
        "speaker" => draw_speaker(painter, rect, color),
        "file" => draw_file(painter, rect, color),
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Shared button painters
// ---------------------------------------------------------------------------

/// Bordered icon button used by the *expanded panel* actions (spec §15).
/// Not used for the collapsed overflow/chevron (those are borderless, §11).
fn icon_btn(
    ui: &mut Ui,
    rect: Rect,
    tooltip: &str,
    active: bool,
    draw: impl FnOnce(&egui::Painter, Rect),
) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let p = ui.painter();
    let bg = if active {
        // Restrained deep-red active surface (not full-saturation red).
        Color32::from_rgb(0xA5, 0x1C, 0x30)
    } else if resp.is_pointer_button_down_on() {
        Color32::from_rgb(0x18, 0x18, 0x1A)
    } else if resp.hovered() {
        HOVER
    } else {
        PILL_BG
    };
    p.rect_filled(rect, r(8.0), bg);
    p.rect_stroke(rect, r(8.0), Stroke::new(1.0, if active { Color32::from_rgb(0xA5, 0x1C, 0x30) } else { PILL_BORDER }), StrokeKind::Inside);
    draw(p, rect);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !tooltip.is_empty() {
        resp.clone().on_hover_text(tooltip);
    }
    resp
}

/// Borderless icon-only control (collapsed-row overflow / chevron, spec §11).
/// Transparent at rest; subtle dark fill with radius on hover/press only.
fn ghost_btn(
    ui: &mut Ui,
    rect: Rect,
    tooltip: &str,
    draw: impl FnOnce(&egui::Painter, Rect),
) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let p = ui.painter();
    if resp.hovered() || resp.is_pointer_button_down_on() {
        let bg = if resp.is_pointer_button_down_on() {
            Color32::from_rgb(0x2A, 0x2A, 0x2E)
        } else {
            Color32::from_rgb(0x24, 0x24, 0x27)
        };
        p.rect_filled(rect, r(6.0), bg);
    }
    draw(p, rect);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !tooltip.is_empty() {
        resp.clone().on_hover_text(tooltip);
    }
    resp
}


// ---------------------------------------------------------------------------
// Phase 4 rounded-gradient painters (P0 fix).
//
// Root cause of the triangular corner artifacts: the old code filled each
// control with a SQUARE-cornered 2-triangle epaint::Mesh clipped only by an
// axis-aligned rect clip (egui has no rounded clip). The mesh corners
// painted outside the rounded boundary, and its diagonal split showed as a
// triangle seam. A solid rounded fill underneath masked only part of it.
//
// Fix: paint the gradient as strips whose ends are inset by the exact
// corner-arc amount (circle equation), so no vertex ever leaves the rounded
// path; finish with a rect clip and the antialiased border stroke. The
// bottom colour is the native rounded fill itself — no rectangular layer.
// ---------------------------------------------------------------------------

fn corner_inset(p: f32, lo: f32, hi: f32, rad: f32) -> f32 {
    if rad <= 0.0 { return 0.0; }
    let d = (p - lo).min(hi - p);
    if d >= rad { 0.0 } else {
        let t = (d / rad).clamp(0.0, 1.0);
        rad * (1.0 - (1.0 - (1.0 - t) * (1.0 - t)).sqrt())
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()), mix(a.a(), b.a()))
}

/// Vertical gradient strictly inside a rounded rectangle.
pub fn paint_rounded_v_gradient(painter: &egui::Painter, rect: Rect, radius: CornerRadius, top: Color32, bottom: Color32) {
    painter.rect_filled(rect, radius, bottom);
    if top == bottom || rect.height() <= 1.0 { return; }
    let rad = radius.nw as f32;
    let clip = painter.clip_rect().intersect(rect);
    let strips = 10usize;
    for i in 0..strips {
        let t0 = i as f32 / strips as f32;
        let t1 = (i + 1) as f32 / strips as f32;
        let y0 = rect.min.y + rect.height() * t0;
        let y1 = rect.min.y + rect.height() * t1;
        let in0 = corner_inset(y0, rect.min.y, rect.max.y, rad);
        let in1 = corner_inset(y1, rect.min.y, rect.max.y, rad);
        let mut mesh = egui::epaint::Mesh::default();
        for (pos, color) in [
            (pos2(rect.min.x + in0, y0), lerp_color(top, bottom, t0)),
            (pos2(rect.max.x - in0, y0), lerp_color(top, bottom, t0)),
            (pos2(rect.max.x - in1, y1), lerp_color(top, bottom, t1)),
            (pos2(rect.min.x + in1, y1), lerp_color(top, bottom, t1)),
        ] {
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.with_clip_rect(clip).add(egui::Shape::mesh(mesh));
    }
}

/// Left-to-right gradient strictly inside a rounded rectangle.
pub fn paint_rounded_h_gradient(painter: &egui::Painter, rect: Rect, radius: CornerRadius, left: Color32, right: Color32) {
    painter.rect_filled(rect, radius, right);
    if left == right || rect.width() <= 1.0 { return; }
    let rad = radius.nw as f32;
    let clip = painter.clip_rect().intersect(rect);
    let strips = 12usize;
    for i in 0..strips {
        let t0 = i as f32 / strips as f32;
        let t1 = (i + 1) as f32 / strips as f32;
        let x0 = rect.min.x + rect.width() * t0;
        let x1 = rect.min.x + rect.width() * t1;
        let in0 = corner_inset(x0, rect.min.x, rect.max.x, rad);
        let in1 = corner_inset(x1, rect.min.x, rect.max.x, rad);
        let mut mesh = egui::epaint::Mesh::default();
        for (pos, color) in [
            (pos2(x0, rect.min.y + in0), lerp_color(left, right, t0)),
            (pos2(x0, rect.max.y - in0), lerp_color(left, right, t0)),
            (pos2(x1, rect.max.y - in1), lerp_color(left, right, t1)),
            (pos2(x1, rect.min.y + in1), lerp_color(left, right, t1)),
        ] {
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.with_clip_rect(clip).add(egui::Shape::mesh(mesh));
    }
}

/// Compact deep-red playback button. The vertical gradient is painted
/// INSIDE the rounded path (Phase 4 P0 fix — no square mesh corners).
fn resume_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    s: f32,
) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let rad = r(8.0 * s);
    let pressed = resp.is_pointer_button_down_on();
    let (top, bot) = if pressed {
        (RESUME_HOVER, RESUME_PRESSED)
    } else if resp.hovered() {
        (Color32::from_rgb(0xD8, 0x2D, 0x42), RESUME_HOVER)
    } else {
        (RESUME_HOVER, RESUME_BG)
    };
    let painter = ui.painter();
    paint_rounded_v_gradient(painter, rect, rad, top, bot);
    painter.rect_stroke(rect, rad, Stroke::new(1.0, Color32::from_rgb(0x8E, 0x17, 0x26)), StrokeKind::Inside);

    let icon_rect = Rect::from_min_size(
        pos2(rect.min.x + 13.0 * s, rect.center().y - 8.0 * s),
        vec2(16.0 * s, 16.0 * s),
    );
    draw_play(painter, icon_rect, Color32::WHITE);
    painter.text(
        pos2(rect.min.x + 34.0 * s, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_med(12.5 * s),
        Color32::WHITE,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Red progress track + percentage label as one compact group (spec §9).
/// Kept in sync with the inline progress painting in `render_history_row`;
/// retained as the single source for track geometry if rows are refactored.
#[allow(dead_code)]
fn paint_progress(
    _ui: &mut Ui,
    painter: &egui::Painter,
    bar_rect: Rect,
    progress: f32,
    s: f32,
) {
    let rad = r(PROGRESS_H * s * 0.5);
    painter.rect_filled(bar_rect, rad, TRACK);
    let p = progress.clamp(0.0, 1.0);
    if p > 0.0 {
        // No artificial minimum segment: 0% shows no red at all.
        let fw = bar_rect.width() * p;
        painter.rect_filled(Rect::from_min_size(bar_rect.min, vec2(fw, bar_rect.height())), rad, PROGRESS);
    }
    let pct_font = font_reg(12.0 * s);
    let txt = format!("{}%", (p * 100.0).round() as u32);
    painter.text(
        pos2(bar_rect.max.x + 12.0 * s, bar_rect.center().y),
        Align2::LEFT_CENTER,
        txt,
        pct_font,
        MUTED,
    );
}

// ---------------------------------------------------------------------------
// Row outcome
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum RowOutcome {
    None,
    Resume { path: PathBuf, start_secs: f64 },
    RemoveSession { session_id: String, title: String },
    OpenFolder { file_path: PathBuf, folder_str: String },
    ToggleExpand,
    ToggleFavourite(String),
    OpenDetails(String),
    ToggleBookmark(String),
    MarkTrakt(crate::history::trakt::TraktMarkPayload),
}

pub fn measure_row_height(scale: f32) -> f32 {
    ROW_H * scale
}

pub fn measure_expanded_height(scale: f32) -> f32 {
    EXPANDED_H * scale
}

pub fn measure_expanded_header_height(scale: f32) -> f32 {
    EXPANDED_HEADER_H * scale
}

/// Header + detail render as ONE outer container when expanded (Phase 4):
/// the flat list allocates them adjacently with no gap and no inner
/// bottom/top rounding — see `render_history_row` / `render_expanded_panel`.
pub const EXPANDED_TOTAL_H: f32 = EXPANDED_HEADER_H + EXPANDED_H;

/// Row height grows at compact widths where the progress/playback controls
/// move to a secondary line (caller passes the measured row width).
pub fn measure_row_height_for_width(width: f32, scale: f32) -> f32 {
    if width < 620.0 * scale {
        ROW_H * scale + 34.0 * scale
    } else {
        ROW_H * scale
    }
}

fn kind_label(item: &HistoryItem) -> &'static str {
    match item.kind {
        crate::history::data::MediaKind::Show => "Show",
        crate::history::data::MediaKind::Movie => "Movie",
        crate::history::data::MediaKind::Video => "Video",
    }
}

// ---------------------------------------------------------------------------
// Collapsed / expanded-header row (spec §4–§11)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn render_history_row(
    ui: &mut Ui,
    textures: &mut LruTextureCache,
    row_rect: Rect,
    item: &HistoryItem,
    trakt_connected: bool,
    _show_progress_col: bool,
    _show_trakt_label: bool,
    is_favourite: bool,
    has_bookmark: bool,
    expanded: bool,
    scale: f32,
) -> RowOutcome {
    let mut outcome = RowOutcome::None;
    let s = scale;
    let hovered = ui.rect_contains_pointer(row_rect);
    let painter = ui.painter().clone();

    // --- card surface ---
    // Expanded header shares an outer container with its detail panel:
    // keep top corners rounded, use square bottom corners (panel owns them),
    // and skip the bottom border (panel draws its own) — one unified card.
    if expanded {
        let rad = CornerRadius { nw: (ROW_RADIUS * s) as u8, ne: (ROW_RADIUS * s) as u8, sw: 0, se: 0 };
        painter.rect_filled(row_rect, rad, ROW_BG_EXPANDED);
        painter.rect_stroke(
            Rect::from_min_max(row_rect.min, pos2(row_rect.max.x, row_rect.max.y - 1.0)),
            rad,
            Stroke::new(1.0, BORDER),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_filled(row_rect, r(ROW_RADIUS * s), if hovered { ROW_BG_EXPANDED } else { ROW_BG });
        painter.rect_stroke(row_rect, r(ROW_RADIUS * s), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    }

    // --- fixed geometry (right-aligned regions, spec §4) ---
    let pad_x = 10.0 * s;
    let resume_wpx = RESUME_W * s;
    let resume_hpx = RESUME_H * s;
    let gap_btn = 4.0 * s;
    let chev_hit = CHEVRON_HIT * s;
    let dots_hit = OVERFLOW_HIT * s;
    let chev_rect = Rect::from_min_size(
        pos2(row_rect.max.x - pad_x - chev_hit, row_rect.center().y - chev_hit * 0.5),
        vec2(chev_hit, chev_hit),
    );
    let dots_rect = Rect::from_min_size(
        pos2(chev_rect.min.x - gap_btn - dots_hit, row_rect.center().y - dots_hit * 0.5),
        vec2(dots_hit, dots_hit),
    );
    let play_rect = Rect::from_min_size(
        pos2(dots_rect.min.x - 6.0 * s - resume_wpx, row_rect.center().y - resume_hpx * 0.5),
        vec2(resume_wpx, resume_hpx),
    );
    let pct_font = font_reg(12.0 * s);
    let pct_text = format!("{}%", pct(item));
    // progress group: [bar 140][12][pct right-aligned in 40px slot]
    let pct_slot_w = 40.0 * s;
    let prog_wpx = PROGRESS_W * s;
    let prog_right = play_rect.min.x - 16.0 * s;
    let pct_x = prog_right - pct_slot_w;
    let bar_w = prog_wpx.min((prog_right - pct_slot_w - 12.0 * s - row_rect.min.x - 60.0 * s).max(40.0 * s));
    let bar_right = pct_x - 12.0 * s;
    let bar_x = (bar_right - bar_w).max(row_rect.min.x + 60.0 * s);

    // --- thumbnail (spec §5) ---
    let (tw, th) = if expanded {
        (THUMB_W_EXPANDED * s, THUMB_H_EXPANDED * s)
    } else {
        (THUMB_W * s, THUMB_H * s)
    };
    let thumb_rect = Rect::from_min_size(
        pos2(row_rect.min.x + pad_x, row_rect.center().y - th * 0.5),
        vec2(tw, th),
    );
    paint_thumb(ui, textures, thumb_rect, item, r(THUMB_RADIUS * s));

    // --- text column (title / episode+rating / status pill) ---
    let text_x = thumb_rect.max.x + 12.0 * s;
    let text_right = (bar_x - 16.0 * s).max(text_x + 50.0 * s);

    // Title click toggles expansion (whole text block is the target).
    let text_block_h = if expanded { 78.0 * s } else { 55.0 * s };
    let hit_rect = Rect::from_min_max(
        pos2(text_x, row_rect.center().y - text_block_h * 0.5),
        pos2(text_right, row_rect.center().y + text_block_h * 0.5),
    );
    let title_hit = ui.interact(hit_rect, ui.id().with("history_expand_title"), Sense::click())
        .on_hover_text(if expanded { "Collapse details" } else { "Show playback details" });
    if title_hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if title_hit.clicked() {
        outcome = RowOutcome::ToggleExpand;
    }

    let cy = row_rect.center().y;
    let title_font = font_semi(if expanded { 16.0 * s } else { 14.5 * s });
    let meta_font = font_reg(12.0 * s);
    let rating_str = item.rating.filter(|v| *v > 0.0).map(|v| format!("{v:.1}"));

    // Line 1 — title (vertically positioned per expanded/collapsed).
    // Taller (112px) rows re-centre the 3-line hierarchy.
    let base_off = if row_rect.height() > ROW_H * s + 20.0 * s { 6.0 * s } else { 0.0 * s };
    let title_y = (if expanded { cy - 24.0 * s } else { cy - 16.0 * s }) + base_off;
    let title_disp_full = item.title.clone();
    let title_disp = ellipsize(ui, &title_disp_full, title_font.clone(), (text_right - text_x).max(40.0));
    let title_resp = painter.text(pos2(text_x, title_y), Align2::LEFT_CENTER, title_disp.clone(), title_font.clone(), TEXT);
    if title_disp != title_disp_full {
        hover_text(ui, title_resp, title_disp_full.clone());
    }

    // Line 2 — episode/movie metadata + inline rating (spec §6/§8)
    let meta_y = (if expanded { cy - 2.0 * s } else { cy + 3.0 * s }) + base_off;
    let meta_num = match (item.season_number, item.episode_number) {
        (Some(sn), Some(en)) => Some(format!("S{sn:02}E{en:02}")),
        _ => None,
    };
    let meta_text = match item.episode.as_deref() {
        Some(ep) if !ep.is_empty() => {
            let ep_name = match (item.season_number, item.episode_number) {
                (Some(_), Some(en)) => format!("Episode {en}"),
                _ => ep.to_string(),
            };
            format!("{ep} \u{00B7} {ep_name}")
        }
        _ => {
            let base = match meta_num {
                Some(n) => n,
                None => format!("{} \u{00B7} {}", kind_label(item), format_duration_short(item.duration_secs)),
            };
            base
        }
    };
    let _ = meta_num;
    let rating_w = rating_str.as_ref().map(|rs| text_w(ui, rs, font_med(12.0 * s)) + 8.0 * s + 12.0 * s + 6.0 * s).unwrap_or(0.0);
    let meta_disp = ellipsize(ui, &meta_text, meta_font.clone(), (text_right - text_x - rating_w).max(40.0));
    let meta_rect = painter.text(pos2(text_x, meta_y), Align2::LEFT_CENTER, meta_disp, meta_font, MUTED);
    if let Some(rs) = &rating_str {
        let star_c = pos2(meta_rect.max.x + 12.0 * s, meta_y);
        draw_star(&painter, star_c, 6.0 * s, ACCENT);
        painter.text(
            pos2(star_c.x + 6.0 * s + 4.0 * s, meta_y),
            Align2::LEFT_CENTER,
            rs.clone(),
            font_med(12.0 * s),
            ACCENT,
        );
    }

    // Line 3 — watch status / resume position / remaining / sessions (§7).
    // Compact secondary-line layout (row_h taller): pills sit lower.
    let compact_line = row_rect.height() > ROW_H * s + 20.0 * s;
    let pill_y = if compact_line {
        cy + 34.0 * s
    } else if expanded {
        cy + 22.0 * s
    } else {
        cy + 20.0 * s
    };
    let pill_font = font_reg(11.5 * s);
    let mut pills: Vec<String> = Vec::new();
    if is_completed(item) {
        pills.push("Completed".to_string());
    } else if item.duration_secs > 0 {
        if item.watched_secs > 0 {
            pills.push(format!("Watched {} of {}", format_duration_short(item.watched_secs), format_duration_short(item.duration_secs)));
        }
    }
    // Watch-status line: resume position + remaining time are part of the
    // hierarchy (line 3) for every row — previously only when expanded.
    if !is_completed(item) && item.duration_secs > 0 && item.paused_at_secs > 0 {
        pills.push(format!("Paused at {}", format_duration_short(item.paused_at_secs)));
    }
    if !is_completed(item) && item.duration_secs > 0 {
        let rem = item.duration_secs.saturating_sub(item.paused_at_secs);
        if rem > 0 && item.paused_at_secs > 0 {
            pills.push(format!("{} remaining", format_duration_short(rem)));
        }
    }
    // sessions tag after the watch-status pills
    if item.plays > 1 {
        pills.push(format!("{} sessions", item.plays));
    }
    // De-duplicate identical pills (e.g. paused == remaining edge cases)
    pills.dedup();
    let pill_h = PILL_H * s;
    let mut px = text_x;
    for pill in &pills {
        let w = text_w(ui, pill, pill_font.clone()) + 16.0 * s;
        if px + w > text_right {
            break;
        }
        let pill_rect = Rect::from_min_size(pos2(px, pill_y - pill_h * 0.5), vec2(w, pill_h));
        painter.rect_filled(pill_rect, r(pill_h * 0.5), PILL_BG);
        painter.rect_stroke(pill_rect, r(pill_h * 0.5), Stroke::new(1.0, PILL_BORDER), StrokeKind::Inside);
        painter.text(pill_rect.center(), Align2::CENTER_CENTER, pill.clone(), pill_font.clone(), MUTED);
        px += w + 6.0 * s;
    }

    // --- progress (spec §9) ---
    // Comfortable widths: centred with the playback controls. Compact
    // widths (secondary line): full-width track under the text block.
    let bar_h = PROGRESS_H * s;
    let (bar_rect, pct_pos) = if compact_line {
        let bx = text_x;
        let bw = (row_rect.max.x - pad_x - 170.0 * s).max(120.0 * s).min(row_rect.width() - 24.0 * s);
        let by = row_rect.max.y - 34.0 * s;
        (
            Rect::from_min_size(pos2(bx, by), vec2(bw, bar_h)),
            pos2(bx + bw + 10.0 * s, by + bar_h * 0.5),
        )
    } else {
        (
            Rect::from_min_size(pos2(bar_x, cy - bar_h * 0.5), vec2(bar_w, bar_h)),
            pos2(pct_x + pct_slot_w, cy),
        )
    };
    painter.rect_filled(bar_rect, r(bar_h * 0.5), TRACK);
    let prog = item.progress.clamp(0.0, 1.0);
    if prog > 0.0 {
        let fw = bar_rect.width() * prog;
        painter.rect_filled(Rect::from_min_size(bar_rect.min, vec2(fw, bar_h)), r(bar_h * 0.5), PROGRESS);
    }
    // percentage label (right-aligned in its slot on wide rows; after the
    // track on the compact secondary line)
    if compact_line {
        painter.text(pct_pos, Align2::LEFT_CENTER, pct_text, pct_font, MUTED);
    } else {
        painter.text(pct_pos, Align2::RIGHT_CENTER, pct_text, pct_font, MUTED);
    }

    // --- resume / replay (spec §10) ---
    let play_resp = resume_button(ui, play_rect, play_label(item), s);
    if play_resp.clicked() && !item.file_path.as_os_str().is_empty() {
        outcome = RowOutcome::Resume { path: item.file_path.clone(), start_secs: resume_start(item) };
    }

    // --- overflow (spec §11): borderless, must not trigger expansion ---
    let dots_resp = ghost_btn(ui, dots_rect, "More actions", |p, rect| {
        draw_dots_vertical(p, rect.center(), TEXT);
    });
    egui::Popup::menu(&dots_resp).show(|menu| {
        menu.set_min_width(195.0);
        if !item.file_path.as_os_str().is_empty() && menu.button("Resume playback").clicked() {
            outcome = RowOutcome::Resume { path: item.file_path.clone(), start_secs: resume_start(item) };
            menu.close();
        }
        if !item.fingerprint.is_empty() && menu.button("Open details").clicked() {
            outcome = RowOutcome::OpenDetails(item.fingerprint.clone());
            menu.close();
        }
        if !item.fingerprint.is_empty() && menu.button(if is_favourite { "Remove from favourites" } else { "Add to favourites" }).clicked() {
            outcome = RowOutcome::ToggleFavourite(item.fingerprint.clone());
            menu.close();
        }
        if !item.fingerprint.is_empty() && menu.button(if has_bookmark { "Remove bookmark" } else { "Bookmark" }).clicked() {
            outcome = RowOutcome::ToggleBookmark(item.fingerprint.clone());
            menu.close();
        }
        if !item.file_path.as_os_str().is_empty() && menu.button("Open file location").clicked() {
            outcome = RowOutcome::OpenFolder { file_path: item.file_path.clone(), folder_str: item.parent_folder_str.clone() };
            menu.close();
        }
        if trakt_connected && menu.button("Mark watched on Trakt").clicked() {
            outcome = RowOutcome::MarkTrakt(crate::history::trakt::TraktMarkPayload {
                fingerprint: item.fingerprint.clone(),
                title: item.title.clone(),
                season_number: item.season_number,
                episode_number: item.episode_number,
                imdb_id: item.imdb_id.clone(),
                tmdb_id: item.tmdb_id,
            });
            menu.close();
        }
        menu.separator();
        if menu.button(if item.plays > 1 { "Remove latest session" } else { "Remove from history" }).clicked() {
            outcome = RowOutcome::RemoveSession { session_id: item.session_id.clone(), title: item.title.clone() };
            menu.close();
        }
    });

    // --- expand / collapse chevron (spec §11) ---
    let chev_resp = ghost_btn(ui, chev_rect, if expanded { "Collapse details" } else { "Expand details" }, |p, rect| {
        draw_chevron(p, rect, TEXT, expanded);
    });
    if chev_resp.clicked() {
        outcome = RowOutcome::ToggleExpand;
    }

    outcome
}

// ---------------------------------------------------------------------------
// Expanded detail panel (spec §12–§15)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn render_expanded_panel(
    ui: &mut Ui,
    textures: &mut LruTextureCache,
    rect: Rect,
    item: &HistoryItem,
    is_favourite: bool,
    has_bookmark: bool,
    trakt_connected: bool,
    scale: f32,
) -> RowOutcome {
    let mut outcome = RowOutcome::None;
    let s = scale;
    let painter = ui.painter().clone();

    // Unified outer container (Phase 4): square top corners (header above
    // owns the rounding), rounded bottom corners, subtle internal separator
    // at the top edge instead of a second floating card.
    let rad = CornerRadius { nw: 0, ne: 0, sw: (ROW_RADIUS * s) as u8, se: (ROW_RADIUS * s) as u8 };
    painter.rect_filled(rect, rad, PANEL_BG);
    painter.rect_stroke(
        Rect::from_min_max(pos2(rect.min.x, rect.min.y + 1.0), rect.max),
        rad,
        Stroke::new(1.0, PANEL_BORDER),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [pos2(rect.min.x + 12.0 * s, rect.min.y + 0.5), pos2(rect.max.x - 12.0 * s, rect.min.y + 0.5)],
        Stroke::new(1.0, PANEL_BORDER),
    );

    // --- three-column layout (spec §12) ---
    let pad = 16.0 * s;
    let thumb_w = DETAIL_THUMB_W * s;
    let thumb_h = DETAIL_THUMB_H * s;
    let action_w = 180.0 * s;
    let action_x = rect.max.x - pad - action_w;
    let thumb_rect = Rect::from_min_size(
        pos2(rect.min.x + pad, rect.center().y - thumb_h * 0.5),
        vec2(thumb_w, thumb_h),
    );
    let info_x = thumb_rect.max.x + 16.0 * s;
    let info_right = action_x - 14.0 * s;
    let info_w = (info_right - info_x).max(60.0);

    // subtle vertical divider before the action region
    painter.vline(action_x - 8.0 * s, (rect.min.y + pad)..=(rect.max.y - pad), Stroke::new(1.0, PANEL_BORDER));

    // --- thumbnail + centred play overlay (spec §13) ---
    // Missing-artwork fallback: dark surface + media icon (no bright rect).
    if item.backdrop_path.is_none() && item.poster_path.is_none() && item.thumbnail_path.is_none() {
        painter.rect_filled(thumb_rect, r(THUMB_RADIUS * s), THUMB_PLACEHOLDER);
        painter.rect_stroke(thumb_rect, r(THUMB_RADIUS * s), Stroke::new(1.0, PANEL_BORDER), StrokeKind::Inside);
        draw_video(&painter, thumb_rect, MUTED_DETAIL);
    } else {
        paint_thumb(ui, textures, thumb_rect, item, r(THUMB_RADIUS * s));
    }
    let overlay_r = 20.0 * s;
    let oc = thumb_rect.center();
    let overlay = Rect::from_center_size(oc, vec2(overlay_r * 2.0, overlay_r * 2.0));
    let oresp = ui.allocate_rect(overlay, Sense::click());
    let o_hover = oresp.hovered();
    painter.circle_filled(oc, overlay_r, if o_hover { Color32::from_black_alpha(190) } else { Color32::from_black_alpha(120) });
    painter.circle_stroke(oc, overlay_r, Stroke::new(1.8 * s, Color32::from_rgb(0xD5, 0xD5, 0xD5)));
    draw_play(&painter, overlay, Color32::WHITE);
    if o_hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let _ = oresp.clone().on_hover_text("Resume playback");
    if oresp.clicked() && !item.file_path.as_os_str().is_empty() {
        outcome = RowOutcome::Resume { path: item.file_path.clone(), start_secs: resume_start(item) };
    }

    // --- media information (spec §14) ---
    let title_font = font_semi(16.5 * s);
    let desc_font = font_reg(12.5 * s);
    let meta_font = font_reg(11.5 * s);
    let icon_col = MUTED_DETAIL;

    let head = match (item.season_number, item.episode_number) {
        (Some(sn), Some(en)) => format!("{} \u{2014} S{sn:02}E{en:02}", item.title),
        _ => item.title.clone(),
    };
    let head_disp = ellipsize(ui, &head, title_font.clone(), info_w);
    let head_y = rect.min.y + pad + 8.0 * s;
    let head_resp = painter.text(pos2(info_x, head_y), Align2::LEFT_CENTER, head_disp.clone(), title_font, TEXT);
    if head_disp != head {
        hover_text(ui, head_resp, head.clone());
    }

    // description: overview first, then episode overview, up to three
    // readable lines (panel height now accommodates them; full text on hover)
    let desc_raw = if !item.overview.trim().is_empty() {
        item.overview.trim().to_string()
    } else if let Some(et) = item.episode_title.as_deref().filter(|t| !t.trim().is_empty()) {
        et.trim().to_string()
    } else {
        String::new()
    };
    let desc_y0 = head_y + 22.0 * s;
    if !desc_raw.is_empty() {
        // Up to three lines; consume characters line-by-line so wrapping is
        // honest (never fabricates, truncates with full text on hover).
        let mut rest_owned = desc_raw.clone();
        let mut line_y = desc_y0;
        for line_idx in 0..3 {
            if rest_owned.trim().is_empty() {
                break;
            }
            let l = ellipsize(ui, &rest_owned, desc_font.clone(), info_w);
            let consumed = l.trim_end_matches('\u{2026}').chars().count();
            let lr = painter.text(pos2(info_x, line_y), Align2::LEFT_CENTER, l.clone(), desc_font.clone(), MUTED_DETAIL);
            if l.ends_with('\u{2026}') {
                if line_idx == 2 {
                    hover_text(ui, lr, desc_raw.clone());
                }
                rest_owned = rest_owned.chars().skip(consumed).collect::<String>().trim_start().to_string();
            } else {
                break;
            }
            line_y += 17.0 * s;
        }
    }

    // metadata line 1: date · watched · device
    let date_str = item.last_watched.format("%d %b %Y, %I:%M %p").to_string();
    let watched_str = format!("{} watched", format_duration_short(item.watched_secs));
    let mut segments1: Vec<(&str, String)> = vec![
        ("calendar", date_str),
        ("clock", watched_str),
    ];
    segments1.push(("monitor", "This PC".to_string()));

    // metadata line 2: resolution · video codec · audio · path
    let res_str = resolution_label(item.width, item.height);
    let mut segments2: Vec<(&str, String)> = Vec::new();
    if let Some(r) = res_str {
        segments2.push(("display", r));
    }
    if let Some(vc) = item.video_codec.as_deref().filter(|c| !c.trim().is_empty()) {
        segments2.push(("video", clean_codec(vc)));
    }
    let audio_str = audio_label(item);
    if let Some(a) = audio_str {
        segments2.push(("speaker", a));
    }
    let path_str = item.file_path.to_string_lossy().to_string();

    let line1_y = rect.min.y + 122.0 * s;
    let line2_y = rect.min.y + 146.0 * s;
    paint_meta_line(ui, &painter, info_x, info_right, line1_y, &segments1, s);
    // line 1 extras (sessions) are not in the reference; keep duration honest.
    let _ = line1_y;

    // line 2 with truncating file path filling the remainder
    let mut lx = info_x;
    let mut first_seg = true;
    for (icon, text) in &segments2 {
        if !first_seg {
            lx += 18.0 * s;
        }
        first_seg = false;
        let tw = text_w(ui, text, meta_font.clone());
        if lx + 15.0 * s + 6.0 * s + tw > info_right {
            break;
        }
        detail_icon(&painter, pos2(lx + 7.5 * s, line2_y), icon, icon_col);
        painter.text(pos2(lx + 15.0 * s + 6.0 * s, line2_y), Align2::LEFT_CENTER, text.clone(), meta_font.clone(), MUTED_DETAIL);
        lx += 15.0 * s + 6.0 * s + tw;
    }
    if !path_str.is_empty() {
        if !first_seg {
            lx += 18.0 * s;
        }
        let icon_w = 15.0 * s + 6.0 * s;
        let avail = info_right - lx - icon_w;
        if avail > 40.0 * s {
            let disp = ellipsize(ui, &path_str, meta_font.clone(), avail);
            detail_icon(&painter, pos2(lx + 7.5 * s, line2_y), "file", icon_col);
            let presp = painter.text(pos2(lx + icon_w, line2_y), Align2::LEFT_CENTER, disp.clone(), meta_font, MUTED_DETAIL);
            if disp != path_str {
                hover_text(ui, presp, path_str.clone());
            }
        }
    }

    // --- action controls (spec §15) ---
    let btn_w = ACTION_BTN_W * s;
    let btn_h = ACTION_BTN_H * s;
    let gap = 8.0 * s;
    let row1_y = rect.min.y + pad;
    let row2_y = row1_y + btn_h + gap;
    let group_w = btn_w * 3.0 + gap * 2.0;
    let gx = rect.max.x - pad - group_w;

    let bm_rect = Rect::from_min_size(pos2(gx, row1_y), vec2(btn_w, btn_h));
    let br = icon_btn(ui, bm_rect, if has_bookmark { "Remove bookmark" } else { "Bookmark at paused position" }, has_bookmark, |p, rect| {
        draw_bookmark(p, rect, if has_bookmark { Color32::WHITE } else { TEXT }, has_bookmark);
    });
    if br.clicked() && !item.fingerprint.is_empty() {
        outcome = RowOutcome::ToggleBookmark(item.fingerprint.clone());
    }

    let heart_rect = Rect::from_min_size(pos2(gx + btn_w + gap, row1_y), vec2(btn_w, btn_h));
    let hr = icon_btn(ui, heart_rect, if is_favourite { "Remove from favourites" } else { "Add to favourites" }, is_favourite, |p, rect| {
        draw_heart(p, rect, if is_favourite { Color32::WHITE } else { TEXT }, is_favourite);
    });
    if hr.clicked() && !item.fingerprint.is_empty() {
        outcome = RowOutcome::ToggleFavourite(item.fingerprint.clone());
    }

    let ext_rect = Rect::from_min_size(pos2(gx + (btn_w + gap) * 2.0, row1_y), vec2(btn_w, btn_h));
    let er = icon_btn(ui, ext_rect, "Open media details", false, |p, rect| draw_external(p, rect, TEXT));
    if er.clicked() && !item.fingerprint.is_empty() {
        outcome = RowOutcome::OpenDetails(item.fingerprint.clone());
    }

    // Trakt button is rendered only when connected (never fabricated).
    if trakt_connected {
        let tw2 = TRAKT_BTN_W * s;
        let trect = Rect::from_min_size(pos2(rect.max.x - pad - tw2, row2_y), vec2(tw2, btn_h));
        let tresp = ui.allocate_rect(trect, Sense::click());
        let p = ui.painter();
        let bg = if tresp.is_pointer_button_down_on() {
            Color32::from_rgb(0x18, 0x18, 0x1A)
        } else if tresp.hovered() {
            HOVER
        } else {
            PILL_BG
        };
        p.rect_filled(trect, r(8.0 * s), bg);
        p.rect_stroke(trect, r(8.0 * s), Stroke::new(1.0, PILL_BORDER), StrokeKind::Inside);
        // Text-based Trakt action (no generic sync glyph): connected state
        // is shown by a small green dot; label says exactly what will happen.
        p.circle_filled(pos2(trect.min.x + 14.0 * s, trect.center().y), 3.0 * s, SUCCESS);
        let trakt_label = if item.trakt_watched { "On Trakt" } else { "Mark on Trakt" };
        p.text(pos2(trect.min.x + 24.0 * s, trect.center().y), Align2::LEFT_CENTER, trakt_label, font_med(12.5 * s), TEXT);
        if tresp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let _ = tresp.clone().on_hover_text(if item.trakt_watched {
            "Watch history is on Trakt"
        } else {
            "Mark watched on Trakt"
        });
        if tresp.clicked() {
            outcome = RowOutcome::MarkTrakt(crate::history::trakt::TraktMarkPayload {
                fingerprint: item.fingerprint.clone(),
                title: item.title.clone(),
                season_number: item.season_number,
                episode_number: item.episode_number,
                imdb_id: item.imdb_id.clone(),
                tmdb_id: item.tmdb_id,
            });
        }
    }

    outcome
}

/// Paint one metadata segment line: [icon] text [icon] text …
fn paint_meta_line(
    ui: &Ui,
    painter: &egui::Painter,
    x0: f32,
    right: f32,
    y: f32,
    segments: &[(&str, String)],
    s: f32,
) {
    let font = font_reg(11.5 * s);
    let mut lx = x0;
    let mut first = true;
    for (icon, text) in segments {
        if !first {
            lx += 18.0 * s;
        }
        first = false;
        let tw = text_w(ui, text, font.clone());
        if lx + 15.0 * s + 6.0 * s + tw > right {
            break;
        }
        detail_icon(painter, pos2(lx + 7.5 * s, y), icon, MUTED_DETAIL);
        painter.text(pos2(lx + 15.0 * s + 6.0 * s, y), Align2::LEFT_CENTER, text.clone(), font.clone(), MUTED_DETAIL);
        lx += 15.0 * s + 6.0 * s + tw;
    }
}

fn resolution_label(width: Option<u32>, height: Option<u32>) -> Option<String> {
    let (w, h) = (width?, height?);
    if w == 0 || h == 0 {
        return None;
    }
    let label = if h >= 2160 {
        "2160p"
    } else if h >= 1080 {
        "1080p"
    } else if h >= 720 {
        "720p"
    } else if h >= 540 {
        "540p"
    } else if w >= 3840 {
        "2160p"
    } else if w >= 1920 {
        "1080p"
    } else if w >= 1280 {
        "720p"
    } else {
        return None;
    };
    Some(label.to_string())
}

/// Normalise codec strings for display, e.g. `h264`/`avc` -> `H.264 (AVC)`.
fn clean_codec(raw: &str) -> String {
    let t = raw.trim();
    let lower = t.to_lowercase();
    match lower.as_str() {
        "h264" | "avc" | "h.264" => "H.264 (AVC)".to_string(),
        "h265" | "hevc" | "h.265" => "H.265 (HEVC)".to_string(),
        "av1" => "AV1".to_string(),
        "vp9" => "VP9".to_string(),
        "mpeg4" | "mp4v" => "MPEG-4".to_string(),
        "mpeg2" => "MPEG-2".to_string(),
        "wmv3" | "wmv" => "WMV".to_string(),
        _ => t.to_string(),
    }
}

/// Audio label: codec plus channel count when known (e.g. `AAC 2.0`).
/// Channel information is not stored per-item today, so only the codec
/// name is shown — never a fabricated channel layout.
fn audio_label(item: &HistoryItem) -> Option<String> {
    let raw = item.audio_codec.as_deref()?.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_lowercase().replace(' ', "");
    let known = match lower.as_str() {
        "aac" => Some("AAC"),
        "eac3" | "e-ac-3" | "eac-3" => Some("EAC3"),
        "ac3" => Some("AC3"),
        "dts" => Some("DTS"),
        "dtshd" | "dts-hd" => Some("DTS-HD"),
        "truehd" => Some("TrueHD"),
        "opus" => Some("Opus"),
        "mp3" => Some("MP3"),
        "flac" => Some("FLAC"),
        "pcm" => Some("PCM"),
        "vorbis" => Some("Vorbis"),
        _ => None,
    };
    match known {
        Some(k) => {
            // preserve original casing for unknown codecs
            if raw.eq_ignore_ascii_case(k) || raw.to_lowercase() == k.to_lowercase() {
                Some(k.to_string())
            } else {
                Some(raw.to_string())
            }
        }
        None => Some(raw.to_string()),
    }
}

use crate::history::data::{format_duration_short, HistoryItem};
use crate::texture_cache::LruTextureCache;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use std::path::PathBuf;

pub const BG: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0F);
pub const ROW_BG: Color32 = Color32::from_rgb(0x16, 0x16, 0x18);
pub const CARD: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
pub const HOVER: Color32 = Color32::from_rgb(0x24, 0x24, 0x27);
/// Elevated control surface: #202023
pub const ELEVATED_SURFACE: Color32 = Color32::from_rgb(0x20, 0x20, 0x23);
/// Row border: #27272B
pub const BORDER: Color32 = Color32::from_rgb(0x27, 0x27, 0x2B);
pub const TEXT: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF5);
/// Metadata text: #B0B0B5 (secondary) / #85858C (muted)
pub const SECONDARY_TEXT: Color32 = Color32::from_rgb(0xB0, 0xB0, 0xB5);
pub const MUTED: Color32 = Color32::from_rgb(0x85, 0x85, 0x8C);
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

pub const CONTROL: Color32 = Color32::from_rgb(0x17, 0x17, 0x19);
pub const SECONDARY: Color32 = Color32::from_rgb(0xBD, 0xBD, 0xBF);
pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0x30, 0x45);
pub const ACCENT_DEEP: Color32 = Color32::from_rgb(0xA7, 0x1D, 0x30);
pub const ACCENT_SURFACE: Color32 = Color32::from_rgb(0x30, 0x15, 0x19);

pub const ROW_H: f32 = 96.0;
pub const ROW_GAP: f32 = 8.0;
const PROGRESS_H: f32 = 4.0;

fn r(v: f32) -> CornerRadius {
    CornerRadius::same(v.round() as u8)
}

/// Attach a hover tooltip to an already-painted text rect (egui 0.37
/// `Painter::text` returns a `Rect`, which has no `on_hover_text`).
fn hover_text(ui: &Ui, rect: Rect, text: impl Into<String>) {
    let resp = ui.interact(
        rect,
        ui.scope_id()
            .with(("hist_tip", rect.min.x.to_bits(), rect.min.y.to_bits())),
        Sense::hover(),
    );
    let _ = resp.on_hover_text(text.into());
}

fn play_label(item: &HistoryItem) -> &'static str {
    if is_completed(item) {
        "Replay"
    } else if item.paused_at_secs == 0 {
        "Play"
    } else {
        "Resume"
    }
}

fn resume_start(item: &HistoryItem) -> f64 {
    if is_completed(item) {
        0.0
    } else {
        item.paused_at_secs as f64
    }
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
    ui.ctx()
        .fonts_mut(|f| f.layout_no_wrap(text.to_string(), font, TEXT).size().x)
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
        let mid = lo + (hi - lo).div_ceil(2);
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

/// Prefer the title artwork, falling back to the local frame.
pub(super) fn history_texture(
    ui: &Ui,
    textures: &mut LruTextureCache,
    key: &str,
    thumbnail: Option<&PathBuf>,
    artwork: Option<&PathBuf>,
) -> Option<egui::TextureHandle> {
    if let Some(path) = artwork {
        if let Some(art) = textures.get_or_request(ui.ctx(), &format!("{key}:art"), Some(path)) {
            return Some(art.clone());
        }
    }
    textures
        .get_or_request(ui.ctx(), &format!("history-thumb:{key}"), Some(thumbnail?))
        .cloned()
}

fn paint_thumb(
    ui: &mut Ui,
    state: &crate::shell_state::ShellState,
    textures: &mut LruTextureCache,
    rect: Rect,
    item: &HistoryItem,
    rad: CornerRadius,
) {
    let key = if item.fingerprint.is_empty() {
        format!("hist:{}", item.session_id)
    } else {
        item.fingerprint.clone()
    };
    let painter = ui.painter();
    if let Some(h) = history_texture(
        ui,
        textures,
        &key,
        item.thumbnail_path.as_ref(),
        item.backdrop_path.as_ref().or(item.poster_path.as_ref()),
    ) {
        crate::design_tokens::paint_cover_image(ui, &h, rect, rad);
        let info = crate::title_art::info(state, &item.fingerprint, item.series_key.as_deref());
        let logo = crate::title_art::logo(ui.ctx(), state, textures, info);
        crate::title_art::paint(painter, rect, Some(&h), logo.as_ref(), "", 0.);
    } else {
        painter.rect_filled(rect, rad, THUMB_PLACEHOLDER);
        crate::icons::paint_asset(
            painter,
            Rect::from_center_size(rect.center(), vec2(26., 26.)),
            "image",
            MUTED,
        );
    }
}

// ---------------------------------------------------------------------------
// Icon glyphs (hand-drawn, sized to the reference)
// ---------------------------------------------------------------------------

/// Consistent Lucide-style stroke weight (egui 0.37 Stroke is width+color).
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

fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    icon: &'static str,
    active: Option<Color32>,
    pending: bool,
) -> egui::Response {
    let resp = ui.allocate_rect(rect, if pending { Sense::hover() } else { Sense::click() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !pending, label));
    let p = ui.painter();
    let hover = resp.hovered() || resp.has_focus();
    let tint = active.unwrap_or(if hover { TEXT } else { SECONDARY });
    if hover { p.rect_filled(rect, crate::more::CONTROL_RADIUS, HOVER); }
    if resp.has_focus() {
        p.rect_stroke(rect, 8, Stroke::new(1., TEXT), StrokeKind::Inside);
    }
    let glyph = Rect::from_center_size(rect.center(), vec2(20., 20.));
    if pending {
        egui::Spinner::new().color(TEXT).paint_at(ui, glyph);
    } else if icon == "check" {
        if active.is_some() {
            p.circle_filled(rect.center(), 9., tint);
        } else {
            p.circle_stroke(rect.center(), 8.5, Stroke::new(1.5, tint));
        }
        crate::icons::paint_asset(p, glyph.shrink(3.), icon, if active.is_some() { BG } else { tint });
    } else {
        crate::icons::paint_asset(p, glyph, icon, tint);
    }
    resp.on_hover_text(label).on_hover_cursor(if pending {
        egui::CursorIcon::Wait
    } else {
        egui::CursorIcon::PointingHand
    })
}

fn corner_inset(p: f32, lo: f32, hi: f32, rad: f32) -> f32 {
    if rad <= 0.0 {
        return 0.0;
    }
    let d = (p - lo).min(hi - p);
    if d >= rad {
        0.0
    } else {
        let t = (d / rad).clamp(0.0, 1.0);
        rad * (1.0 - (1.0 - (1.0 - t) * (1.0 - t)).sqrt())
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Vertical gradient strictly inside a rounded rectangle.
pub fn paint_rounded_v_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: CornerRadius,
    top: Color32,
    bottom: Color32,
) {
    painter.rect_filled(rect, radius, bottom);
    if top == bottom || rect.height() <= 1.0 {
        return;
    }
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
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.with_clip_rect(clip).add(egui::Shape::mesh(mesh));
    }
}

/// Left-to-right gradient strictly inside a rounded rectangle.
pub fn paint_rounded_h_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: CornerRadius,
    left: Color32,
    right: Color32,
) {
    painter.rect_filled(rect, radius, right);
    if left == right || rect.width() <= 1.0 {
        return;
    }
    let mut mesh = egui::epaint::Mesh::default();
    // Sample the curved ends, then interpolate across the flat middle.
    let rad = (radius.nw.max(radius.sw) as f32)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    for i in 0..=11 {
        let x = if i <= 5 {
            rect.left() + rad * i as f32 / 5.
        } else {
            rect.right() - rad * (11 - i) as f32 / 5.
        };
        let color = lerp_color(left, right, (x - rect.left()) / rect.width());
        let inset = corner_inset(x, rect.left(), rect.right(), rad);
        let top = if radius.nw == 0 { 0. } else { inset };
        let bottom = if radius.sw == 0 { 0. } else { inset };
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(x, rect.top() + top), color);
        mesh.colored_vertex(pos2(x, rect.bottom() - bottom), color);
        if base >= 2 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base, base - 1, base + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Playback action in the history list.
fn resume_button(ui: &mut Ui, rect: Rect, label: &str, s: f32) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let painter = ui.painter();
    let fill = if label == "Replay" {
        if resp.hovered() { HOVER } else { Color32::from_white_alpha(20) }
    } else if resp.is_pointer_button_down_on() { RESUME_PRESSED }
    else if resp.hovered() { ACCENT } else { Color32::from_rgb(212,42,60) };
    painter.rect_filled(rect, r(crate::more::CONTROL_RADIUS as f32 * s), fill);
    let font = font_med(12.5 * s);
    let start = rect.center().x - (text_w(ui, label, font.clone()) + 21.0 * s) * 0.5;
    draw_play(
        painter,
        Rect::from_center_size(pos2(start + 6.0 * s, rect.center().y), vec2(12.0, 12.0) * s),
        Color32::WHITE,
    );
    painter.text(
        pos2(start + 21.0 * s, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        Color32::WHITE,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn paint_progress(_ui: &mut Ui, painter: &egui::Painter, bar_rect: Rect, progress: f32, s: f32) {
    let rad = r(PROGRESS_H * s * 0.5);
    painter.rect_filled(bar_rect, rad, TRACK);
    let p = progress.clamp(0.0, 1.0);
    if p > 0.0 {
        // No artificial minimum segment: 0% shows no red at all.
        let fw = bar_rect.width() * p;
        painter.rect_filled(
            Rect::from_min_size(bar_rect.min, vec2(fw, bar_rect.height())),
            rad,
            PROGRESS,
        );
    }
}

// ---------------------------------------------------------------------------
// Row outcome
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum RowOutcome {
    None,
    Resume { path: PathBuf, start_secs: f64 },
    RemoveSession { session_id: String, title: String },
    OpenSource(String),
    OpenFolder { file_path: PathBuf, folder_str: String },
    ToggleFavourite(String),
    OpenDetails(String),
    ToggleBookmark(String),
    MarkTrakt(crate::history::trakt::TraktMarkPayload),
}

pub fn measure_row_height(scale: f32) -> f32 {
    ROW_H * scale
}

/// Row height grows at compact widths where the progress/playback controls
/// move to a secondary line (caller passes the measured row width).
pub fn measure_row_height_for_width(width: f32, scale: f32) -> f32 {
    if stacked_row(width, scale) {
        154.0 * scale
    } else {
        ROW_H * scale
    }
}

fn stacked_row(width: f32, scale: f32) -> bool {
    width < 600.0 * scale
}

fn kind_label(item: &HistoryItem) -> &'static str {
    match item.kind {
        crate::history::data::MediaKind::Show => "Show",
        crate::history::data::MediaKind::Movie => "Movie",
        crate::history::data::MediaKind::Video => "Video",
    }
}

pub fn render_history_row(
    state: &crate::shell_state::ShellState,
    ui: &mut Ui,
    textures: &mut LruTextureCache,
    row_rect: Rect,
    item: &HistoryItem,
    trakt_connected: bool,
    scale: f32,
) -> RowOutcome {
    let mut outcome = RowOutcome::None;
    let s = scale;
    let painter = ui.painter().clone();
    let row = ui.interact(row_rect, ui.scope_id().with(("history_actions", &item.session_id)), Sense::click());

    painter.hline(row_rect.x_range(), row_rect.bottom(), Stroke::new(1., Color32::from_white_alpha(18)));

    let stacked = stacked_row(row_rect.width(), s);
    let left = row_rect.left();
    let right = row_rect.right() - 12. * s;
    let cy = row_rect.top() + ROW_H * s * 0.5;
    let ay = if stacked { row_rect.bottom() - 29. * s } else { cy };
    let actions_x = right - 114. * s;
    let button = |index: f32| Rect::from_min_size(pos2(actions_x + index * 40. * s, ay - 17. * s), vec2(34., 34.) * s);
    let play_w = if row_rect.width() < 250. * s { 82. } else { 100. };
    let play_rect = Rect::from_min_size(
        pos2(if stacked { left } else { actions_x - (play_w + 10.) * s }, ay - 18. * s),
        vec2(play_w, 36.) * s,
    );
    let tw = if row_rect.width() < 360.0 * s {
        0.0
    } else if row_rect.width() < 700.0 * s {
        112.0 * s
    } else {
        128.0 * s
    };
    let text_x = if tw > 0.0 {
        let thumb = Rect::from_center_size(pos2(left + tw * 0.5, cy), vec2(tw, tw * 9.0 / 16.0));
        paint_thumb(ui, state, textures, thumb, item, r(10. * s));
        thumb.right() + 14.0 * s
    } else {
        left
    };
    let text_right = if stacked {
        right
    } else {
        play_rect.left() - 18.0 * s
    };
    let width = text_right - text_x;
    let title_font = font_semi(16.0 * s);
    let meta_font = font_reg(12.0 * s);
    let rating_str = item.rating.filter(|v| *v > 0.0).map(|v| format!("{v:.1}"));

    let remote = valor_core::network_history::is_network(&item.fingerprint)
        || item.fingerprint.starts_with("zip-") || item.fingerprint.starts_with("torrent-");
    if remote {
        if let Some(url) = super::source_links(ui, state, item, Rect::from_min_size(pos2(text_x,cy+25.*s), vec2(width,19.*s)), SECONDARY_TEXT) {
            outcome = RowOutcome::OpenSource(url);
        }
    }
    let cy = if remote { cy - 8.*s } else { cy };
    let title_y = cy - 23.0 * s;
    let title_disp_full = item.title.clone();
    let title_disp = ellipsize(
        ui,
        &title_disp_full,
        title_font.clone(),
        (text_right - text_x).max(40.0),
    );
    let title_resp = painter.text(
        pos2(text_x, title_y),
        Align2::LEFT_CENTER,
        title_disp.clone(),
        title_font,
        TEXT,
    );
    if title_disp != title_disp_full {
        hover_text(ui, title_resp, title_disp_full);
    }

    // Episode or media type, runtime, last viewing and rating.
    let meta_y = cy - 1.0 * s;
    let mut meta_text = match (item.season_number, item.episode_number) {
        (Some(sn), Some(en)) => format!("S{sn:02}E{en:02}"),
        _ => kind_label(item).to_owned(),
    };
    meta_text.push_str(&format!("  ·  {}", item.last_watched.format("%I:%M %p")));
    let watched = format!("{} watched", format_duration_short(item.watched_secs));
    let skips = state.media_telemetry.get(&item.fingerprint).map(|t| t.skips_used);
    let details = match skips {
        Some(n) => format!("{watched}  ·  {n} {}", if n == 1 { "skip" } else { "skips" }),
        None => watched.clone(),
    };
    let rating_str = rating_str.filter(|_| width > 255.0 * s);
    let rating_w = rating_str
        .as_ref()
        .map(|rs| text_w(ui, rs, font_med(12.0 * s)) + 8.0 * s + 12.0 * s + 6.0 * s)
        .unwrap_or(0.0);
    let full = if item.duration_secs == 0 && !is_completed(item) {
        skips.map_or_else(||meta_text.clone(), |n| format!("{meta_text}  ·  {n} {}", if n == 1 { "skip" } else { "skips" }))
    } else { format!("{meta_text}  ·  {details}") };
    if text_w(ui, &full, meta_font.clone()) <= width - rating_w {
        meta_text = full;
    } else if item.duration_secs > 0 || is_completed(item) {
        let short = format!("{meta_text}  ·  {watched}");
        meta_text = if text_w(ui, &short, meta_font.clone()) <= width-rating_w { short } else { details.clone() };
    }
    let meta_disp = ellipsize(
        ui,
        &meta_text,
        meta_font.clone(),
        (text_right - text_x - rating_w).max(40.0),
    );
    let meta_rect = painter.text(
        pos2(text_x, meta_y),
        Align2::LEFT_CENTER,
        meta_disp,
        meta_font,
        SECONDARY_TEXT,
    );
    hover_text(ui, meta_rect, details);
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

    let done = is_completed(item);
    let remaining = !done && item.duration_secs > item.paused_at_secs;
    let status = if done {
        "✓ Watched".to_owned()
    } else if remaining {
        format!("{} left", format_duration_short(item.duration_secs - item.paused_at_secs))
    } else {
        format!("{} watched", format_duration_short(item.watched_secs))
    };
    let font = font_reg(12. * s);
    let y = cy + 22. * s;
    let mut start = text_x;
    if remaining {
        let w = (width - text_w(ui, &status, font.clone()) - 10.*s).min(200.*s);
        if w > 24.*s {
            let track = Rect::from_min_size(pos2(text_x, y - 2.*s), vec2(w, 4.*s));
            paint_progress(ui, &painter, track, item.progress, s);
            start += w + 10.*s;
        }
    }
    painter.text(pos2(start,y), Align2::LEFT_CENTER, status, font, if done { SUCCESS } else { MUTED_DETAIL });

    let network = valor_core::network_history::is_network(&item.fingerprint)
        || item.fingerprint.starts_with("zip-")
        || item.fingerprint.starts_with("torrent-");
    let now_unix = chrono::Utc::now().timestamp();
    let resume_target = item.resolve_resume_target(&state.live_temp_links, &state.saved_torrent_links, now_unix);
    match &resume_target {
        Err(reason) => {
            crate::design_tokens::paint_dashed_border(&painter, play_rect.shrink(2.), 4., 3., Stroke::new(1., Color32::from_white_alpha(64)));
            ui.painter().text(
                play_rect.center(),
                Align2::CENTER_CENTER,
                if *reason == "Missing" { "File missing" } else { *reason },
                font_reg(13. * s),
                MUTED_DETAIL,
            );
        }
        Ok(target_path) => {
            if resume_button(ui, play_rect, play_label(item), s).clicked() {
                outcome = RowOutcome::Resume {
                    path: target_path.clone(),
                    start_secs: resume_start(item),
                };
            }
        }
    }

    let fp = &item.fingerprint;
    let is_favourite = state.favourites.contains(fp);
    let has_bookmark = state.history_ui.bookmarks.contains(fp);
    let pending = state.history_ui.trakt.pending.contains(fp);
    if !fp.is_empty() {
        if icon_button(ui, button(0.), "Information", "info", None, false).clicked() {
            outcome = RowOutcome::OpenDetails(fp.clone());
        }
        let (label, icon) = if has_bookmark {
            ("Remove bookmark", "bookmark-fill")
        } else {
            ("Bookmark", "bookmark-simple")
        };
        if icon_button(ui, button(1.), label, icon, has_bookmark.then_some(ACCENT), false).clicked() {
            outcome = RowOutcome::ToggleBookmark(fp.clone());
        }
        let label = if pending {
            "Syncing to Trakt…"
        } else if !trakt_connected {
            "Mark watched · Connect Trakt in Settings"
        } else if item.trakt_watched {
            "Mark watched again on Trakt"
        } else {
            "Mark watched on Trakt"
        };
        let watched = item.trakt_watched || is_completed(item);
        if icon_button(ui, button(2.), label, "check", watched.then_some(SUCCESS), pending).clicked() && !pending {
            outcome = RowOutcome::MarkTrakt(crate::history::trakt::TraktMarkPayload {
                fingerprint: fp.clone(),
                title: item.title.clone(),
                season_number: item.season_number,
                episode_number: item.episode_number,
                imdb_id: item.imdb_id.clone(),
                tmdb_id: item.tmdb_id,
            });
        }
    }
    egui::Popup::context_menu(&row).width(224.).frame(crate::more::frame()).show(|menu| {
        use super::netflix::menu_item;
        let rows = 1 + usize::from(resume_target.is_ok())
            + usize::from(!item.fingerprint.is_empty())
            + usize::from(!network && !item.file_path.as_os_str().is_empty());
        crate::more::begin(menu, 224., 38. * rows as f32 + 10.);
        if let Ok(ref target_path) = resume_target {
            if menu_item(menu, "play", play_label(item), false) {
                outcome = RowOutcome::Resume {
                    path: target_path.clone(),
                    start_secs: resume_start(item),
                };
                menu.close();
            }
        }
        if !item.fingerprint.is_empty()
            && menu_item(
                menu,
                if is_favourite { "heart-break" } else { "heart" },
                if is_favourite {
                    "Remove from favourites"
                } else {
                    "Add to favourites"
                },
                false,
            )
        {
            outcome = RowOutcome::ToggleFavourite(item.fingerprint.clone());
            menu.close();
        }
        if !network
            && !item.file_path.as_os_str().is_empty()
            && menu_item(menu, "folder-open", "Open file location", false)
        {
            outcome = RowOutcome::OpenFolder {
                file_path: item.file_path.clone(),
                folder_str: item.parent_folder_str.clone(),
            };
            menu.close();
        }
        menu.separator();
        if menu_item(
            menu,
            "trash",
            if item.plays > 1 {
                "Remove latest session"
            } else {
                "Remove from history"
            },
            false,
        ) {
            outcome = RowOutcome::RemoveSession {
                session_id: item.session_id.clone(),
                title: item.title.clone(),
            };
            menu.close();
        }
    });

    outcome
}

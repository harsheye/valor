use egui::{pos2, vec2, Align2, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};

use super::super::fonts;
use super::super::icons::draw_svg_icon;
use super::super::tokens::VlcThemeTokens;

/// Exact equalizer band labels from `design/screens/eq.txt` (starts at 60 Hz, NOT 32 Hz).
pub const EQ_BANDS: [&str; 10] = [
    "60 Hz", "170 Hz", "310 Hz", "600 Hz", "1 KHz", "3 KHz", "6 KHz", "12 KHz", "14 KHz", "16 KHz",
];

/// State for the `EQ` component (`design/screens/eq.txt`).
#[derive(Debug, Clone)]
pub struct EqState {
    pub expanded: bool,
    pub preamp_db: f32,
    pub bands_db: [f32; 10],
}

impl Default for EqState {
    fn default() -> Self {
        Self {
            expanded: false,
            preamp_db: 12.0,
            bands_db: [0.0; 10],
        }
    }
}

/// Interactive vertical equalizer slider matching `eq.txt` (`320×16` rotated vertically, thumb `8×24`).
fn vertical_eq_slider(
    ui: &mut Ui,
    tk: &VlcThemeTokens,
    label: &str,
    value_db: &mut f32,
    show_center_tick: bool,
) -> bool {
    let col_w = 60.0;
    let track_h = 320.0;
    let total_h = 415.0;
    let (rect, _) = ui.allocate_exact_size(vec2(col_w, total_h), Sense::hover());
    let track_rect = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + track_h * 0.5),
        vec2(16.0, track_h),
    );
    let hit = track_rect.expand2(vec2(8.0, 4.0));
    let resp = ui
        .interact(hit, ui.scope_id().with(("eq_band", label)), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::Grabbing);

    let mut changed = false;
    if resp.double_clicked() {
        *value_db = 0.0;
        changed = true;
    } else if resp.clicked() || resp.dragged() {
        if let Some(pointer) = resp.interact_pointer_pos() {
            let t = 1.0 - ((pointer.y - track_rect.top() - 4.0) / (track_rect.height() - 8.0)).clamp(0.0, 1.0);
            let next = (-20.0 + t * 40.0).clamp(-20.0, 20.0);
            let snapped = (next * 2.0).round() * 0.5;
            if (snapped - *value_db).abs() > f32::EPSILON {
                *value_db = snapped;
                changed = true;
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        // Track (bg=Dark/BG/B2, r=6)
        p.rect_filled(track_rect, CornerRadius::same(6), tk.bg_b2);

        let frac = ((*value_db + 20.0) / 40.0).clamp(0.0, 1.0);
        let inner_h = track_rect.height() - 4.0;
        let fill_h = frac * inner_h;
        if fill_h > 0.0 {
            let fill = Rect::from_min_max(
                pos2(track_rect.left() + 2.0, track_rect.bottom() - 2.0 - fill_h),
                pos2(track_rect.right() - 2.0, track_rect.bottom() - 2.0),
            );
            p.rect_filled(fill, CornerRadius::same(4), tk.bg_accent_bright);
        }

        if show_center_tick {
            let mid_y = track_rect.center().y;
            p.line_segment(
                [pos2(track_rect.center().x - 3.0, mid_y), pos2(track_rect.center().x + 3.0, mid_y)],
                Stroke::new(2.0, tk.bg_accent_dark),
            );
        }

        // Thumb (24×8 when vertical, bg=Dark/Accent/Dim, r=4)
        let thumb_y = track_rect.bottom() - 4.0 - frac * (track_rect.height() - 8.0);
        let thumb = Rect::from_center_size(pos2(track_rect.center().x, thumb_y), vec2(24.0, 8.0));
        p.rect_filled(thumb, CornerRadius::same(4), tk.accent_dim);

        // Label (Inter Regular 14px, Dark/FG/A3)
        p.text(
            pos2(rect.center().x, rect.top() + 353.0 + 8.5),
            Align2::CENTER_CENTER,
            label,
            fonts::inter_regular(14.0),
            tk.fg_a3,
        );

        // Value box (60×32, r=6, bg=Dark/BG/B2, Inter Regular 12px Dark/FG/A2)
        let box_rect = Rect::from_min_size(pos2(rect.left(), rect.top() + 383.0), vec2(60.0, 32.0));
        p.rect_filled(box_rect, CornerRadius::same(6), tk.bg_b2);
        p.text(
            box_rect.center(),
            Align2::CENTER_CENTER,
            format!("{value_db:.1} dB"),
            fonts::inter_regular(12.0),
            tk.fg_a2,
        );
    }

    changed
}

/// `EQ` component (`design/screens/eq.txt`: 784px wide).
///
/// - `expanded == false` (`Property 1=Default`): 784×36, `bg=Dark/BG/B2`, `"Open Equalizer"` + `chevron-down.svg`
/// - `expanded == true` (`Property 1=Variant2`): 784×489, `bg=Dark/BG/A4`, `"Close Equalizer"` + `chevron-down.svg` + 11 vertical sliders
pub fn equalizer(ui: &mut Ui, tk: &VlcThemeTokens, width: f32, state: &mut EqState) -> bool {
    let mut changed = false;
    let total_h = if state.expanded { 489.0 } else { 36.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
    let bg = if state.expanded { tk.bg_a4 } else { tk.bg_b2 };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), bg);

    // Header toggle bar
    let hdr_rect = Rect::from_min_size(rect.min, vec2(width, 36.0));
    let hdr_resp = ui
        .interact(hdr_rect, ui.scope_id().with("eq_toggle"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let label = if state.expanded {
        "Close Equalizer"
    } else {
        "Open Equalizer"
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), fonts::inter_regular(14.0), tk.fg_a2);
    let total_hdr_w = galley.size().x + 10.0 + 24.0;
    let hx = hdr_rect.center().x - total_hdr_w * 0.5;
    ui.painter().galley(
        pos2(hx, hdr_rect.center().y - galley.size().y * 0.5),
        galley,
        tk.fg_a2,
    );
    draw_svg_icon(
        ui.painter(),
        pos2(hx + total_hdr_w - 12.0, hdr_rect.center().y),
        24.0,
        tk.fg_a2,
        "icons/chevron-down.svg",
    );
    if hdr_resp.clicked() {
        state.expanded = !state.expanded;
    }

    if state.expanded {
        let strip_w = 11.0 * 60.0 + 10.0 * 8.0; // 740px
        let start_x = rect.center().x - strip_w * 0.5;
        let strip_rect = Rect::from_min_size(pos2(start_x, rect.top() + 54.0), vec2(strip_w, 415.0));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(strip_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing = vec2(8.0, 0.0);
        if vertical_eq_slider(&mut child, tk, "Preamp", &mut state.preamp_db, false) {
            changed = true;
        }
        for (i, band) in EQ_BANDS.iter().enumerate() {
            if vertical_eq_slider(&mut child, tk, band, &mut state.bands_db[i], true) {
                changed = true;
            }
        }
    }

    changed
}

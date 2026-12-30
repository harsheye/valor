use crate::icons::IconRegistry;
use crate::settings_components::paint_focus_ring;
use crate::shell_tokens::ShellTokens;
use crate::ui_kit::layout_single_line_ellipsis;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id,
    Key, Layout, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui,
};
use std::ops::RangeInclusive;

/// Default warm amber-orange accent used by the redesigned Settings window
/// when the user hasn't picked a custom accent color.
pub const DEFAULT_SETTINGS_ACCENT: Color32 = Color32::from_rgb(0xE6, 0x7E, 0x17);

/// Swatches shown in Appearance -> Accent color (9 rounded-square swatches
/// inside a recessed dark pill, matching the design reference).
pub const ACCENT_SWATCHES: &[(&str, Color32)] = &[
    ("Orange", Color32::from_rgb(0xE6, 0x7E, 0x17)),
    ("Crimson", Color32::from_rgb(0xC9, 0x45, 0x2E)),
    ("Amber", Color32::from_rgb(0xC4, 0x9C, 0x19)),
    ("Green", Color32::from_rgb(0x1E, 0x8F, 0x3A)),
    ("Teal", Color32::from_rgb(0x1C, 0x8D, 0x9E)),
    ("Blue", Color32::from_rgb(0x1C, 0x52, 0xB8)),
    ("Violet", Color32::from_rgb(0x7B, 0x3F, 0xD0)),
    ("Pink", Color32::from_rgb(0xC8, 0x3E, 0x8E)),
    ("Graphite", Color32::from_rgb(0x8C, 0x8C, 0x8C)),
];

#[derive(Clone, Copy, Debug)]
pub struct SettingsPalette {
    pub is_light: bool,
    pub window_bg: Color32,
    pub sidebar_bg: Color32,
    pub nav_active_bg: Color32,
    pub nav_hover_bg: Color32,
    pub surface_elevated: Color32,
    pub surface_hover: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_label: Color32,
    pub text_muted: Color32,
    pub text_disabled: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_tint: Color32,
    pub accent_track: Color32,
    pub slider_track: Color32,
    pub slider_tick: Color32,
    pub danger_text: Color32,
    pub success: Color32,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let ch = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8 };
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

impl SettingsPalette {
    pub fn resolve(tokens: &ShellTokens, custom_accent: Option<Color32>) -> Self {
        let accent = custom_accent.unwrap_or(DEFAULT_SETTINGS_ACCENT);
        let accent_hover = mix(accent, Color32::WHITE, 0.16);

        if tokens.is_light_mode {
            let bg = tokens.content_surface;
            let sidebar = mix(bg, Color32::BLACK, 0.045);
            return Self {
                is_light: true,
                window_bg: bg,
                sidebar_bg: sidebar,
                nav_active_bg: mix(sidebar, Color32::BLACK, 0.08),
                nav_hover_bg: mix(sidebar, Color32::BLACK, 0.045),
                surface_elevated: mix(bg, Color32::BLACK, 0.06),
                surface_hover: mix(bg, Color32::BLACK, 0.10),
                input_bg: Color32::WHITE,
                border: mix(bg, Color32::BLACK, 0.14),
                border_strong: mix(bg, Color32::BLACK, 0.22),
                divider: mix(bg, Color32::BLACK, 0.10),
                text_primary: Color32::from_rgb(0x16, 0x16, 0x18),
                text_label: Color32::from_rgb(0x40, 0x40, 0x46),
                text_muted: Color32::from_rgb(0x6E, 0x6E, 0x76),
                text_disabled: Color32::from_rgb(0xA0, 0xA0, 0xA8),
                accent,
                accent_hover,
                accent_tint: mix(Color32::WHITE, accent, 0.14),
                accent_track: mix(bg, accent, 0.38),
                slider_track: mix(bg, Color32::BLACK, 0.12),
                slider_tick: mix(bg, Color32::BLACK, 0.24),
                danger_text: Color32::from_rgb(0xC6, 0x28, 0x28),
                success: Color32::from_rgb(0x1B, 0x8A, 0x3D),
            };
        }

        // Exact obsidian / graphite dark palette from the design screenshots.
        let window_bg = Color32::from_rgb(0x11, 0x11, 0x11);
        let sidebar_bg = Color32::from_rgb(0x17, 0x17, 0x17);
        Self {
            is_light: false,
            window_bg,
            sidebar_bg,
            nav_active_bg: Color32::from_rgb(0x25, 0x25, 0x25),
            nav_hover_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            surface_elevated: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            surface_hover: Color32::from_rgb(0x29, 0x29, 0x29),
            input_bg: Color32::from_rgb(0x0B, 0x0B, 0x0B),
            border: Color32::from_rgb(0x28, 0x28, 0x28),
            border_strong: Color32::from_rgb(0x36, 0x36, 0x36),
            divider: Color32::from_rgb(0x20, 0x20, 0x20),
            text_primary: Color32::from_rgb(0xEE, 0xEE, 0xEE),
            text_label: Color32::from_rgb(0xAD, 0xAD, 0xAD),
            text_muted: Color32::from_rgb(0x70, 0x70, 0x70),
            text_disabled: Color32::from_rgb(0x4E, 0x4E, 0x4E),
            accent,
            accent_hover,
            accent_tint: mix(Color32::from_rgb(0x12, 0x10, 0x0E), accent, 0.21),
            accent_track: mix(Color32::from_rgb(0x14, 0x12, 0x10), accent, 0.34),
            slider_track: Color32::from_rgb(0x1B, 0x1B, 0x1B),
            slider_tick: Color32::from_rgb(0x3B, 0x3B, 0x3B),
            danger_text: Color32::from_rgb(0xF8, 0x71, 0x71),
            success: Color32::from_rgb(0x22, 0xC5, 0x5E),
        }
    }

    pub fn apply_to_shell_tokens(&self, tokens: &mut ShellTokens) {
        tokens.content_surface = self.window_bg;
        tokens.card_fill = self.surface_elevated;
        tokens.card_border = self.border;
        tokens.field_fill = self.input_bg;
        tokens.field_border = self.border;
        tokens.control_track = self.slider_track;
        tokens.hover_fill = self.surface_hover;
        tokens.divider = self.divider;
        tokens.divider_strong = self.border_strong;
        tokens.row_divider = self.divider;
        tokens.text_primary = self.text_primary;
        tokens.text_secondary = self.text_label;
        tokens.text_tertiary = self.text_muted;
        tokens.text_muted = self.text_muted;
        tokens.accent = self.accent;
        tokens.accent_hover = self.accent_hover;
        tokens.text_on_accent = crate::ui_kit::contrast_on_accent(self.accent);
        tokens.soft_accent = self.accent_tint;
        tokens.danger_text = self.danger_text;
        tokens.success = self.success;
        tokens.is_light_mode = self.is_light;
    }
}

pub fn section_title(ui: &mut Ui, title: &str, pal: &SettingsPalette) {
    let jump = Id::unique("settings_jump");
    if ui.data(|d| d.get_temp::<String>(jump).as_deref() == Some(title)) {
        ui.data_mut(|d| d.remove::<String>(jump));
        ui.scroll_to_cursor(Some(Align::Min));
    }
    ui.label(
        RichText::new(title)
            .font(crate::cnx_theme::font_outfit_semibold(16.))
            .color(pal.text_primary),
    );
    ui.add_space(10.0);
}

pub fn subtle_divider(ui: &mut Ui, pal: &SettingsPalette) {
    let w = ui.available_width().max(20.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, pal.divider));
}

pub fn info_badge(ui: &mut Ui, _icons: &IconRegistry, tooltip: &str, pal: &SettingsPalette) {
    let (r, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    let color = if resp.hovered() { pal.text_label } else { pal.text_muted };
    crate::skins::vlc::icons::draw_svg_icon(ui.painter(), r.center(), 14., color, "info");
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip);
    }
}

/// Ideal right-hand control column width for horizontal key-value rows.
pub fn control_col_width(row_w: f32) -> f32 {
    if row_w >= 640.0 {
        (row_w * 0.42).clamp(240.0, 310.0)
    } else if row_w >= 420.0 {
        (row_w * 0.48).clamp(180.0, 260.0)
    } else {
        row_w.max(120.0)
    }
}

/// Horizontal key-value row matching the design screenshots:
/// Label + optional `(i)` tooltip on the left, control aligned right.
/// Automatically stacks vertically on very narrow widths (< 420px).
pub fn kv_row<R>(
    ui: &mut Ui,
    icons: &IconRegistry,
    pal: &SettingsPalette,
    label: &str,
    info: Option<&str>,
    height: f32,
    add_control: impl FnOnce(&mut Ui, f32) -> R,
) -> R {
    let enabled = ui.is_enabled();
    let label_color = if enabled { pal.text_label } else { pal.text_disabled };
    let avail = ui.available_width().max(160.0);
    let ctrl_w = control_col_width(avail);

    if avail < 420.0 {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(label).size(13.0).color(label_color));
                if let Some(tip) = info {
                    info_badge(ui, icons, tip, pal);
                }
            });
            add_control(ui, avail)
        })
        .inner
    } else {
        ui.allocate_ui_with_layout(
            vec2(avail, height.max(44.0)),
            Layout::left_to_right(Align::Center),
            |ui| {
                let left_w = (avail - ctrl_w - 16.0).max(120.0);
                ui.allocate_ui_with_layout(
                    vec2(left_w, height.max(44.0)),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let g = layout_single_line_ellipsis(
                            ui.ctx(),
                            label,
                            FontId::proportional(13.0),
                            label_color,
                            (left_w - if info.is_some() { 22.0 } else { 0.0 }).max(40.0),
                        );
                        let resp = ui.add(egui::Label::new(g).selectable(false));
                        if let Some(tip) = info {
                            info_badge(ui, icons, tip, pal);
                        } else if !enabled {
                            let _ = resp;
                        }
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.set_max_width(ctrl_w);
                    add_control(ui, ctrl_w)
                })
                .inner
            },
        )
        .inner
    }
}

/// Rectangular ON/OFF toggle matching Screenshot 23 (`Toggle` component spec).
pub fn rect_toggle(
    ui: &mut Ui,
    id: Id,
    on: &mut bool,
    aria_label: &str,
    pal: &SettingsPalette,
) -> Response {
    let _ = (id, pal);
    let tk = crate::skins::vlc::palette(ui).tokens;
    let resp = crate::skins::vlc::components::toggle(ui, &tk, on);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, aria_label));
    resp
}

/// Dark bordered dropdown matching Screenshots 0-18 & 20 (`Option` component spec).
pub fn dark_select(
    ui: &mut Ui,
    id: Id,
    width: f32,
    current_label: &str,
    options: &[&str],
    _pal: &SettingsPalette,
    _icons: &IconRegistry,
) -> Option<usize> {
    use crate::skins::vlc::{components, palette};
    let mut selected = options.iter().position(|v| *v == current_label).unwrap_or(0);
    let items: Vec<_> = options.iter().map(|v| components::DropdownItem::text(v)).collect();
    components::dropdown(ui, &palette(ui).tokens, id, width, &items, &mut selected, false, false).then_some(selected)
}

/// Orange-tinted segmented control (Theme `[Dark | Light | System]`, etc.).
pub fn amber_segmented(
    ui: &mut Ui,
    id: Id,
    options: &[&str],
    selected_idx: usize,
    width: f32,
    pal: &SettingsPalette,
) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    let height = 30.0_f32;
    let total_w = width.min(ui.available_width()).max(options.len() as f32 * 44.0);
    let (track, _) = ui.allocate_exact_size(vec2(total_w, height), Sense::hover());
    let seg_w = total_w / options.len() as f32;
    let p = ui.painter();
    p.rect(
        track,
        CornerRadius::same(5),
        pal.surface_elevated,
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );

    let mut picked = None;
    for (idx, opt) in options.iter().enumerate() {
        let active = idx == selected_idx;
        let x0 = track.left() + idx as f32 * seg_w;
        let seg_r = Rect::from_min_max(pos2(x0, track.top()), pos2(x0 + seg_w, track.bottom()));
        let resp = ui.interact(seg_r, id.with(("seg", idx)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *opt));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let cr = CornerRadius {
            nw: if idx == 0 { 5 } else { 0 },
            sw: if idx == 0 { 5 } else { 0 },
            ne: if idx + 1 == options.len() { 5 } else { 0 },
            se: if idx + 1 == options.len() { 5 } else { 0 },
        };
        if active {
            p.rect(
                seg_r,
                cr,
                pal.accent_tint,
                Stroke::new(1.0, mix(pal.accent_tint, pal.accent, 0.35)),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            p.rect_filled(seg_r, cr, pal.surface_hover);
        }
        if idx > 0 && !active && selected_idx + 1 != idx {
            p.vline(x0, (track.top() + 1.0)..=(track.bottom() - 1.0), Stroke::new(1.0, pal.border));
        }
        if resp.has_focus() {
            paint_focus_ring(ui, seg_r, 4, pal.accent);
        }
        let fg = if active {
            pal.accent
        } else if resp.hovered() {
            pal.text_primary
        } else {
            pal.text_label
        };
        let label = layout_single_line_ellipsis(
            ui.ctx(),
            opt,
            FontId::proportional(12.5),
            fg,
            (seg_w - 10.0).max(12.0),
        );
        p.galley(seg_r.center() - label.size() * 0.5, label, fg);
        if resp.clicked() && !active {
            picked = Some(idx);
        }
    }
    picked
}

/// Recessed rounded-square accent swatch picker matching Screenshot 0.
pub fn accent_swatch_bar(
    ui: &mut Ui,
    current_accent: Color32,
    swatches: &[(&str, Color32)],
    pal: &SettingsPalette,
) -> Option<Color32> {
    let mut picked = None;
    let sw = 18.0_f32;
    let gap = 7.0_f32;
    let pad_x = 7.0_f32;
    let pad_y = 6.0_f32;
    let count = swatches.len();
    let total_w = pad_x * 2.0 + count as f32 * sw + (count.saturating_sub(1) as f32) * gap;
    let total_h = sw + pad_y * 2.0;

    let (bar, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());
    ui.painter().rect(
        bar,
        CornerRadius::same(6),
        pal.input_bg,
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );

    for (idx, (name, col)) in swatches.iter().enumerate() {
        let x = bar.left() + pad_x + idx as f32 * (sw + gap);
        let r = Rect::from_min_size(pos2(x, bar.top() + pad_y), vec2(sw, sw));
        let resp = ui
            .interact(r.expand(2.0), Id::unique(("settings_swatch", idx)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(*name);
        let active = current_accent == *col;
        ui.painter().rect_filled(r, CornerRadius::same(3), *col);
        if active {
            ui.painter().rect_stroke(
                r.expand(2.0),
                CornerRadius::same(4),
                Stroke::new(1.4, pal.text_primary),
                StrokeKind::Outside,
            );
        } else if resp.hovered() {
            ui.painter().rect_stroke(
                r.expand(1.5),
                CornerRadius::same(4),
                Stroke::new(1.0, pal.text_muted),
                StrokeKind::Outside,
            );
        }
        if resp.clicked() {
            picked = Some(*col);
        }
    }
    picked
}

/// Recessed dark button matching Screenshot 23 (`Button` component spec).
pub fn dark_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    pal: &SettingsPalette,
) -> Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.text_primary);
    let w = width.max(galley.size().x + 24.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let enabled = ui.is_enabled();
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if !enabled {
        pal.input_bg
    } else if resp.hovered() {
        pal.surface_hover
    } else {
        pal.surface_elevated
    };
    let border = if resp.hovered() && enabled {
        pal.border_strong
    } else {
        pal.border
    };
    let fg = if enabled {
        pal.text_primary
    } else {
        pal.text_disabled
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(5),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 5, pal.accent);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

/// Accent-tinted primary action button (subtle amber fill + orange border/text).
pub fn accent_button(
    ui: &mut Ui,
    label: &str,
    width: f32,
    pal: &SettingsPalette,
) -> Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), pal.accent);
    let w = width.max(galley.size().x + 24.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let enabled = ui.is_enabled();
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let fill = if !enabled {
        pal.input_bg
    } else if resp.hovered() {
        mix(pal.accent_tint, pal.accent, 0.25)
    } else {
        pal.accent_tint
    };
    let border = if enabled {
        mix(pal.accent_tint, pal.accent, 0.45)
    } else {
        pal.border
    };
    let fg = if enabled {
        pal.accent
    } else {
        pal.text_disabled
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(5),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 5, pal.accent);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    resp
}

/// Full-width collapsible `Advanced Options` bar matching Screenshots 0, 1, 14–18.
pub fn advanced_options_bar(
    ui: &mut Ui,
    icons: &IconRegistry,
    id: Id,
    label: &str,
    pal: &SettingsPalette,
) -> bool {
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let w = ui.available_width().max(140.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked()
        || (resp.has_focus()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)))
    {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }

    let fill = if resp.hovered() {
        pal.surface_hover
    } else {
        pal.surface_elevated
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(5),
        fill,
        Stroke::new(1.0, pal.border),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 5, pal.accent);
    }
    let font = FontId::proportional(12.5);
    let fg = if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_label
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), fg);
    let total_w = galley.size().x + 20.0;
    let start_x = rect.center().x - total_w * 0.5;
    ui.painter().text(
        pos2(start_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    let chev_r = Rect::from_center_size(pos2(start_x + galley.size().x + 14.0, rect.center().y), vec2(12.0, 12.0));
    icons.paint_icon(
        ui,
        if open { "chevron-down" } else { "chevron-right" },
        chev_r,
        fg,
    );
    open
}

/// Recessed single-line text input matching Screenshot 23 (orange border on focus).
pub fn dark_input(
    ui: &mut Ui,
    id: Id,
    value: &mut String,
    hint: &str,
    width: f32,
    pal: &SettingsPalette,
) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let border = if focused { pal.accent } else { pal.border };
    let frame = Frame::new()
        .fill(pal.input_bg)
        .corner_radius(CornerRadius::same(5))
        .stroke(Stroke::new(1.0, border))
        .inner_margin(egui::Margin::symmetric(10, 0));
    ui.add_sized(
        vec2(width.min(ui.available_width()).max(60.0), 30.0),
        egui::TextEdit::singleline(value)
            .id(id)
            .frame(frame)
            .text_color(pal.text_primary)
            .font(FontId::proportional(12.5))
            .align(Align2::LEFT_CENTER)
            .hint_text(RichText::new(hint).color(pal.text_muted)),
    )
}

/// Horizontal slider with muted amber filled track, vertical orange pill thumb,
/// subtle vertical tick marks, and optional axis labels underneath (Screenshots 2, 5, 7, 9, 11).
pub fn tick_slider(
    ui: &mut Ui,
    id: Id,
    value: &mut i32,
    range: RangeInclusive<i32>,
    width: f32,
    tick_count: usize,
    labels: &[&str],
    value_tooltip: Option<&str>,
    pal: &SettingsPalette,
) -> (Response, bool) {
    let min_v = *range.start();
    let max_v = *range.end();
    *value = (*value).clamp(min_v, max_v);
    let w = width.min(ui.available_width()).max(100.0);
    let has_labels = !labels.is_empty();
    let total_h = if has_labels { 40.0 } else { 28.0 };

    let (outer, _) = ui.allocate_exact_size(vec2(w, total_h), Sense::hover());
    let hit_rect = Rect::from_min_max(outer.min, pos2(outer.max.x, outer.min.y + 24.0));
    let mut resp = ui.interact(hit_rect, id, Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if let Some(tip) = value_tooltip {
        resp = resp.on_hover_text(tip);
    }

    let thumb_w = 6.0_f32;
    let thumb_h = 18.0_f32;
    let usable_left = outer.left() + thumb_w * 0.5;
    let usable_right = outer.right() - thumb_w * 0.5;
    let usable_w = (usable_right - usable_left).max(1.0);

    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - usable_left) / usable_w).clamp(0.0, 1.0);
            let next = (min_v as f32 + t * (max_v - min_v) as f32).round() as i32;
            if next != *value {
                *value = next;
                resp.mark_changed();
            }
        }
        resp.request_focus();
    }
    if resp.has_focus() {
        let step = ui.input(|i| if i.modifiers.shift { 5 } else { 1 });
        let mut next = *value;
        ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp) {
                next = (*value + step).min(max_v);
            } else if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown) {
                next = (*value - step).max(min_v);
            }
        });
        if next != *value {
            *value = next;
            resp.mark_changed();
        }
    }

    if ui.is_rect_visible(outer) {
        let p = ui.painter();
        let track_y = outer.top() + 10.0;
        let track_h = 8.0_f32;
        let track_r = Rect::from_min_max(
            pos2(outer.left(), track_y - track_h * 0.5),
            pos2(outer.right(), track_y + track_h * 0.5),
        );
        p.rect_filled(track_r, CornerRadius::same(4), pal.slider_track);

        let frac = if max_v > min_v {
            (*value - min_v) as f32 / (max_v - min_v) as f32
        } else {
            0.0
        }
        .clamp(0.0, 1.0);
        let thumb_x = usable_left + frac * usable_w;
        if frac > 0.0 {
            let fill_r = Rect::from_min_max(
                pos2(outer.left(), track_y - track_h * 0.5),
                pos2(thumb_x.max(outer.left() + 4.0), track_y + track_h * 0.5),
            );
            p.rect_filled(fill_r, CornerRadius::same(4), pal.accent_track);
        }

        // Subtle vertical ticks across the track.
        if tick_count >= 2 {
            for i in 0..tick_count {
                let tx = egui::lerp(usable_left..=usable_right, i as f32 / (tick_count - 1) as f32);
                p.vline(tx, (track_y - 2.5)..=(track_y + 2.5), Stroke::new(1.0, pal.slider_tick));
            }
        }

        // Vertical orange pill thumb.
        let thumb_r = Rect::from_center_size(pos2(thumb_x, track_y), vec2(thumb_w, thumb_h));
        if resp.has_focus() {
            paint_focus_ring(ui, thumb_r, 3, pal.accent);
        }
        p.rect_filled(
            thumb_r,
            CornerRadius::same(3),
            if resp.hovered() || resp.dragged() {
                pal.accent_hover
            } else {
                pal.accent
            },
        );

        // Optional axis labels beneath ticks.
        if has_labels {
            let ly = track_y + 20.0;
            let n = labels.len();
            for (i, lbl) in labels.iter().enumerate() {
                let t = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
                let x = egui::lerp(usable_left..=usable_right, t);
                let align = if i == 0 {
                    Align2::LEFT_CENTER
                } else if i + 1 == n {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::CENTER_CENTER
                };
                p.text(
                    pos2(x, ly),
                    align,
                    *lbl,
                    FontId::proportional(10.5),
                    pal.text_muted,
                );
            }
        }
    }

    let dragging = resp.dragged();
    (resp, dragging)
}

/// Vertical 11-fader equalizer panel matching Screenshot 10 (`Preamp` + 10 bands).
pub fn vertical_eq_panel(
    ui: &mut Ui,
    icons: &IconRegistry,
    eq: &mut valor_core::settings::MusicEq,
    pal: &SettingsPalette,
) -> bool {
    let open_id = Id::unique("settings_eq_panel_open");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
    let mut dragging = false;

    Frame::new()
        .fill(mix(pal.window_bg, pal.sidebar_bg, 0.45))
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            let w = ui.available_width().max(240.0);
            let (hdr_r, hdr_resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
            if hdr_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if hdr_resp.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(open_id, open));
            }
            let title = if open { "Close Equalizer" } else { "Open Equalizer" };
            let fg = if hdr_resp.hovered() {
                pal.text_primary
            } else {
                pal.text_label
            };
            let galley = ui.painter().layout_no_wrap(title.to_string(), FontId::proportional(12.5), fg);
            let start_x = hdr_r.center().x - (galley.size().x + 18.0) * 0.5;
            ui.painter().text(
                pos2(start_x, hdr_r.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(12.5),
                fg,
            );
            icons.paint_icon(
                ui,
                if open { "chevron-down" } else { "chevron-right" },
                Rect::from_center_size(pos2(start_x + galley.size().x + 13.0, hdr_r.center().y), vec2(12.0, 12.0)),
                fg,
            );

            if !open {
                return;
            }
            ui.add_space(10.0);

            const LABELS: [&str; 11] = [
                "Preamp", "31 Hz", "62 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz",
                "4 kHz", "8 kHz", "16 kHz",
            ];
            let avail = ui.available_width().max(240.0);
            let col_w = (avail / 11.0).max(20.0);
            let fader_h = 188.0_f32;
            let total_h = fader_h + 52.0;

            let (area, _) = ui.allocate_exact_size(vec2(avail, total_h), Sense::hover());
            let track_top = area.top() + 8.0;
            let track_bot = track_top + fader_h;
            let p = ui.painter();

            for (idx, lbl) in LABELS.iter().enumerate() {
                let cx = area.left() + (idx as f32 + 0.5) * col_w;
                let track_rect = Rect::from_min_max(
                    pos2(cx - 4.0, track_top),
                    pos2(cx + 4.0, track_bot),
                );
                let hit = Rect::from_min_max(
                    pos2(cx - col_w * 0.45, track_top - 6.0),
                    pos2(cx + col_w * 0.45, track_bot + 6.0),
                );
                let resp = ui
                    .interact(hit, Id::unique(("eq_fader", idx)), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::ResizeVertical);
                dragging |= resp.dragged();

                let (min_v, max_v, val): (i32, i32, &mut i32) = if idx == 0 {
                    (0, 12, &mut eq.boost)
                } else {
                    (-12, 12, &mut eq.bands[idx - 1])
                };

                if resp.double_clicked() {
                    *val = 0;
                } else if resp.clicked() || resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let t = ((track_bot - pos.y) / (track_bot - track_top).max(1.0)).clamp(0.0, 1.0);
                        *val = (min_v as f32 + t * (max_v - min_v) as f32).round() as i32;
                    }
                    resp.request_focus();
                }
                if resp.has_focus() {
                    if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                        *val = (*val + 1).min(max_v);
                    }
                    if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                        *val = (*val - 1).max(min_v);
                    }
                    if ui.input(|i| i.key_pressed(Key::Home)) {
                        *val = 0;
                    }
                }

                let frac = ((*val - min_v) as f32 / (max_v - min_v) as f32).clamp(0.0, 1.0);
                let thumb_y = egui::lerp(track_bot..=track_top, frac);

                // Vertical dark track
                p.rect_filled(track_rect, CornerRadius::same(4), pal.input_bg);
                // Amber fill from bottom up to thumb
                if thumb_y < track_bot - 1.0 {
                    let fill_r = Rect::from_min_max(
                        pos2(cx - 4.0, thumb_y),
                        pos2(cx + 4.0, track_bot),
                    );
                    p.rect_filled(fill_r, CornerRadius::same(4), pal.accent_track);
                }
                // Horizontal pill thumb
                let thumb_r = Rect::from_center_size(pos2(cx, thumb_y), vec2(17.0, 5.5));
                if resp.has_focus() {
                    paint_focus_ring(ui, thumb_r, 3, pal.accent);
                }
                p.rect_filled(
                    thumb_r,
                    CornerRadius::same(3),
                    if resp.hovered() || resp.dragged() {
                        pal.accent_hover
                    } else {
                        pal.accent
                    },
                );

                // Frequency label
                if col_w >= 26.0 || idx % 2 == 0 {
                    p.text(
                        pos2(cx, track_bot + 16.0),
                        Align2::CENTER_CENTER,
                        *lbl,
                        FontId::proportional(10.5),
                        pal.text_muted,
                    );
                }

                // Value readout box
                if col_w >= 42.0 {
                    let box_r = Rect::from_center_size(
                        pos2(cx, track_bot + 38.0),
                        vec2((col_w - 6.0).clamp(36.0, 52.0), 22.0),
                    );
                    p.rect(
                        box_r,
                        CornerRadius::same(4),
                        pal.input_bg,
                        Stroke::new(1.0, pal.divider),
                        StrokeKind::Inside,
                    );
                    let txt = format!("{}.0 dB", *val);
                    p.text(
                        box_r.center(),
                        Align2::CENTER_CENTER,
                        txt,
                        FontId::proportional(9.5),
                        pal.text_label,
                    );
                }
            }
        });

    dragging
}

/// Top header bar for the right settings pane (`Global Settings` + `×`).
pub fn pane_header(
    ui: &mut Ui,
    _icons: &IconRegistry,
    title: &str,
    pal: &SettingsPalette,
) -> bool {
    let mut close_clicked = false;
    let w = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 54.0), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + if w >= 680. { 32. } else { 14. }, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        crate::cnx_theme::font_outfit_medium(14.5),
        pal.text_label,
    );
    let close_r = Rect::from_center_size(pos2(rect.right() - 28.0, rect.center().y), vec2(28.0, 28.0));
    let resp = ui
        .interact(close_r, Id::unique("settings_pane_close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Close settings");
    if resp.hovered() {
        ui.painter().rect_filled(close_r, CornerRadius::same(5), pal.surface_hover);
    }
    if resp.has_focus() {
        paint_focus_ring(ui, close_r, 5, pal.accent);
    }
    crate::skins::vlc::icons::draw_svg_icon(ui.painter(), close_r.center(), 20., pal.text_label, "close");
    if resp.clicked() {
        close_clicked = true;
    }
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, pal.divider));
    close_clicked
}

/// Sidebar navigation row matching Screenshots 0-18.
pub fn sidebar_item(
    ui: &mut Ui,
    _icons: &IconRegistry,
    id: Id,
    icon_name: &str,
    label: &str,
    active: bool,
    pal: &SettingsPalette,
) -> Response {
    let w = ui.available_width().max(80.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, label));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let p = ui.painter();
    if active {
        p.rect_filled(rect, CornerRadius::same(6), pal.nav_active_bg);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), pal.nav_hover_bg);
    }
    if resp.has_focus() {
        paint_focus_ring(ui, rect, 6, pal.accent);
    }
    let icon_col = if active {
        pal.accent
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_label
    };
    let text_col = if active {
        pal.text_primary
    } else if resp.hovered() {
        pal.text_primary
    } else {
        pal.text_label
    };
    let ir = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(15.0, 15.0));
    let line = layout_single_line_ellipsis(
        ui.ctx(),
        label,
        if active {
            crate::cnx_theme::font_outfit_medium(13.0)
        } else {
            FontId::proportional(13.0)
        },
        text_col,
        (rect.width() - 40.0).max(20.0),
    );
    p.galley(
        pos2(rect.left() + 34.0, rect.center().y - line.size().y * 0.5),
        line,
        text_col,
    );
    let name = if active { format!("{icon_name}-active") } else { icon_name.to_owned() };
    crate::skins::vlc::icons::draw_svg_icon(ui.painter(), ir.center(), 18., icon_col, &name);
    let _ = id;
    resp
}

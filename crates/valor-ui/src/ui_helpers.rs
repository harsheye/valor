
use egui::{Align, Color32, CornerRadius, Frame, Layout, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use crate::{layout, shell_tokens::{typography, ShellTokens}};

/// Soft theme-colored illumination with quiet, connected-screen line art.
pub fn paint_atmosphere(ui: &Ui, rect: Rect, accent: Color32) {
    let rect = rect.intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(rect);
    let mut mesh = egui::Mesh::default();
    let cols = 24;
    let rows = 16;
    for y in 0..=rows {
        for x in 0..=cols {
            let u = x as f32 / cols as f32;
            let v = y as f32 / rows as f32;
            let edge = (u * (1. - u) * 4. * v * (1. - v) * 4.).clamp(0.,1.);
            let glow = (-((u - 0.12).powi(2) * 7. + v.powi(2) * 9.)).exp() * edge;
            let blue = (-((u - 0.92).powi(2) * 10. + (v - 0.08).powi(2) * 12.)).exp() * edge;
            mesh.colored_vertex(egui::pos2(rect.left() + u * rect.width(), rect.top() + v * rect.height()),
                Color32::from_rgba_unmultiplied(accent.r(), accent.g().saturating_add((blue * 40.) as u8),
                    accent.b().saturating_add((blue * 65.) as u8), ((glow * 22. + blue * 14.).min(34.)) as u8));
        }
    }
    for y in 0..rows {
        for x in 0..cols {
            let i = (y * (cols + 1) + x) as u32;
            mesh.add_triangle(i, i + 1, i + cols as u32 + 1);
            mesh.add_triangle(i + 1, i + cols as u32 + 2, i + cols as u32 + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

pub fn paint_proximity_border(
    ui: &Ui,
    rect: Rect,
    accent: Color32,
    pointer: Option<Pos2>,
    range: f32,
) {
    let Some(p) = pointer else { return; };
    if range <= 0.0 || !rect.expand(range).contains(p) {
        return;
    }
    let inside = rect.contains(p);
    let edges = [
        (rect.left_top(), rect.right_top()),
        (rect.left_bottom(), rect.right_bottom()),
        (rect.left_top(), rect.left_bottom()),
        (rect.right_top(), rect.right_bottom()),
    ];
    const SUBDIVS: usize = 10;
    for (start, end) in edges {
        for i in 0..SUBDIVS {
            let f0 = i as f32 / SUBDIVS as f32;
            let f1 = (i + 1) as f32 / SUBDIVS as f32;
            let a = start.lerp(end, f0);
            let b = start.lerp(end, f1);
            let mid = a.lerp(b, 0.5);
            let d = mid.distance(p);
            let raw = (1.0 - (d / range).clamp(0.0, 1.0)).powi(2);
            let t = if inside { raw.max(0.28) } else { raw };
            if t <= 0.01 {
                continue;
            }
            let mix = 0.40 * t;
            let r = ((accent.r() as f32) * (1.0 - mix) + 255.0 * mix) as u8;
            let g = ((accent.g() as f32) * (1.0 - mix) + 255.0 * mix) as u8;
            let bl = ((accent.b() as f32) * (1.0 - mix) + 255.0 * mix) as u8;
            let alpha = (235.0 * t).clamp(0.0, 255.0) as u8;
            ui.painter().line_segment(
                [a, b],
                Stroke::new(1.0 + 0.8 * t, Color32::from_rgba_unmultiplied(r, g, bl, alpha)),
            );
        }
    }
}

pub fn section_separator(ui: &mut Ui, tokens: &ShellTokens) {
    ui.add_space(layout::SECTION_SPACING);
    let w = if ui.available_width().is_finite() { ui.available_width() } else { 400.0 };
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(w, layout::DIVIDER_H),
        egui::Sense::hover(),
    );
    let snapped_y = layout::snap_to_pixel(rect.center().y, ui.ctx().pixels_per_point());
    ui.painter().hline(
        rect.x_range(),
        snapped_y,
        Stroke::new(layout::DIVIDER_H, tokens.divider),
    );
    ui.add_space(layout::SECTION_SPACING);
}

pub fn sub_divider(ui: &mut Ui, tokens: &ShellTokens) {
    ui.add_space(layout::SECTION_SPACING * 0.5);
    let w = if ui.available_width().is_finite() { ui.available_width() } else { 400.0 };
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(w, layout::DIVIDER_H),
        egui::Sense::hover(),
    );
    let snapped_y = layout::snap_to_pixel(rect.center().y, ui.ctx().pixels_per_point());
    ui.painter().hline(
        rect.x_range(),
        snapped_y,
        Stroke::new(layout::DIVIDER_H, tokens.divider),
    );
    ui.add_space(layout::SECTION_SPACING * 0.5);
}

pub fn toggle_switch(ui: &mut Ui, on: &mut bool, tokens: &ShellTokens) -> egui::Response {
    let desired_size = Vec2::new(42.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let how_on = if *on { 1.0 } else { 0.0 };
        let bg_color = if *on {
            tokens.accent
        } else {
            Color32::from_rgb(42, 46, 56)
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg_color);
        if !*on {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, Color32::from_rgb(64, 70, 84)),
                egui::StrokeKind::Inside,
            );
        }

        let knob_size = 16.0;
        let knob_x = egui::lerp((rect.left() + knob_size * 0.5 + 3.0)..=(rect.right() - knob_size * 0.5 - 3.0), how_on);
        let knob_rect = Rect::from_center_size(egui::pos2(knob_x, rect.center().y), Vec2::splat(knob_size));
        let knob_color = if *on { Color32::WHITE } else { Color32::from_rgb(180, 185, 195) };
        ui.painter().rect_filled(knob_rect, CornerRadius::ZERO, knob_color);
    }
    response
}

pub fn segmented_pills(ui: &mut Ui, options: &[&str], selected_index: usize, tokens: &ShellTokens) -> Option<usize> {
    let mut newly_selected = None;
    Frame::new()
        .fill(tokens.field_fill)
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0, tokens.field_border))
        .inner_margin(egui::Margin::symmetric(2, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (idx, label) in options.iter().enumerate() {
                    let is_active = idx == selected_index;
                    let (fill, text_color) = if is_active {
                        (tokens.accent, tokens.window_bg)
                    } else {
                        (Color32::TRANSPARENT, tokens.text_secondary)
                    };
                    let btn = egui::Button::new(RichText::new(*label).size(12.0).strong().color(text_color))
                        .fill(fill)
                        .corner_radius(CornerRadius::same(12))
                        .min_size(Vec2::new(42.0, 24.0));
                    if ui.add(btn).clicked() && !is_active {
                        newly_selected = Some(idx);
                    }
                }
            });
        });
    newly_selected
}

pub fn hotkey_badge(ui: &mut Ui, key: &str, tokens: &ShellTokens) {
    Frame::new()
        .fill(tokens.field_fill)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, tokens.field_border))
        .inner_margin(egui::Margin::symmetric(14, 6))
        .show(ui, |ui| {
            ui.label(RichText::new(key).size(12.5).strong().color(tokens.text_primary));
        });
}

pub fn setting_card<R>(
    ui: &mut Ui,
    tokens: &ShellTokens,
    title: &str,
    subtitle: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::new()
        .fill(tokens.card_fill)
        .stroke(Stroke::new(1.0, tokens.field_border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(20, 18))
        .show(ui, |ui| {
            let inner_w = ui.available_width();
            if inner_w.is_finite() && inner_w > 0.0 {
                ui.set_width(inner_w);
            }
            ui.vertical(|ui| {
                if !title.is_empty() {
                    ui.label(RichText::new(title).size(16.0).strong().color(tokens.text_primary));
                    if !subtitle.is_empty() {
                        ui.add_space(2.0);
                        ui.label(RichText::new(subtitle).size(typography::SECONDARY).color(tokens.text_secondary));
                    }
                    ui.add_space(14.0);
                }
                add(ui)
            }).inner
        })
        .inner
}

pub fn setting_row<R>(
    ui: &mut Ui,
    tokens: &ShellTokens,
    title: &str,
    subtitle: &str,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let full_w = ui.available_width();
    let min_h = if subtitle.is_empty() { 34.0 } else { 44.0 };
    let (row_rect, _resp) = ui.allocate_exact_size(
        Vec2::new(full_w, min_h),
        egui::Sense::hover(),
    );

    let control_box_w = 260.0f32.min(full_w * 0.45);
    let text_w = (full_w - control_box_w - 16.0).max(140.0);
    let text_rect = Rect::from_min_size(row_rect.min, Vec2::new(text_w, row_rect.height()));

    let mut text_ui = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
    text_ui.vertical(|ui| {
        ui.label(RichText::new(title).size(14.0).strong().color(tokens.text_primary));
        if !subtitle.is_empty() {
            ui.add_space(2.0);
            ui.label(RichText::new(subtitle).size(12.0).color(tokens.text_secondary));
        }
    });

    let control_rect = Rect::from_min_max(
        egui::pos2(row_rect.max.x - control_box_w, row_rect.min.y),
        row_rect.max,
    );
    let mut ctrl_ui = ui.new_child(egui::UiBuilder::new().max_rect(control_rect));
    let res = ctrl_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        add_control(ui)
    }).inner;

    ui.add_space(14.0);
    res
}

pub fn truncate_text_exact(painter: &egui::Painter, text: &str, font: egui::FontId, max_width: f32) -> String {
    if max_width <= 8.0 {
        return String::new();
    }
    let full_w = painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
    if full_w <= max_width {
        return text.to_string();
    }
    let mut truncated = text.to_string();
    while !truncated.is_empty() {
        truncated.pop();
        let candidate = format!("{}...", truncated);
        let w = painter.layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE).size().x;
        if w <= max_width {
            return candidate;
        }
    }
    String::new()
}

pub fn paint_modal_card(ui: &Ui, rect: Rect, radius: u8, tokens: &ShellTokens) {
    let shadow_col = if tokens.is_light_mode {
        Color32::from_rgba_unmultiplied(0, 0, 0, 26)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 110)
    };
    ui.painter().rect_filled(
        rect.expand(3.0),
        CornerRadius::same(radius.saturating_add(3)),
        shadow_col,
    );
    ui.painter().rect(
        rect,
        CornerRadius::same(radius),
        tokens.window_bg,
        Stroke::new(1.0, tokens.card_border),
        egui::StrokeKind::Inside,
    );
    if !tokens.is_light_mode {
        let inset_x = (radius as f32).min(rect.width() * 0.25);
        ui.painter().hline(
            (rect.left() + inset_x)..=(rect.right() - inset_x),
            rect.top() + 1.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
        );
    }
}

pub fn modal_close_button(ui: &mut Ui, id: egui::Id, tokens: &ShellTokens) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let anim = ui
        .ctx()
        .animate_bool_with_time(id.with("close_hov"), resp.hovered(), 0.12);
    if anim > 0.01 {
        let fill = Color32::from_rgba_unmultiplied(
            tokens.hover_fill.r(),
            tokens.hover_fill.g(),
            tokens.hover_fill.b(),
            ((tokens.hover_fill.a().max(32) as f32) * anim).round() as u8,
        );
        ui.painter().rect(
            rect,
            CornerRadius::same(9),
            fill,
            Stroke::new(1.0, tokens.divider),
            egui::StrokeKind::Inside,
        );
    }
    let ico_col = if resp.hovered() {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let ico_rect = Rect::from_center_size(rect.center(), egui::vec2(13.0, 13.0));
    crate::cnx_kit::draw_cnx_icon(
        ui.painter(),
        ico_rect,
        crate::cnx_kit::CnxIcon::CloseX,
        ico_col,
        1.7,
    );
    resp
}

pub fn modal_text_input(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut String,
    hint: &str,
    width: f32,
    height: f32,
    tokens: &ShellTokens,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let has_focus = ui.memory(|m| m.has_focus(id));
    let pointer_in = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| rect.contains(p));

    if has_focus {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(11),
            Stroke::new(2.0, tokens.accent.gamma_multiply(0.28)),
            egui::StrokeKind::Outside,
        );
    }
    let border_col = if has_focus {
        tokens.accent
    } else if pointer_in {
        tokens.divider_strong
    } else {
        tokens.card_border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        tokens.field_fill,
        Stroke::new(if has_focus { 1.4 } else { 1.0 }, border_col),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink2(egui::vec2(11.0, 4.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text_tertiary);
    child.add_sized(
        inner.size(),
        egui::TextEdit::singleline(value)
            .id(id)
            .hint_text(RichText::new(hint).color(tokens.text_tertiary))
            .font(crate::cnx_theme::font_outfit_regular(13.0))
            .text_color(tokens.text_primary)
            .margin(egui::Margin::ZERO)
            .align(egui::Align2::LEFT_CENTER)
            .frame(egui::Frame::NONE),
    )
}

pub fn modal_checkbox_pill(
    ui: &mut Ui,
    _id: egui::Id,
    checked: &mut bool,
    label: &str,
    tokens: &ShellTokens,
) -> bool {
    let font = crate::cnx_theme::font_outfit_medium(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.text_primary);
    let h = 28.0;
    let w = (galley.size().x + 34.0).ceil();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut changed = false;
    if resp.clicked() {
        *checked = !*checked;
        changed = true;
    }

    let bg = if *checked {
        tokens.accent.gamma_multiply(if resp.hovered() { 0.22 } else { 0.15 })
    } else if resp.hovered() {
        tokens.hover_fill
    } else {
        tokens.control_track
    };
    let border = if *checked {
        tokens.accent.gamma_multiply(0.55)
    } else if resp.hovered() {
        tokens.divider_strong
    } else {
        tokens.card_border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );

    let box_rect = Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::vec2(14.0, 14.0),
    );
    if *checked {
        ui.painter()
            .rect_filled(box_rect, CornerRadius::same(4), tokens.accent);
        let check_r = Rect::from_center_size(box_rect.center(), egui::vec2(9.5, 9.5));
        crate::cnx_kit::draw_cnx_icon(
            ui.painter(),
            check_r,
            crate::cnx_kit::CnxIcon::Check,
            crate::ui_kit::contrast_on_accent(tokens.accent),
            1.8,
        );
    } else {
        ui.painter().rect(
            box_rect,
            CornerRadius::same(4),
            tokens.field_fill,
            Stroke::new(1.0, tokens.divider_strong),
            egui::StrokeKind::Inside,
        );
    }

    let text_col = if *checked {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    ui.painter().text(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        text_col,
    );
    changed
}

pub fn apply_slim_dark_scrollbar_style(style: &mut egui::Style) {
    let mut scroll = egui::style::ScrollStyle::floating();
    scroll.bar_width = 6.0;
    scroll.bar_inner_margin = 2.0;
    scroll.bar_outer_margin = 2.0;
    scroll.handle_min_length = 24.0;
    scroll.foreground_color = false;
    style.spacing.scroll = scroll;
    style.visuals.extreme_bg_color = Color32::TRANSPARENT;
}

pub(crate) fn paint_arke_vscrollbar<R>(
    ui: &mut Ui,
    out: &mut egui::scroll_area::ScrollAreaOutput<R>,
) {
    let viewport_h = out.inner_rect.height();
    let content_h = out.content_size.y;
    let max_offset = (content_h - viewport_h).max(0.0);
    if max_offset <= 0.5 || viewport_h <= 0.5 {
        return;
    }

    let gutter_w = 12.0;
    let track_rect = Rect::from_min_max(
        egui::pos2(out.inner_rect.right() - gutter_w, out.inner_rect.top() + 2.0),
        egui::pos2(out.inner_rect.right(), out.inner_rect.bottom() - 2.0),
    );
    let track_h = track_rect.height().max(1.0);
    let thumb_len = (track_h * (viewport_h / content_h)).max(24.0).min(track_h);
    let room = (track_h - thumb_len).max(1.0);
    let cur_y = out.state.clamped_offset().y;
    let progress = (cur_y / max_offset).clamp(0.0, 1.0);
    let mut thumb_start = track_rect.top() + room * progress;
    let hit_rect = Rect::from_min_max(
        egui::pos2(track_rect.left(), thumb_start),
        egui::pos2(track_rect.right(), thumb_start + thumb_len),
    );

    let bar_id = out.id.with("arke_vscroll_bar");
    let drag_anchor_id = out.id.with("arke_vscroll_anchor");
    let set_y_id = out.id.with("arke_set_y");
    let resp = ui.interact(track_rect, bar_id, egui::Sense::click_and_drag());
    let pointer = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));

    if resp.drag_started() {
        if let Some(pos) = pointer {
            if hit_rect.contains(pos) {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(drag_anchor_id, pos.y - thumb_start));
            } else {
                let anchor = thumb_len * 0.5;
                ui.ctx().data_mut(|d| d.insert_temp(drag_anchor_id, anchor));
                let new_prog = ((pos.y - anchor - track_rect.top()) / room).clamp(0.0, 1.0);
                ui.ctx()
                    .data_mut(|d| d.insert_temp(set_y_id, max_offset * new_prog));
                ui.ctx().request_repaint();
                thumb_start = track_rect.top() + room * new_prog;
            }
        }
    } else if resp.dragged() {
        if let Some(pos) = pointer {
            let anchor: f32 = ui
                .ctx()
                .data(|d| d.get_temp(drag_anchor_id))
                .unwrap_or(thumb_len * 0.5);
            let new_prog = ((pos.y - anchor - track_rect.top()) / room).clamp(0.0, 1.0);
            ui.ctx()
                .data_mut(|d| d.insert_temp(set_y_id, max_offset * new_prog));
            ui.ctx().request_repaint();
            thumb_start = track_rect.top() + room * new_prog;
        }
    } else if resp.clicked() {
        if let Some(pos) = pointer {
            if !hit_rect.contains(pos) {
                let dir = if pos.y < thumb_start { -1.0 } else { 1.0 };
                let next_y = (cur_y + dir * viewport_h).clamp(0.0, max_offset);
                ui.ctx().data_mut(|d| d.insert_temp(set_y_id, next_y));
                ui.ctx().request_repaint();
                let new_prog = (next_y / max_offset).clamp(0.0, 1.0);
                thumb_start = track_rect.top() + room * new_prog;
            }
        }
    }

    let is_dragging = resp.dragged();
    let active = is_dragging || pointer.is_some_and(|p| track_rect.contains(p));
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let grow = ui
        .ctx()
        .animate_bool_with_time(out.id.with("arke_sb_grow"), active, 0.12);
    let width = 2.0 + (6.0 - 2.0) * grow;
    let right_edge = track_rect.right() - 2.0;

    let is_light = !ui.visuals().dark_mode;
    if grow > 0.01 {
        let rail_alpha = (if is_light { 14.0 } else { 18.0 } * grow).round() as u8;
        let rail_col = if is_light {
            Color32::from_rgba_unmultiplied(0, 0, 0, rail_alpha)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, rail_alpha)
        };
        let rail_rect = Rect::from_min_max(
            egui::pos2(right_edge - 6.0 - 2.0, track_rect.top()),
            egui::pos2(right_edge + 2.0, track_rect.bottom()),
        );
        ui.painter()
            .rect_filled(rail_rect, CornerRadius::same(5), rail_col);
    }

    let thumb_alpha = (90.0 + (195.0 - 90.0) * grow).round() as u8;
    let thumb_col = if is_light {
        Color32::from_rgba_unmultiplied(40, 44, 52, thumb_alpha)
    } else {
        Color32::from_rgba_unmultiplied(190, 196, 214, thumb_alpha)
    };
    let thumb_rect = Rect::from_min_max(
        egui::pos2(right_edge - width, thumb_start),
        egui::pos2(right_edge, thumb_start + thumb_len),
    );
    let r = (width * 0.5).ceil().max(1.0) as u8;
    ui.painter()
        .rect_filled(thumb_rect, CornerRadius::same(r), thumb_col);
}

pub const ARKE_ANIM_SECS: f64 = 0.18;
pub const ARKE_SLIDE_NUDGE: f32 = 4.0;

pub fn arke_ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(5)
}

#[derive(Clone)]
struct ArkeCueState<K> {
    key: K,
    started_at: Option<std::time::Instant>,
}

pub fn arke_cue_transition<K: PartialEq + Clone + Send + Sync + 'static>(
    ui: &egui::Ui,
    id: egui::Id,
    key: K,
    reduce_motion: bool,
) -> (f32, f32) {
    if reduce_motion {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id,
                ArkeCueState {
                    key,
                    started_at: None,
                },
            )
        });
        return (1.0, 0.0);
    }

    let now = std::time::Instant::now();
    let prev = ui.ctx().data(|d| d.get_temp::<ArkeCueState<K>>(id));
    let mut state = match prev {
        Some(mut s) => {
            if s.key != key {
                s.key = key;
                s.started_at = Some(now);
            }
            s
        }
        None => ArkeCueState {
            key,
            started_at: None,
        },
    };

    let (opacity, dy) = if let Some(started) = state.started_at {
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        if elapsed < ARKE_ANIM_SECS {
            let raw = (elapsed / ARKE_ANIM_SECS) as f32;
            let eased = arke_ease_out(raw);
            ui.ctx().request_repaint();
            (eased.clamp(0.02, 1.0), ARKE_SLIDE_NUDGE * (1.0 - eased))
        } else {
            state.started_at = None;
            (1.0, 0.0)
        }
    } else {
        (1.0, 0.0)
    };

    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    (opacity, dy)
}

#[derive(Clone)]
struct ArkeGlideState<K> {
    key: Option<K>,
    last_rect: Option<Rect>,
    anim: Option<(Rect, Rect, std::time::Instant)>,
}

/// Arrow-key stepping for a focused tab strip: Right/Down moves to the
/// next slot, Left/Up wraps to the previous one. Returns the new index
/// when a step key was pressed this frame.
pub fn arke_tab_step_index(ui: &egui::Ui, focused: bool, idx: usize, len: usize) -> Option<usize> {
    if !focused || len == 0 {
        return None;
    }
    if ui.input(|i| i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowDown)) {
        Some((idx + 1) % len)
    } else if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowUp)) {
        Some((idx + len - 1) % len)
    } else {
        None
    }
}

pub fn arke_glide_rect<K: PartialEq + Clone + Send + Sync + 'static>(
    ui: &egui::Ui,
    id: egui::Id,
    active_key: Option<K>,
    target_rect: Option<Rect>,
    reduce_motion: bool,
) -> Option<Rect> {
    let (Some(key), Some(target)) = (active_key, target_rect) else {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id,
                ArkeGlideState::<K> {
                    key: None,
                    last_rect: None,
                    anim: None,
                },
            )
        });
        return None;
    };

    if reduce_motion {
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id,
                ArkeGlideState {
                    key: Some(key),
                    last_rect: Some(target),
                    anim: None,
                },
            )
        });
        return Some(target);
    }

    let now = std::time::Instant::now();
    let prev = ui.ctx().data(|d| d.get_temp::<ArkeGlideState<K>>(id));
    let mut state = match prev {
        Some(mut s) => {
            if s.key.as_ref() != Some(&key) {
                if let (Some(_old_key), Some(from_rect)) = (&s.key, s.last_rect) {
                    s.anim = Some((from_rect, target, now));
                } else {
                    s.anim = None;
                }
                s.key = Some(key);
            } else if let Some((from_rect, ref mut to_rect, started)) = s.anim {
                *to_rect = target;
                let _ = (from_rect, started);
            }
            s
        }
        None => ArkeGlideState {
            key: Some(key),
            last_rect: Some(target),
            anim: None,
        },
    };

    let current = if let Some((from_rect, to_rect, started)) = state.anim {
        let elapsed = now.saturating_duration_since(started).as_secs_f64();
        if elapsed < ARKE_ANIM_SECS {
            let t = arke_ease_out((elapsed / ARKE_ANIM_SECS) as f32);
            ui.ctx().request_repaint();
            Rect::from_min_max(from_rect.min.lerp(to_rect.min, t), from_rect.max.lerp(to_rect.max, t))
        } else {
            state.anim = None;
            target
        }
    } else {
        target
    };

    state.last_rect = Some(current);
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arke_ease_out_is_monotonic_and_bounded() {
        assert!((arke_ease_out(-0.5) - 0.0).abs() < 1e-6);
        assert!((arke_ease_out(0.0) - 0.0).abs() < 1e-6);
        assert!((arke_ease_out(1.0) - 1.0).abs() < 1e-6);
        assert!((arke_ease_out(1.5) - 1.0).abs() < 1e-6);
        let mid = arke_ease_out(0.5);
        assert!(mid > 0.9 && mid < 1.0, "quintic ease-out at 0.5 should be ~0.96875, got {mid}");
        assert!(arke_ease_out(0.2) < arke_ease_out(0.4));
        assert!(arke_ease_out(0.4) < arke_ease_out(0.8));
    }
}

pub fn slim_vscroll<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let set_y_id = ui.make_persistent_id(&id_salt).with("arke_set_y");
    let mut area = egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(y) = ui.ctx().data_mut(|d| d.remove_temp::<f32>(set_y_id)) {
        area = area.vertical_scroll_offset(y);
    }
    let mut out = area.show(ui, |inner_ui| add_contents(inner_ui));
    paint_arke_vscrollbar(ui, &mut out);
    out
}

pub fn slim_vscroll_rows<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    row_height_sans_spacing: f32,
    total_rows: usize,
    add_contents: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let set_y_id = ui.make_persistent_id(&id_salt).with("arke_set_y");
    let mut area = egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(y) = ui.ctx().data_mut(|d| d.remove_temp::<f32>(set_y_id)) {
        area = area.vertical_scroll_offset(y);
    }
    let mut out = area.show_rows(ui, row_height_sans_spacing, total_rows, |inner_ui, range| {
        add_contents(inner_ui, range)
    });
    paint_arke_vscrollbar(ui, &mut out);
    out
}

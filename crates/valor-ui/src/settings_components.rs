
use crate::icons::IconRegistry;
use crate::shell_tokens::ShellTokens;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Key,
    Layout, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use std::ops::RangeInclusive;

pub const CARD_RADIUS: u8 = 18;
pub const CONTROL_RADIUS: u8 = 11;
pub const TRACK_RADIUS: u8 = 12;
pub const MIN_HIT_TARGET: f32 = 40.0;
pub const ROW_PAD_Y: f32 = 12.0;
pub const ROW_PAD_X: f32 = 18.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Default,
    Primary,
    Danger,
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeOption {
    pub id: &'static str,
    pub name: &'static str,
    pub bg: Color32,
    pub accent: Color32,
}

pub fn paint_focus_ring(ui: &Ui, rect: Rect, radius: u8, accent: Color32) {
    ui.painter().rect_stroke(
        rect.expand(2.0),
        CornerRadius::same(radius.saturating_add(2)),
        Stroke::new(2.0, accent),
        StrokeKind::Outside,
    );
}

fn activated_by_keyboard(ui: &Ui, resp: &Response) -> bool {
    resp.has_focus()
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter))
}

pub fn highlighted_layout_job(
    text: &str,
    query: &str,
    font: FontId,
    color: Color32,
    tokens: &ShellTokens,
    wrap_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width.max(40.0);

    let q = query.trim();
    if q.is_empty() {
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: font,
                color,
                ..Default::default()
            },
        );
        return job;
    }

    let lower_text = text.to_lowercase();
    let lower_q = q.to_lowercase();
    let highlight_bg = Color32::from_rgba_unmultiplied(
        tokens.accent.r(),
        tokens.accent.g(),
        tokens.accent.b(),
        72,
    );

    let mut pos = 0;
    while let Some(rel_idx) = lower_text[pos..].find(&lower_q) {
        let start = pos + rel_idx;
        let end = (start + lower_q.len()).min(text.len());
        if start > pos && text.is_char_boundary(pos) && text.is_char_boundary(start) {
            job.append(
                &text[pos..start],
                0.0,
                egui::TextFormat {
                    font_id: font.clone(),
                    color,
                    ..Default::default()
                },
            );
        }
        if text.is_char_boundary(start) && text.is_char_boundary(end) {
            job.append(
                &text[start..end],
                0.0,
                egui::TextFormat {
                    font_id: font.clone(),
                    color: tokens.text_primary,
                    background: highlight_bg,
                    ..Default::default()
                },
            );
        }
        pos = end.max(pos + 1);
        if pos >= text.len() {
            break;
        }
    }
    if pos < text.len() && text.is_char_boundary(pos) {
        job.append(
            &text[pos..],
            0.0,
            egui::TextFormat {
                font_id: font,
                color,
                ..Default::default()
            },
        );
    }
    job
}

pub fn section_card<R>(ui: &mut Ui, tokens: &ShellTokens, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(tokens.card_fill)
        .stroke(Stroke::new(1.0, tokens.card_border))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(egui::Margin::ZERO)
        .show(ui, |ui| {
            let w = ui.available_width();
            if w.is_finite() && w > 0.0 {
                ui.set_width(w);
                ui.set_max_width(w);
            }
            ui.vertical(|ui| {
                if w.is_finite() && w > 0.0 {
                    ui.set_width(w);
                    ui.set_max_width(w);
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                add(ui)
            })
            .inner
        })
        .inner
}

pub fn row_divider(ui: &mut Ui, tokens: &ShellTokens) {
    let w = ui.available_width().max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    let y = crate::layout::snap_to_pixel(rect.center().y, ui.ctx().pixels_per_point());
    ui.painter().hline(
        (rect.min.x + ROW_PAD_X)..=(rect.max.x - ROW_PAD_X),
        y,
        Stroke::new(1.0, tokens.row_divider),
    );
}

pub fn setting_row<R>(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    description: &str,
    search_query: &str,
    stack_control: bool,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let avail_w = ui.available_width();
    let full_w = if avail_w.is_finite() && avail_w > 0.0 {
        avail_w
    } else {
        ui.clip_rect().width().max(220.0)
    };
    let inner_w = (full_w - ROW_PAD_X * 2.0).max(160.0);
    // Stack when the right-hand control needs the full row width. The old
    // 520px threshold let a 250px field + Paste button (or a 200px field +
    // Connected chip) share a row with the label column, spilling past the
    // card edge — that was the Integrations tab rendering out of bounds.
    let should_stack = stack_control || inner_w < 640.0;

    Frame::new()
        .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            if should_stack {
                ui.vertical(|ui| {
                    ui.set_width(inner_w);
                    render_row_text(ui, tokens, label, description, search_query, inner_w);
                    ui.add_space(12.0);
                    // horizontal_wrapped inside the clamped width: controls
                    // wrap onto the next line instead of overflowing.
                    ui.horizontal_wrapped(|ui| add_control(ui)).inner
                })
                .inner
            } else {
                let left_w = (inner_w * 0.40).clamp(180.0, 300.0);
                let gap = 16.0_f32;
                let right_w = (inner_w - left_w - gap).max(160.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(left_w);
                            ui.set_max_width(left_w);
                            render_row_text(ui, tokens, label, description, search_query, left_w);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(right_w, 0.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_width(right_w);
                            ui.set_max_width(right_w);
                            add_control(ui)
                        },
                    )
                    .inner
                })
                .inner
            }
        })
        .inner
}

pub fn setting_row_colored<R>(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    description: &str,
    search_query: &str,
    stack_control: bool,
    label_color: Color32,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let avail_w = ui.available_width();
    let full_w = if avail_w.is_finite() && avail_w > 0.0 { avail_w } else { ui.clip_rect().width().max(220.0) };
    let inner_w = (full_w - ROW_PAD_X * 2.0).max(160.0);
    let should_stack = stack_control || inner_w < 640.0;
    Frame::new()
        .inner_margin(egui::Margin::symmetric(ROW_PAD_X as i8, ROW_PAD_Y as i8))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            if should_stack {
                ui.vertical(|ui| {
                    ui.set_width(inner_w);
                    render_row_text_colored(ui, tokens, label, description, search_query, inner_w, label_color);
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| add_control(ui)).inner
                })
                .inner
            } else {
                let left_w = (inner_w * 0.40).clamp(180.0, 300.0);
                let gap = 16.0_f32;
                let right_w = (inner_w - left_w - gap).max(160.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(left_w);
                        ui.set_max_width(left_w);
                        render_row_text_colored(ui, tokens, label, description, search_query, left_w, label_color);
                    });
                    ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::right_to_left(Align::Center), |ui| {
                        ui.set_width(right_w);
                        ui.set_max_width(right_w);
                        add_control(ui)
                    })
                    .inner
                })
                .inner
            }
        })
        .inner
}

fn render_row_text(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    description: &str,
    search_query: &str,
    max_w: f32,
) {
    render_row_text_colored(ui, tokens, label, description, search_query, max_w, tokens.text_primary);
}

fn render_row_text_colored(
    ui: &mut Ui,
    tokens: &ShellTokens,
    label: &str,
    description: &str,
    search_query: &str,
    max_w: f32,
    label_color: Color32,
) {
    let label_job = highlighted_layout_job(
        label,
        search_query,
        FontId::new(15.0, FontFamily::Proportional),
        label_color,
        tokens,
        max_w,
    );
    let label_galley = ui.ctx().fonts_mut(|f| f.layout_job(label_job));
    ui.add(egui::Label::new(label_galley).selectable(false));

    if !description.is_empty() {
        ui.add_space(4.0);
        let desc_job = highlighted_layout_job(
            description,
            search_query,
            FontId::new(13.0, FontFamily::Proportional),
            tokens.text_secondary,
            tokens,
            max_w,
        );
        ui.add(egui::Label::new(desc_job).selectable(false));
    }
}

pub fn segmented_control(
    ui: &mut Ui,
    id: egui::Id,
    options: &[&str],
    selected_idx: &mut usize,
    tokens: &ShellTokens,
) -> bool {
    if options.is_empty() {
        return false;
    }
    let pad = 4.0_f32;
    let gap = 4.0_f32;
    let seg_h = 32.0_f32;
    let seg_pad_x = 14.0_f32;

    let max_label_w: f32 = options
        .iter()
        .map(|opt| {
            ui.painter()
                .layout_no_wrap(
                    (*opt).to_string(),
                    FontId::new(13.0, FontFamily::Proportional),
                    tokens.text_primary,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    let uniform_w = (max_label_w + seg_pad_x * 2.0).max(60.0);
    let widths: Vec<f32> = vec![uniform_w; options.len()];

    let total_w: f32 =
        pad * 2.0 + uniform_w * options.len() as f32 + gap * (options.len().saturating_sub(1) as f32);

    let mut changed = false;

    if total_w <= ui.available_width() + 2.0 {
        let track_h = seg_h + pad * 2.0;
        let (track_rect, _) = ui.allocate_exact_size(vec2(total_w, track_h), Sense::hover());
        ui.painter().rect(
            track_rect,
            CornerRadius::same(10),
            tokens.control_track,
            Stroke::new(1.0, tokens.card_border),
            StrokeKind::Inside,
        );

        let mut x = track_rect.min.x + pad;
        let mut seg_resps = Vec::with_capacity(options.len());
        for (idx, (opt, seg_w)) in options.iter().zip(widths.iter()).enumerate() {
            let active = idx == *selected_idx;
            let visual_rect =
                Rect::from_min_size(pos2(x, track_rect.min.y + pad), vec2(*seg_w, seg_h));
            let hit_rect =
                Rect::from_min_size(pos2(x, track_rect.min.y + 2.0), vec2(*seg_w, 40.0));
            let resp = ui.interact(hit_rect, id.with(("seg", idx)), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *opt)
            });

            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if active {
                ui.painter().rect_filled(
                    visual_rect,
                    CornerRadius::same(8),
                    tokens.accent,
                );
            } else if resp.hovered() {
                ui.painter().rect_filled(
                    visual_rect,
                    CornerRadius::same(8),
                    tokens.hover_fill,
                );
            }
            if resp.has_focus() {
                paint_focus_ring(ui, visual_rect, 8, tokens.accent);
            }

            let fg = if active {
                tokens.text_on_accent
            } else if resp.hovered() {
                tokens.text_primary
            } else {
                tokens.text_secondary
            };
            let font = FontId::new(13.0, FontFamily::Proportional);
            ui.painter()
                .text(visual_rect.center(), Align2::CENTER_CENTER, *opt, font, fg);

            if resp.clicked() || activated_by_keyboard(ui, &resp) {
                if *selected_idx != idx {
                    *selected_idx = idx;
                    changed = true;
                }
            }

            seg_resps.push(resp);
            x += *seg_w + gap;
        }

        if let Some(focused_idx) = seg_resps.iter().position(|r| r.has_focus()) {
            let len = options.len();
            let mut next_idx: Option<usize> = None;
            ui.input(|i| {
                if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowDown) {
                    next_idx = Some((focused_idx + 1) % len);
                } else if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp) {
                    next_idx = Some((focused_idx + len - 1) % len);
                } else if i.key_pressed(Key::Home) {
                    next_idx = Some(0);
                } else if i.key_pressed(Key::End) {
                    next_idx = Some(len - 1);
                }
            });
            if let Some(ni) = next_idx {
                if *selected_idx != ni {
                    *selected_idx = ni;
                    changed = true;
                }
                seg_resps[ni].request_focus();
            }
        }
    } else {
        Frame::new()
            .fill(tokens.control_track)
            .stroke(Stroke::new(1.0, tokens.card_border))
            .corner_radius(CornerRadius::same(TRACK_RADIUS))
            .inner_margin(egui::Margin::same(4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (idx, (opt, seg_w)) in options.iter().zip(widths.iter()).enumerate() {
                        let active = idx == *selected_idx;
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(*seg_w, 40.0), Sense::click());
                        let vis = Rect::from_center_size(r.center(), vec2(*seg_w, 36.0));
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::RadioButton,
                                true,
                                active,
                                *opt,
                            )
                        });
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        if active {
                            ui.painter()
                                .rect_filled(vis, CornerRadius::same(9), tokens.accent);
                        } else if resp.hovered() {
                            ui.painter()
                                .rect_filled(vis, CornerRadius::same(9), tokens.hover_fill);
                        }
                        if resp.has_focus() {
                            paint_focus_ring(ui, vis, 9, tokens.accent);
                        }
                        let fg = if active {
                            tokens.text_on_accent
                        } else {
                            tokens.text_secondary
                        };
                        ui.painter().text(
                            vis.center(),
                            Align2::CENTER_CENTER,
                            *opt,
                            FontId::new(13.0, FontFamily::Proportional),
                            fg,
                        );
                        if resp.clicked() || activated_by_keyboard(ui, &resp) {
                            if *selected_idx != idx {
                                *selected_idx = idx;
                                changed = true;
                            }
                        }
                    }
                });
            });
    }

    changed
}

pub fn toggle(
    ui: &mut Ui,
    id: egui::Id,
    on: &mut bool,
    aria_label: &str,
    tokens: &ShellTokens,
) -> Response {
    let (hit_rect, mut resp) = ui.allocate_exact_size(vec2(48.0, MIN_HIT_TARGET), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() || activated_by_keyboard(ui, &resp) {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, aria_label)
    });

    if ui.is_rect_visible(hit_rect) {
        let anim = ui.ctx().animate_bool_with_time(id, *on, 0.14);
        let pill_rect = Rect::from_center_size(hit_rect.center(), vec2(48.0, 28.0));
        let bg = if *on {
            tokens.accent
        } else if resp.hovered() {
            Color32::from_rgb(0x3B, 0x36, 0x31)
        } else {
            Color32::from_rgb(0x30, 0x2C, 0x28)
        };
        ui.painter().rect_filled(pill_rect, CornerRadius::same(14), bg);
        if !*on {
            ui.painter().rect_stroke(
                pill_rect,
                CornerRadius::same(14),
                Stroke::new(1.0, tokens.divider_strong),
                StrokeKind::Inside,
            );
        }
        if resp.has_focus() {
            paint_focus_ring(ui, pill_rect, 14, tokens.accent);
        }

        let thumb_r = 11.0_f32;
        let min_x = pill_rect.left() + 3.0 + thumb_r;
        let max_x = pill_rect.right() - 3.0 - thumb_r;
        let thumb_x = egui::lerp(min_x..=max_x, anim);
        let thumb_color = if *on {
            Color32::WHITE
        } else {
            Color32::from_rgb(0xD8, 0xD2, 0xCA)
        };
        ui.painter().circle_filled(
            pos2(thumb_x, pill_rect.center().y),
            thumb_r,
            thumb_color,
        );
    }

    resp
}

pub fn percentage_slider(
    ui: &mut Ui,
    id: egui::Id,
    value: &mut i32,
    range: RangeInclusive<i32>,
    aria_label: &str,
    tokens: &ShellTokens,
) -> Response {
    let min_v = *range.start();
    let max_v = *range.end();
    *value = (*value).clamp(min_v, max_v);

    let avail = ui.available_width().max(180.0);
    let label_w = 46.0_f32;
    let track_w = (avail - label_w - 12.0).clamp(120.0, 200.0);
    let total_w = track_w + 12.0 + label_w;

    let mut slider_resp: Option<Response> = None;
    ui.allocate_ui_with_layout(
        vec2(total_w, MIN_HIT_TARGET),
        Layout::left_to_right(Align::Center),
        |ui| {
            let (hit_rect, mut resp) =
                ui.allocate_exact_size(vec2(track_w, MIN_HIT_TARGET), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let thumb_r = 10.0_f32;
            let usable_left = hit_rect.left() + thumb_r;
            let usable_right = hit_rect.right() - thumb_r;
            let usable_w = (usable_right - usable_left).max(1.0);

            if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let t = ((pos.x - usable_left) / usable_w).clamp(0.0, 1.0);
                    let new_val =
                        (min_v as f32 + t * (max_v - min_v) as f32).round() as i32;
                    if new_val != *value {
                        *value = new_val;
                        resp.mark_changed();
                    }
                }
            }

            if resp.has_focus() && !ui.ctx().egui_wants_keyboard_input() {
                let step = ui.input(|i| if i.modifiers.shift { 5 } else { 1 });
                let mut next = *value;
                ui.input(|i| {
                    if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowUp) {
                        next = (*value + step).min(max_v);
                    } else if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowDown) {
                        next = (*value - step).max(min_v);
                    } else if i.key_pressed(Key::Home) {
                        next = min_v;
                    } else if i.key_pressed(Key::End) {
                        next = max_v;
                    }
                });
                if next != *value {
                    *value = next;
                    resp.mark_changed();
                }
            }

            resp.widget_info(|| {
                egui::WidgetInfo::slider(true, *value as f64, &format!("{aria_label} {}%", *value))
            });

            if ui.is_rect_visible(hit_rect) {
                let frac = if max_v > min_v {
                    (*value - min_v) as f32 / (max_v - min_v) as f32
                } else {
                    0.0
                }
                .clamp(0.0, 1.0);
                let thumb_x = usable_left + frac * usable_w;
                let cy = hit_rect.center().y;

                let track_rect = Rect::from_min_max(
                    pos2(hit_rect.left(), cy - 3.0),
                    pos2(hit_rect.right(), cy + 3.0),
                );
                ui.painter().rect(
                    track_rect,
                    CornerRadius::same(3),
                    tokens.control_track,
                    Stroke::new(1.0, tokens.card_border),
                    StrokeKind::Inside,
                );

                let fill_rect = Rect::from_min_max(
                    pos2(hit_rect.left(), cy - 3.0),
                    pos2(thumb_x.max(hit_rect.left() + 6.0), cy + 3.0),
                );
                if frac > 0.0 {
                    ui.painter()
                        .rect_filled(fill_rect, CornerRadius::same(3), tokens.accent);
                }

                let thumb_center = pos2(thumb_x, cy);
                if resp.has_focus() {
                    ui.painter().circle_stroke(
                        thumb_center,
                        thumb_r + 3.5,
                        Stroke::new(2.0, tokens.accent),
                    );
                }
                ui.painter().circle_filled(thumb_center, thumb_r, Color32::WHITE);
                ui.painter().circle_stroke(
                    thumb_center,
                    thumb_r,
                    Stroke::new(1.0, Color32::from_black_alpha(64)),
                );
            }

            ui.add_space(12.0);
            let (lbl_rect, _) = ui.allocate_exact_size(vec2(label_w, MIN_HIT_TARGET), Sense::hover());
            ui.painter().text(
                pos2(lbl_rect.right(), lbl_rect.center().y),
                Align2::RIGHT_CENTER,
                format!("{}%", *value),
                FontId::new(13.5, FontFamily::Proportional),
                tokens.accent,
            );
            let _ = id;
            slider_resp = Some(resp);
        },
    );

    slider_resp.unwrap()
}

pub fn color_swatch_group(
    ui: &mut Ui,
    id: egui::Id,
    swatches: &[(&str, Color32)],
    selected_idx: &mut usize,
    tokens: &ShellTokens,
) -> bool {
    let mut changed = false;
    let mut resps = Vec::with_capacity(swatches.len());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (idx, (name, col)) in swatches.iter().enumerate() {
            let active = *selected_idx == idx;
            let (hit_rect, resp) =
                ui.allocate_exact_size(Vec2::splat(MIN_HIT_TARGET), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, *name)
            });
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let center = hit_rect.center();
            let radius = 16.0_f32;
            ui.painter().circle_filled(center, radius, *col);
            ui.painter().circle_stroke(
                center,
                radius,
                Stroke::new(1.0, Color32::from_white_alpha(45)),
            );

            if active {
                ui.painter().circle_stroke(
                    center,
                    radius + 3.0,
                    Stroke::new(2.0, tokens.accent),
                );
            } else if resp.hovered() {
                ui.painter().circle_stroke(
                    center,
                    radius + 2.5,
                    Stroke::new(1.5, tokens.text_secondary),
                );
            }
            if resp.has_focus() {
                ui.painter().circle_stroke(
                    center,
                    radius + 5.5,
                    Stroke::new(2.0, tokens.accent),
                );
            }

            if resp.clicked() || activated_by_keyboard(ui, &resp) {
                if *selected_idx != idx {
                    *selected_idx = idx;
                    changed = true;
                }
            }
            let r_tip = resp.on_hover_text(*name);
            let _ = id;
            resps.push(r_tip);
        }
    });

    if let Some(focused_idx) = resps.iter().position(|r| r.has_focus()) {
        let len = swatches.len();
        let mut next: Option<usize> = None;
        ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowDown) {
                next = Some((focused_idx + 1) % len);
            } else if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp) {
                next = Some((focused_idx + len - 1) % len);
            }
        });
        if let Some(ni) = next {
            if *selected_idx != ni {
                *selected_idx = ni;
                changed = true;
            }
            resps[ni].request_focus();
        }
    }

    changed
}

pub fn action_button(
    ui: &mut Ui,
    label: &str,
    variant: ButtonVariant,
    tokens: &ShellTokens,
) -> Response {
    let font = FontId::new(13.5, FontFamily::Proportional);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), tokens.text_primary);
    let w = (galley.size().x + 32.0).max(84.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, MIN_HIT_TARGET), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (fill, stroke, fg) = match variant {
        ButtonVariant::Default => (
            if resp.hovered() {
                tokens.hover_fill
            } else {
                tokens.field_fill
            },
            Stroke::new(
                1.0,
                if resp.hovered() {
                    tokens.divider_strong
                } else {
                    tokens.card_border
                },
            ),
            tokens.text_primary,
        ),
        ButtonVariant::Primary => (
            if resp.hovered() {
                tokens.accent_hover
            } else {
                tokens.accent
            },
            Stroke::NONE,
            tokens.text_on_accent,
        ),
        ButtonVariant::Danger => (
            if resp.hovered() {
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

    ui.painter()
        .rect(rect, CornerRadius::same(CONTROL_RADIUS), fill, stroke, StrokeKind::Inside);
    if resp.has_focus() {
        paint_focus_ring(ui, rect, CONTROL_RADIUS, tokens.accent);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);

    resp
}

pub fn folder_row(
    ui: &mut Ui,
    name: &str,
    path: &str,
    excluded: bool,
    tokens: &ShellTokens,
    icons: &IconRegistry,
    add_actions: impl FnOnce(&mut Ui),
) {
    let row_bg = if excluded {
        Color32::from_rgba_unmultiplied(
            tokens.field_fill.r(),
            tokens.field_fill.g(),
            tokens.field_fill.b(),
            135,
        )
    } else {
        tokens.field_fill
    };
    let tile_bg = if excluded {
        tokens.control_track
    } else {
        tokens.active_nav_tint
    };
    let icon_col = if excluded {
        tokens.text_tertiary
    } else {
        tokens.accent
    };
    let title_col = if excluded {
        tokens.text_secondary
    } else {
        tokens.text_primary
    };
    let path_col = if excluded {
        tokens.text_tertiary
    } else {
        tokens.text_secondary
    };

    Frame::new()
        .fill(row_bg)
        .stroke(Stroke::new(1.0, tokens.card_border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_width(w);
            let compact = w < 520.0;

            let paint_tile_and_text = |ui: &mut Ui, text_max_w: f32| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (tile_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                    ui.painter().rect_filled(
                        tile_rect,
                        CornerRadius::same(10),
                        tile_bg,
                    );
                    icons.paint_icon(
                        ui,
                        "folder",
                        Rect::from_center_size(tile_rect.center(), Vec2::splat(20.0)),
                        icon_col,
                    );

                    ui.allocate_ui_with_layout(
                        vec2(text_max_w.max(100.0), 40.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let title_text = if excluded {
                                format!("{name} (Excluded)")
                            } else {
                                name.to_string()
                            };
                            let g_name = crate::ui_kit::layout_single_line_ellipsis(
                                ui.ctx(),
                                &title_text,
                                FontId::new(14.0, FontFamily::Proportional),
                                title_col,
                                text_max_w.max(80.0),
                            );
                            ui.add(egui::Label::new(g_name).selectable(false));

                            let g_path = crate::ui_kit::layout_single_line_ellipsis(
                                ui.ctx(),
                                path,
                                FontId::new(12.5, FontFamily::Proportional),
                                path_col,
                                text_max_w.max(80.0),
                            );
                            ui.add(egui::Label::new(g_path).selectable(false));
                        },
                    );
                });
            };

            if compact {
                ui.vertical(|ui| {
                    paint_tile_and_text(ui, w - 56.0);
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        add_actions(ui);
                    });
                });
            } else {
                let actions_reserve = if excluded { 120.0 } else { 210.0 };
                let left_w = (w - actions_reserve - 12.0).max(160.0);
                let right_w = (w - left_w - 12.0).max(100.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_width(left_w);
                            paint_tile_and_text(ui, left_w - 54.0);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        vec2(right_w, 40.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.set_width(right_w);
                            ui.spacing_mut().item_spacing.x = 8.0;
                            add_actions(ui);
                        },
                    );
                });
            }
        });
}

pub fn theme_card_grid(
    ui: &mut Ui,
    themes: &[ThemeOption],
    selected_id: &str,
    tokens: &ShellTokens,
) -> Option<String> {
    let mut picked: Option<String> = None;
    let avail_w = ui.available_width().max(240.0);
    let cols = if avail_w >= 540.0 { 4 } else { 2 };
    let gap = 10.0_f32;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let card_h = 60.0_f32;

    for (row_idx, row_chunk) in themes.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for theme in row_chunk {
                let active = selected_id == theme.id;
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::RadioButton,
                        true,
                        active,
                        theme.name,
                    )
                });
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }

                let border_stroke = if active {
                    Stroke::new(2.0, tokens.accent)
                } else if resp.hovered() {
                    Stroke::new(1.0, tokens.text_secondary)
                } else {
                    Stroke::new(1.0, tokens.card_border)
                };

                ui.painter().rect(
                    rect,
                    CornerRadius::same(12),
                    theme.bg,
                    border_stroke,
                    StrokeKind::Inside,
                );
                if resp.has_focus() {
                    paint_focus_ring(ui, rect, 12, tokens.accent);
                }

                let name_g = crate::ui_kit::layout_single_line_ellipsis(
                    ui.ctx(),
                    theme.name,
                    FontId::new(13.0, FontFamily::Proportional),
                    crate::ui_kit::contrast_on_accent(theme.bg),
                    card_w - 24.0,
                );
                ui.painter().galley(
                    pos2(rect.left() + 12.0, rect.top() + 14.0),
                    name_g,
                    crate::ui_kit::contrast_on_accent(theme.bg),
                );

                let bar_rect = Rect::from_min_max(
                    pos2(rect.left() + 12.0, rect.bottom() - 18.0),
                    pos2(rect.right() - 12.0, rect.bottom() - 12.0),
                );
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(3), theme.accent);

                if resp.clicked() || activated_by_keyboard(ui, &resp) {
                    picked = Some(theme.id.to_string());
                }
            }
        });
    }

    picked
}

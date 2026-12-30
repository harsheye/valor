use super::*;
use egui::{pos2, vec2};
use tokens::VlcThemeTokens;

fn place(draft: &mut Vec<String>, key: &str, from: Option<usize>, target: Option<usize>) {
    if let Some(i) = from {
        if draft.get(i).is_none_or(|id| id != key) {
            return;
        }
        draft.remove(i);
    }
    if let Some(i) = target {
        if draft.len() < bar::MAX_CUSTOM_CONTROLS {
            draft.insert(i.min(draft.len()), key.to_string());
        }
    }
}

/// The library card is the removal target. The full bottom bar overlay is the insertion target.
pub(super) fn show(
    ui: &mut Ui,
    t: &VlcThemeTokens,
    draft: &mut Vec<String>,
    live: bool,
) -> Option<bool> {
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return Some(false);
    }

    let screen = ui.ctx().content_rect();
    let inline_seek = draft.iter().any(|k| k == "seek");
    let bar_h = if !live {
        0.
    } else if inline_seek {
        54.
    } else {
        108.
    };
    let top_margin = 16.;
    let avail_h = (screen.height() - bar_h - top_margin * 2.).max(260.);
    let width = ui.available_width().min(1048.).min((screen.width() - 32.).max(320.));
    let height = if live { avail_h.min(650.) } else { 650. };

    // Determine drag state early using a persisted temp ID so the card and bar both react cleanly.
    let drag_id = Id::unique("vlc_customize_drag_state");
    let mut active_drag: Option<(String, Option<usize>)> = ui
        .ctx()
        .data(|d| d.get_temp::<Option<(String, Option<usize>)>>(drag_id))
        .flatten();

    let (panel, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter().clone();
    let start = panel.min;

    let pointer_pos = ui.input(|i| i.pointer.interact_pos());
    let pointer_down = ui.input(|i| i.pointer.primary_down());
    let pointer_released = ui.input(|i| i.pointer.primary_released());

    let header_h = 94.;
    let footer_h = 68.;
    let card_r = 14.;

    // Main card background (ToolbarEditor.qml: bgB1)
    p.rect_filled(panel, card_r, t.bg_b1);

    // Header (ToolbarEditor.qml: bgB2, rounded top corners only)
    p.rect_filled(
        Rect::from_min_size(start, vec2(width, header_h)),
        egui::CornerRadius {
            nw: card_r as u8,
            ne: card_r as u8,
            sw: 0,
            se: 0,
        },
        t.bg_b2,
    );

    // Title
    p.text(
        start + vec2(20., 26.),
        Align2::LEFT_CENTER,
        "Customize Player",
        fonts::inter_medium(15.5),
        t.fg_a2,
    );

    // Header right cluster: [Video player | Audio player] [Default Style v] [clone] [new] [del] [X]
    let close_r = Rect::from_center_size(start + vec2(width - 24., 26.), vec2(28., 28.));
    let close_resp = ui
        .interact(close_r, ui.scope_id().with("cust_close"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Close");
    if close_resp.hovered() {
        p.rect_filled(close_r, 6, t.bg_a1);
    }
    icons::draw_svg_icon(
        &p,
        close_r.center(),
        14.,
        if close_resp.hovered() { t.fg_1 } else { t.fg_a2 },
        "close",
    );
    if close_resp.clicked() {
        ui.ctx().data_mut(|d| d.remove::<Option<(String, Option<usize>)>>(drag_id));
        return Some(false);
    }

    if width >= 720. {
        // Profile action icons (clone / new / delete)
        let mut ix = width - 58.;
        for (id_s, icon_name, tip) in [
            ("cust_del", "remove", "Reset layout"),
            ("cust_new", "add", "Add default controls"),
            ("cust_clone", "copy", "Copy layout"),
        ] {
            let ir = Rect::from_center_size(start + vec2(ix, 26.), vec2(26., 26.));
            let resp = ui
                .interact(ir, ui.scope_id().with(id_s), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tip);
            if resp.hovered() {
                p.rect_filled(ir, 6, t.bg_a1);
            }
            icons::draw_svg_icon(
                &p,
                ir.center(),
                15.,
                if resp.hovered() { t.fg_1 } else { t.fg_a3 },
                icon_name,
            );
            if resp.clicked() && id_s == "cust_del" {
                *draft = bar::default_custom_controls();
            }
            ix -= 30.;
        }

        // Profile dropdown pill ("Default Style")
        let drop_r = Rect::from_center_size(start + vec2(ix - 74., 26.), vec2(152., 30.));
        p.rect(
            drop_r,
            6,
            t.bg_b1,
            Stroke::new(1., t.divider_bright),
            StrokeKind::Inside,
        );
        p.text(
            drop_r.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            "Default Style",
            fonts::inter_regular(12.5),
            t.fg_a2,
        );
        icons::draw_svg_icon(
            &p,
            drop_r.right_center() - vec2(14., 0.),
            12.,
            t.fg_a3,
            "chevron-down",
        );

        // Segmented Video player / Audio player tabs
        let tab_id = Id::unique("vlc_customize_player_tab");
        let mut is_audio = ui.ctx().data(|d| d.get_temp::<bool>(tab_id)).unwrap_or(false);
        let tabs_r = Rect::from_center_size(start + vec2(drop_r.left() - start.x - 102., 26.), vec2(184., 30.));
        p.rect_filled(tabs_r, 6, t.bg_b1);
        for (idx, lbl) in [(false, "Video player"), (true, "Audio player")] {
            let tr = Rect::from_min_size(
                tabs_r.min + vec2(if idx { 92. } else { 2. }, 2.),
                vec2(90., 26.),
            );
            let selected = is_audio == idx;
            let resp = ui
                .interact(tr, ui.scope_id().with(lbl), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if selected {
                p.rect_filled(tr, 5, t.accent_main);
            } else if resp.hovered() {
                p.rect_filled(tr, 5, t.bg_a1);
            }
            p.text(
                tr.center(),
                Align2::CENTER_CENTER,
                lbl,
                fonts::inter_medium(12.),
                if selected { Color32::WHITE } else { t.fg_a2 },
            );
            if resp.clicked() {
                is_audio = idx;
                ui.ctx().data_mut(|d| d.insert_temp(tab_id, is_audio));
            }
        }
    }

    // Helper subtitle (ToolbarEditor.qml)
    p.text(
        start + vec2(20., 66.),
        Align2::LEFT_CENTER,
        "Drag items around and out of the box below to re-order them. Drag items into the box to remove them from the player.",
        fonts::inter_regular(13.),
        t.fg_a3,
    );

    // Subtle divider under header
    p.hline(
        start.x..=panel.right(),
        start.y + header_h,
        Stroke::new(1., t.divider_dim),
    );

    // Grid body (ToolbarEditorButtonList.qml: cellWidth 110, cellHeight 120, dashed boxes)
    let grid = Rect::from_min_max(
        start + vec2(0., header_h + 1.),
        panel.max - vec2(0., footer_h),
    );
    let dragging_from_bar_over_card = active_drag
        .as_ref()
        .is_some_and(|(_, from)| from.is_some())
        && pointer_pos.is_some_and(|pos| grid.contains(pos));

    if dragging_from_bar_over_card {
        p.rect_filled(grid, 0, Color32::from_rgba_unmultiplied(t.accent_main.r(), t.accent_main.g(), t.accent_main.b(), 28));
    }

    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(grid));
    child.set_clip_rect(grid);
    let mut new_drag: Option<(String, Option<usize>)> = None;

    egui::ScrollArea::vertical()
        .id_salt("vlc_customize_palette_scroll")
        .max_height(grid.height())
        .show(&mut child, |ui| {
            let pad_x = 34.;
            let pad_y = 26.;
            let cell_w = 110.;
            let cell_h = 116.;
            let cols = (((width - pad_x * 2.) / cell_w).floor() as usize).clamp(1, 9);
            let rows = bar::ALL_CUSTOM_CONTROLS.len().div_ceil(cols);
            let (r, _) = ui.allocate_exact_size(
                vec2(width, pad_y * 2. + rows as f32 * cell_h),
                Sense::hover(),
            );
            let row_offset_x = ((width - (cols as f32 * cell_w)) * 0.5).max(pad_x);

            for (i, &(key, text, icon, size)) in bar::ALL_CUSTOM_CONTROLS.iter().enumerate() {
                let col = i % cols;
                let row = i / cols;
                let origin = r.min + vec2(row_offset_x + col as f32 * cell_w, pad_y + row as f32 * cell_h);
                let tile = Rect::from_min_size(origin, vec2(86., 94.));
                let is_placed = draft.iter().any(|k| k == key);
                let resp = ui
                    .interact(tile, ui.scope_id().with(("tile", key)), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::Grab);

                let box_w = if key == "spacer" || key == "divider" { 26. } else { 34. };
                let box_r = Rect::from_center_size(origin + vec2(43., 19.), vec2(box_w, 34.));
                let hot = resp.hovered() && active_drag.is_none();

                if hot {
                    ui.painter().rect_filled(box_r, 4, t.bg_a1);
                } else if is_placed {
                    ui.painter().rect_filled(
                        box_r,
                        4,
                        Color32::from_rgba_unmultiplied(t.accent_main.r(), t.accent_main.g(), t.accent_main.b(), 26),
                    );
                }
                let frame_col = if is_placed {
                    t.accent_main
                } else if hot {
                    t.fg_a2
                } else {
                    t.fg_a3
                };
                crate::design_tokens::paint_dashed_border(
                    ui.painter(),
                    box_r,
                    4.,
                    3.5,
                    Stroke::new(1., frame_col),
                );

                // Icon inside dashed frame (Spacer is blank, Divider is vertical line, Thumbnail is square)
                let icon_col = if is_placed {
                    t.accent_main
                } else if hot {
                    t.fg_1
                } else {
                    t.fg_a2
                };
                match key {
                    "spacer" => {}
                    "divider" => {
                        ui.painter().line_segment(
                            [box_r.center() - vec2(0., 8.), box_r.center() + vec2(0., 8.)],
                            Stroke::new(1.2, icon_col),
                        );
                    }
                    "thumbnail" => {
                        ui.painter().rect_filled(
                            Rect::from_center_size(box_r.center(), vec2(18., 18.)),
                            2,
                            t.fg_a3.gamma_multiply(0.55),
                        );
                    }
                    _ => {
                        icons::draw_svg_icon(
                            ui.painter(),
                            box_r.center(),
                            size.min(20.),
                            icon_col,
                            icon,
                        );
                    }
                }

                // Centered 2-line label underneath
                let clean_text = text.replace("  ", " ");
                let galley = ui.painter().layout(
                    clean_text,
                    fonts::inter_regular(12.5),
                    if hot { t.fg_1 } else { t.fg_a2 },
                    96.,
                );
                for line in &galley.rows {
                    ui.painter().text(
                        origin + vec2(43., 48. + line.pos.y),
                        Align2::CENTER_TOP,
                        line.text(),
                        fonts::inter_regular(12.5),
                        if hot { t.fg_1 } else { t.fg_a2 },
                    );
                }

                if resp.clicked() {
                    if let Some(index) = draft.iter().position(|s| s == key) {
                        draft.remove(index);
                    } else {
                        place(draft, key, None, Some(draft.len()));
                    }
                }
                if resp.drag_started() || (resp.dragged() && active_drag.is_none()) {
                    new_drag = Some((key.to_owned(), None));
                }
            }
        });

    // Footer: Cancel (left) and Save (right, primary accent orange)
    let footer_y = panel.bottom() - footer_h;
    p.hline(
        start.x..=panel.right(),
        footer_y,
        Stroke::new(1., t.divider_dim),
    );
    let cancel_r = Rect::from_min_size(pos2(start.x + 20., footer_y + 18.), vec2(84., 32.));
    let save_r = Rect::from_min_size(pos2(panel.right() - 104., footer_y + 18.), vec2(84., 32.));
    for (save, r, label) in [(false, cancel_r, "Cancel"), (true, save_r, "Save")] {
        let resp = ui
            .interact(r, ui.scope_id().with(("footer", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let fill = if save {
            if resp.hovered() { t.accent_main.gamma_multiply(0.9) } else { t.accent_main }
        } else if resp.hovered() {
            t.bg_a1
        } else {
            t.bg_a3
        };
        p.rect_filled(r, 6, fill);
        if !save {
            p.rect_stroke(r, 6, Stroke::new(1., t.divider_bright), StrokeKind::Inside);
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            fonts::inter_medium(13.5),
            if save { Color32::WHITE } else { t.fg_a2 },
        );
        if resp.clicked() {
            ui.ctx().data_mut(|d| d.remove::<Option<(String, Option<usize>)>>(drag_id));
            return Some(save);
        }
    }

    // Dashed accent frame around the card while dragging a bar control over it to remove.
    if dragging_from_bar_over_card {
        crate::design_tokens::paint_dashed_border(
            &p,
            panel.shrink(1.),
            card_r,
            6.,
            Stroke::new(2., t.accent_main),
        );
    }

    // Update active drag state.
    if let Some(d) = new_drag {
        active_drag = Some(d);
    }

    // Live bottom bar overlay: WYSIWYG single 54px row when "seek" is in the layout,
    // or 2-row 108px preview when "seek" is removed from the row (matching ControlBar.qml).
    if live {
        let bar_rect = Rect::from_min_size(
            pos2(screen.left(), screen.bottom() - bar_h),
            vec2(screen.width(), bar_h),
        );
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
        bar_ui.set_clip_rect(bar_rect);
        let bui = &mut bar_ui;
        let overlay_p = bui.painter();
        overlay_p.rect_filled(bar_rect, 0, t.bg_a3);
        overlay_p.hline(
            bar_rect.x_range(),
            bar_rect.top(),
            Stroke::new(1., t.divider_dim),
        );

        let paint_seek_preview = |p: &egui::Painter, seek_box: Rect| {
            crate::design_tokens::paint_dashed_border(
                p,
                seek_box,
                6.,
                4.,
                Stroke::new(1., t.fg_a3),
            );
            let by = seek_box.center().y;
            p.text(
                pos2(seek_box.left() + 14., by),
                Align2::LEFT_CENTER,
                "00:02:10",
                fonts::inter_regular(12.),
                t.fg_a3,
            );
            p.text(
                pos2(seek_box.right() - 14., by),
                Align2::RIGHT_CENTER,
                "00:25:40",
                fonts::inter_regular(12.),
                t.fg_a3,
            );
            let track_l = seek_box.left() + 78.;
            let track_r_x = (seek_box.right() - 78.).max(track_l + 24.);
            let track_r = Rect::from_min_max(pos2(track_l, by - 4.), pos2(track_r_x, by + 4.));
            p.rect_filled(track_r, 4, t.bg_b1);
            let fill_x = track_r.left() + track_r.width() * 0.22;
            p.rect_filled(
                Rect::from_min_max(track_r.min, pos2(fill_x, track_r.bottom())),
                4,
                t.accent_main.gamma_multiply(0.55),
            );
            p.rect_filled(
                Rect::from_center_size(pos2(fill_x, by), vec2(6., 18.)),
                2,
                t.accent_main,
            );
        };

        let strip_top = if inline_seek {
            bar_rect.top() + 8.
        } else {
            overlay_p.hline(
                bar_rect.x_range(),
                bar_rect.top() + 54.,
                Stroke::new(1., t.divider_dim),
            );
            let seek_box = Rect::from_min_size(
                bar_rect.min + vec2(20., 9.),
                vec2((bar_rect.width() - 40.).max(80.), 36.),
            );
            paint_seek_preview(overlay_p, seek_box);
            bar_rect.top() + 54. + 8.
        };

        // Editable controls strip with drag-to-reorder and drag-to-add
        let strip = Rect::from_min_size(
            pos2(bar_rect.left() + 16., strip_top),
            vec2((bar_rect.width() - 32.).max(60.), 38.),
        );
        let slot_gap = 6_f32;
        let slot_w = (strip.width() / bar::MAX_CUSTOM_CONTROLS as f32).clamp(40., 68.);
        let mut slot_bounds: Vec<(usize, Rect)> = Vec::with_capacity(draft.len());

        if draft.is_empty() {
            crate::design_tokens::paint_dashed_border(
                overlay_p,
                strip,
                6.,
                4.,
                Stroke::new(1., t.fg_a3),
            );
            overlay_p.text(
                strip.center(),
                Align2::CENTER_CENTER,
                "Drop controls here",
                fonts::inter_regular(13.),
                t.fg_a3,
            );
        } else if inline_seek {
            let flex_count = draft
                .iter()
                .filter(|k| matches!(k.as_str(), "spacer" | "seek"))
                .count();
            let fixed_w: f32 = draft
                .iter()
                .map(|k| match k.as_str() {
                    "spacer" | "seek" => 0.,
                    "divider" => 18.,
                    "play" => 52.,
                    "volume" => 72.,
                    _ => 36.,
                })
                .sum();
            let gaps_w = (draft.len().saturating_sub(1)) as f32 * slot_gap;
            let free_w = (strip.width() - fixed_w - gaps_w).max(0.);
            let flex_w = if flex_count > 0 {
                free_w / flex_count as f32
            } else {
                0.
            };
            let mut sx = strip.left();
            for (i, key) in draft.iter().enumerate() {
                let w = match key.as_str() {
                    "spacer" | "seek" => flex_w.max(40.),
                    "divider" => 18.,
                    "play" => 52.,
                    "volume" => 72.,
                    _ => 36.,
                };
                let slot = Rect::from_min_size(pos2(sx, strip.top() + 1.), vec2(w, 36.));
                sx += w + slot_gap;
                slot_bounds.push((i, slot));
                let resp = bui
                    .interact(slot, bui.scope_id().with(("bar_slot", i)), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::Grab);
                let hot = resp.hovered();
                if key == "seek" {
                    paint_seek_preview(overlay_p, slot);
                    if hot {
                        crate::design_tokens::paint_dashed_border(
                            overlay_p,
                            slot,
                            6.,
                            4.,
                            Stroke::new(1.5, t.accent_main),
                        );
                    }
                } else {
                    overlay_p.rect_filled(slot, 4, if hot { t.bg_a1 } else { t.bg_b2 });
                    crate::design_tokens::paint_dashed_border(
                        overlay_p,
                        slot,
                        4.,
                        3.,
                        Stroke::new(1., if hot { t.accent_main } else { t.fg_a3 }),
                    );
                    let icon_name = bar::custom_control_meta(key).1;
                    match key.as_str() {
                        "spacer" => {
                            overlay_p.text(
                                slot.center(),
                                Align2::CENTER_CENTER,
                                "↔",
                                fonts::inter_regular(14.),
                                t.fg_a3,
                            );
                        }
                        "divider" => {
                            overlay_p.line_segment(
                                [slot.center() - vec2(0., 8.), slot.center() + vec2(0., 8.)],
                                Stroke::new(1.2, t.fg_a2),
                            );
                        }
                        "volume" => {
                            let w_rect = Rect::from_center_size(
                                slot.center(),
                                vec2((slot.width() - 16.).clamp(24., 54.), 12.),
                            );
                            let pts = vec![
                                pos2(w_rect.left(), w_rect.center().y - 2.),
                                pos2(w_rect.right(), w_rect.top()),
                                pos2(w_rect.right(), w_rect.bottom()),
                                pos2(w_rect.left(), w_rect.center().y + 2.),
                            ];
                            overlay_p.add(egui::Shape::convex_polygon(
                                pts,
                                t.accent_main.gamma_multiply(0.75),
                                Stroke::NONE,
                            ));
                        }
                        "play" => {
                            overlay_p.rect_filled(slot.shrink(2.), 4, t.accent_main);
                            icons::draw_svg_icon(
                                overlay_p,
                                slot.center(),
                                18.,
                                Color32::WHITE,
                                icon_name,
                            );
                        }
                        _ => {
                            icons::draw_svg_icon(
                                overlay_p,
                                slot.center(),
                                18.,
                                if hot { t.fg_1 } else { t.fg_a2 },
                                icon_name,
                            );
                        }
                    }
                }
                if resp.drag_started() || (resp.dragged() && active_drag.is_none()) {
                    active_drag = Some((key.clone(), Some(i)));
                }
            }
        } else {
            let slot_count = draft.len().max(1);
            for (i, key) in draft.iter().enumerate() {
                let slot = Rect::from_min_size(
                    strip.min + vec2(i as f32 * slot_w, 2.),
                    vec2((slot_w - 8.).max(28.), 34.),
                );
                slot_bounds.push((i, slot));
                let resp = bui
                    .interact(slot, bui.scope_id().with(("bar_slot", i)), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::Grab);
                let hot = resp.hovered();
                overlay_p.rect_filled(slot, 4, if hot { t.bg_a1 } else { t.bg_b2 });
                crate::design_tokens::paint_dashed_border(
                    overlay_p,
                    slot,
                    4.,
                    3.,
                    Stroke::new(1., if hot { t.accent_main } else { t.fg_a3 }),
                );
                let icon_name = bar::custom_control_meta(key).1;
                match key.as_str() {
                    "spacer" => {
                        overlay_p.text(
                            slot.center(),
                            Align2::CENTER_CENTER,
                            "↔",
                            fonts::inter_regular(14.),
                            t.fg_a3,
                        );
                    }
                    "divider" => {
                        overlay_p.line_segment(
                            [slot.center() - vec2(0., 8.), slot.center() + vec2(0., 8.)],
                            Stroke::new(1.2, t.fg_a2),
                        );
                    }
                    "volume" => {
                        let w_rect = Rect::from_center_size(slot.center(), vec2((slot.width() - 10.).clamp(16., 34.), 10.));
                        let pts = vec![
                            pos2(w_rect.left(), w_rect.center().y - 2.),
                            pos2(w_rect.right(), w_rect.top()),
                            pos2(w_rect.right(), w_rect.bottom()),
                            pos2(w_rect.left(), w_rect.center().y + 2.),
                        ];
                        overlay_p.add(egui::Shape::convex_polygon(
                            pts,
                            t.accent_main.gamma_multiply(0.75),
                            Stroke::NONE,
                        ));
                    }
                    "play" => {
                        overlay_p.rect_filled(slot.shrink(2.), 4, t.accent_main);
                        icons::draw_svg_icon(
                            overlay_p,
                            slot.center(),
                            18.,
                            Color32::WHITE,
                            icon_name,
                        );
                    }
                    _ => {
                        icons::draw_svg_icon(
                            overlay_p,
                            slot.center(),
                            18.,
                            if hot { t.fg_1 } else { t.fg_a2 },
                            icon_name,
                        );
                    }
                }
                if resp.drag_started() || (resp.dragged() && active_drag.is_none()) {
                    active_drag = Some((key.clone(), Some(i)));
                }
            }
            if active_drag.is_some() && draft.len() < bar::MAX_CUSTOM_CONTROLS {
                let next_slot = Rect::from_min_size(
                    strip.min + vec2(slot_count as f32 * slot_w, 2.),
                    vec2((slot_w - 8.).max(28.), 34.),
                );
                if next_slot.right() <= strip.right() {
                    crate::design_tokens::paint_dashed_border(
                        overlay_p,
                        next_slot,
                        4.,
                        3.,
                        Stroke::new(1., t.accent_main),
                    );
                }
            }
        }

        // Handle drop on pointer release
        if let Some((key, from)) = active_drag.clone() {
            if let Some(pos) = pointer_pos {
                if pointer_released || !pointer_down {
                    if bar_rect.contains(pos) {
                        let idx = if inline_seek && !slot_bounds.is_empty() {
                            slot_bounds
                                .iter()
                                .find(|(_, sr)| pos.x <= sr.center().x)
                                .map(|(i, _)| *i)
                                .unwrap_or(draft.len())
                        } else {
                            (((pos.x - strip.left()) / slot_w).floor() as isize).max(0) as usize
                        };
                        place(draft, &key, from, Some(idx));
                    } else if panel.contains(pos) {
                        place(draft, &key, from, None);
                    }
                    active_drag = None;
                } else {
                    // Ghost dragged tile following pointer
                    let drag_p = bui.ctx().layer_painter(egui::LayerId::new(
                        Order::Tooltip,
                        Id::unique("drag_control"),
                    ));
                    let ghost = Rect::from_center_size(pos, vec2(38., 38.));
                    drag_p.rect_filled(ghost, 6, t.bg_a3);
                    crate::design_tokens::paint_dashed_border(
                        &drag_p,
                        ghost,
                        6.,
                        3.5,
                        Stroke::new(1.5, t.accent_main),
                    );
                    icons::draw_svg_icon(
                        &drag_p,
                        pos,
                        20.,
                        t.accent_main,
                        bar::custom_control_meta(&key).1,
                    );
                }
            } else if !pointer_down {
                active_drag = None;
            }
        }
    } else if !pointer_down {
        active_drag = None;
    }

    ui.ctx().data_mut(|d| {
        if let Some(st) = active_drag {
            d.insert_temp(drag_id, Some(st));
        } else {
            d.remove::<Option<(String, Option<usize>)>>(drag_id);
        }
    });

    None
}

#[test]
fn draft_reorder_and_remove() {
    let mut d = vec!["speed".into(), "stop".into()];
    place(&mut d, "speed", Some(0), Some(1));
    assert_eq!(d, ["stop", "speed"]);
    place(&mut d, "stop", Some(0), None);
    assert_eq!(d, ["speed"]);
    place(&mut d, "divider", None, Some(0));
    assert_eq!(d, ["divider", "speed"]);
}

#[test]
fn drag_from_palette_to_live_bar_and_back() {
    let ctx = egui::Context::default();
    let mut ui_state = crate::player_ui::PlayerUiState::default();
    let tokens = crate::shell_tokens::ShellTokens::from_skin_id("vlc");
    let snapshot = valor_player::PlayerSnapshot::default();
    let mut state = VlcState {
        dialog: Some(menus::Dialog::Customize),
        ..Default::default()
    };
    let mut frame = |events: Vec<egui::Event>| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920., 1080.))),
                events,
                ..Default::default()
            },
            |ui| {
                fonts::install_vlc_fonts(ui.ctx());
                menus::modal(
                    ui.ctx(),
                    &mut PlayerController::new(
                        &snapshot,
                        &tokens,
                        None,
                        &mut ui_state,
                        None,
                        &mut |_| {},
                    ),
                    &mut state,
                );
            },
        );
        out.textures_delta.clear();
        state.custom_controls_draft.clone()
    };
    for _ in 0..3 {
        frame(vec![]);
    }
    let mut drag = |from: Pos2, to: Pos2| {
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(from)]);
        frame(vec![button(from, true)]);
        frame(vec![egui::Event::PointerMoved(to)]);
        frame(vec![button(to, false)])
    };
    let speed = egui::pos2(783., 344.);
    let bar = egui::pos2(50., 1053.);
    assert_eq!(drag(speed, bar), ["speed"]);
    assert!(drag(bar, speed).is_empty());
}

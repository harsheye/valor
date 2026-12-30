use super::*;
use egui::vec2;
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

/// The library is the removal target. The live player bar is the insertion target.
pub(super) fn show(
    ui: &mut Ui,
    t: &VlcThemeTokens,
    draft: &mut Vec<String>,
    live: bool,
) -> Option<bool> {
    let width = ui.available_width().min(1048.);
    let height = if live {
        (ui.ctx().content_rect().height() - 120.).clamp(200., 655.)
    } else {
        655.
    };
    let (panel, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter().clone();
    let start = panel.min;
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return Some(false);
    }
    p.rect_filled(panel, 14, t.bg_b1_transparent);
    p.rect_filled(Rect::from_min_size(start, vec2(width, 64.)), 14, t.bg_b2);
    // Header bar inspired by "Edit layout" reference: title + hint + Reset all / Cancel / Done
    p.text(
        start + vec2(20., 24.),
        Align2::LEFT_CENTER,
        "Edit layout",
        fonts::inter_medium(15.),
        t.fg_1,
    );
    p.text(
        start + vec2(20., 46.),
        Align2::LEFT_CENTER,
        "Drag buttons to reorder them or drop in the hide box; Esc cancels.",
        fonts::inter_regular(12.5),
        t.fg_a3,
    );
    let reset_r = Rect::from_min_size(start + vec2(width - 284., 16.), vec2(84., 32.));
    if ui
        .interact(reset_r, ui.scope_id().with("reset_all"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
    {
        *draft = bar::default_custom_controls();
    }
    p.rect_filled(reset_r, 6, t.bg_a4);
    p.text(reset_r.center(), Align2::CENTER_CENTER, "Reset all", fonts::inter_regular(13.), t.fg_a2);
    for (save, x, label) in [(false, width - 192., "Cancel"), (true, width - 104., "Done")] {
        let r = Rect::from_min_size(start + vec2(x, 16.), vec2(84., 32.));
        p.rect_filled(r, 6, if save { t.accent_main } else { t.bg_a3 });
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            fonts::inter_medium(13.5),
            if save { Color32::WHITE } else { t.fg_a2 },
        );
        if ui
            .interact(r, ui.scope_id().with(label), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            return Some(save);
        }
    }
    let grid = Rect::from_min_max(start + vec2(0., 68.), panel.max - vec2(0., 96.));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(grid));
    child.set_clip_rect(grid);
    let mut drop = None;
    egui::ScrollArea::vertical()
        .max_height(grid.height())
        .show(&mut child, |ui| {
            let cols = (((width - 44.) / 110.).floor() as usize).clamp(1, 9);
            let rows = bar::ALL_CUSTOM_CONTROLS.len().div_ceil(cols);
            let (r, _) =
                ui.allocate_exact_size(vec2(width, rows as f32 * 120. + 9.), Sense::hover());
            for (i, &(key, text, icon, size)) in bar::ALL_CUSTOM_CONTROLS.iter().enumerate() {
                let origin = r.min
                    + vec2(
                        34. + 110. * (i % cols) as f32,
                        34. + 120. * (i / cols) as f32 - if i >= 27 { 4. } else { 0. },
                    );
                let tile = Rect::from_min_size(origin, vec2(86., 82.));
                let resp = ui
                    .interact(tile, ui.scope_id().with(key), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::Grab);
                let h = if size == 28. { 28. } else { 32. };
                let center = origin + vec2(43., h / 2.);
                if size == 24. {
                    ui.painter().rect_stroke(
                        Rect::from_center_size(center, vec2(if i < 2 { 24. } else { 30. }, 32.)),
                        4,
                        Stroke::new(1., t.fg_a3),
                        StrokeKind::Inside,
                    );
                }
                icons::draw_svg_icon(ui.painter(), center, size, t.fg_a2, icon);
                let label =
                    ui.painter()
                        .layout(text.into(), fonts::inter_regular(14.), t.fg_a2, 86.);
                for line in &label.rows {
                    ui.painter().text(
                        origin + vec2(43., h + 16. + line.pos.y),
                        Align2::CENTER_TOP,
                        line.text(),
                        fonts::inter_regular(14.),
                        t.fg_a2,
                    );
                }
                if resp.clicked() {
                    if let Some(index) = draft.iter().position(|s| s == key) {
                        draft.remove(index);
                    } else {
                        place(draft, key, None, Some(draft.len()));
                    }
                }
                if resp.dragged() || resp.drag_stopped() {
                    drop = Some((key.to_owned(), None, resp.drag_stopped()));
                }
            }
        });
    if live {
        let screen = ui.ctx().content_rect();
        let strip = Rect::from_min_size(
            screen.left_bottom() + vec2(155., -54.),
            vec2((screen.width() - 488.).max(30.), 54.),
        );
        let slot_w = (strip.width() / bar::MAX_CUSTOM_CONTROLS as f32).clamp(36., 52.);
        let mut controls = ui.new_child(egui::UiBuilder::new().max_rect(strip));
        controls.set_clip_rect(strip);
        for (i, key) in draft.iter().enumerate() {
            let slot = Rect::from_min_size(strip.min + vec2(slot_w * i as f32, 11.), vec2(slot_w - 6., 32.));
            let resp = controls
                .interact(slot, controls.scope_id().with(i), Sense::drag())
                .on_hover_cursor(CursorIcon::Grab);
            controls
                .painter()
                .rect_stroke(slot, 4, Stroke::new(1., t.fg_a3), StrokeKind::Inside);
            icons::draw_svg_icon(
                controls.painter(),
                slot.center(),
                20.,
                t.fg_a2,
                bar::custom_control_meta(key).1,
            );
            if resp.dragged() || resp.drag_stopped() {
                drop = Some((key.clone(), Some(i), resp.drag_stopped()));
            }
        }
        if let Some((key, from, done)) = drop {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if done {
                    if strip.contains(pos) {
                        place(
                            draft,
                            &key,
                            from,
                            Some(((pos.x - strip.left()) / slot_w) as usize),
                        );
                    } else if panel.contains(pos) {
                        place(draft, &key, from, None);
                    }
                } else {
                    icons::draw_svg_icon(
                        &ui.ctx().layer_painter(egui::LayerId::new(
                            Order::Tooltip,
                            Id::unique("drag_control"),
                        )),
                        pos,
                        24.,
                        t.accent_main,
                        bar::custom_control_meta(&key).1,
                    );
                }
            }
        }
    }
    // Red dashed "Drop here to hide" trash zone on the bottom-right.
    let hide_zone = Rect::from_min_size(panel.right_bottom() - vec2(168., 78.), vec2(148., 60.));
    let hide_col = Color32::from_rgb(0xE0, 0x52, 0x52);
    let dragging_over_hide = ui
        .input(|i| i.pointer.interact_pos())
        .is_some_and(|pos| hide_zone.contains(pos));
    p.rect_filled(
        hide_zone,
        8,
        Color32::from_rgba_unmultiplied(0xE0, 0x52, 0x52, if dragging_over_hide { 56 } else { 24 }),
    );
    crate::design_tokens::paint_dashed_border(&p, hide_zone, 8., 4., Stroke::new(1.4, hide_col));
    icons::draw_svg_icon(&p, hide_zone.center() - vec2(0., 9.), 18., hide_col, "remove");
    p.text(
        hide_zone.center() + vec2(0., 14.),
        Align2::CENTER_CENTER,
        "Drop here to hide",
        fonts::inter_regular(12.),
        hide_col,
    );
    if live {
        // Highlight the live bottom bar with a crisp orange outline while editing layout.
        let screen = ui.ctx().content_rect();
        let strip = Rect::from_min_size(
            screen.left_bottom() + vec2(155., -54.),
            vec2((screen.width() - 488.).max(30.), 54.),
        );
        let top_p = ui.ctx().layer_painter(egui::LayerId::new(
            Order::Tooltip,
            Id::unique("vlc_edit_strip_outline"),
        ));
        top_p.rect_stroke(strip.expand(2.), 6, Stroke::new(1.2, t.accent_main), StrokeKind::Outside);
    }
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
    let speed = egui::pos2(733., 333.);
    let bar = egui::pos2(170., 1053.);
    assert_eq!(drag(speed, bar), ["speed"]);
    assert!(drag(bar, speed).is_empty());
}

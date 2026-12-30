use super::{MediaItem, ShellAction, ShellState, ShellTokens};
use crate::dialog_style as style;
use crate::shell_state::ShareModalState;
use egui::{
    vec2, Align, Align2, Button, Color32, FontId, Frame, Id, Layout, Modal, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui,
};
use std::{collections::BTreeSet, path::Path};

fn candidates(state: &ShellState, items: &[MediaItem], files: bool) -> Vec<(String, String)> {
    let mut paths = BTreeSet::new();
    if !files {
        for root in &state.root_folders {
            if !root.is_missing {
                paths.insert(root.path.clone());
            }
        }
    }
    for item in items {
        if item.is_missing || item.file_path.contains("://") {
            continue;
        }
        let file = Path::new(&item.file_path);
        if files {
            paths.insert(file.to_owned());
        } else if let Some(parent) = file.parent() {
            // Stop at the indexed root. Never offer unrelated parent directories.
            let root = state
                .root_folders
                .iter()
                .filter(|r| parent.starts_with(&r.path))
                .min_by_key(|r| r.path.components().count());
            for folder in parent.ancestors() {
                if folder.as_os_str().is_empty() || !paths.insert(folder.to_owned()) {
                    break;
                }
                if root.is_none_or(|r| folder == r.path) {
                    break;
                }
            }
        }
    }
    paths
        .into_iter()
        .filter(|p| !state.is_path_excluded(p))
        .filter_map(|p| p.into_os_string().into_string().ok())
        .map(|path| (path.to_lowercase().replace('\\', "/"), path))
        .collect()
}

const ROSE: Color32 = Color32::from_rgb(233, 120, 144);
const EDGE: Color32 = style::EDGE;
const LIBRARY: [(&str, &str); 4] = [
    ("movies", "Movies"),
    ("shows", "Shows"),
    ("videos", "Videos"),
    ("all", "Entire library"),
];

fn segments<T: Copy + PartialEq>(ui: &mut Ui, current: T, choices: &[(T, &str)]) -> T {
    let theme = crate::playback_dialog::vlc_theme(ui.ctx());
    let mut next = current;
    let w = ui.available_width();
    let (bar, _) = ui.allocate_exact_size(vec2(w, 44.), Sense::hover());
    ui.painter().rect_filled(bar, if theme.is_some() { 6 } else { 13 }, theme.map_or(style::FIELD, |t| t.bg_b2));
    let width = (w - 8.) / choices.len() as f32;
    for (i, &(value, title)) in choices.iter().enumerate() {
        let r = Rect::from_min_size(bar.min + vec2(4. + i as f32 * width, 4.), vec2(width, 36.));
        let resp = ui.interact(r, ui.scope_id().with(("segment", title)), Sense::click());
        let selected = value == current;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, title));
        if selected || resp.hovered() || resp.has_focus() {
            ui.painter().rect(
                r,
                if theme.is_some() { 4 } else { 10 },
                theme.map_or(style::SELECTED, |t| if selected { t.bg_accent_bright } else { t.bg_a1 }),
                Stroke::new(1., theme.map_or(style::PRIMARY, |t| if selected { t.accent_main } else { t.divider_bright })),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(if width < 90. { 12. } else { 14. }),
            theme.map_or(if selected { Color32::WHITE } else { style::MUTED }, |t| if selected { t.fg_1 } else { t.fg_a1 }),
        );
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            next = value;
        }
    }
    next
}

fn library_choices(ui: &mut Ui, draft: &mut ShareModalState, items: &[MediaItem], state: &ShellState) {
    let mut counts = [0usize; 4];
    for item in items.iter().filter(|i| {
        !i.is_missing && !i.file_path.contains("://") && !state.is_path_excluded(Path::new(&i.file_path))
    }) {
        let kind = crate::view_models::share_category(item);
        if let Some(i) = LIBRARY.iter().position(|(key, _)| *key == kind) {
            counts[i] += 1;
        }
        counts[3] += 1;
    }
    for ((key, title), count) in LIBRARY.into_iter().zip(counts) {
        let detail = format!("{count} local {}", if count == 1 { "file" } else { "files" });
        let active = draft.scope_kind == key;
        let clicked = if let Some(tk) = crate::playback_dialog::vlc_theme(ui.ctx()) {
            use crate::skins::vlc::components::{option_row, OptionRight, OptionState};
            option_row(ui, &tk, ui.available_width(), 36., None, false, title, None,
                OptionRight::Text(&detail), if active { OptionState::Selected } else { OptionState::Default },
                None, 4).clicked()
        } else { style::choice(ui, title, Some(&detail), active) };
        if clicked {
            draft.scope_kind = key.into();
            draft.error_msg = None;
        }
    }
}

fn choose(
    ui: &mut Ui,
    draft: &mut ShareModalState,
    state: &ShellState,
    items: &[MediaItem],
    action: &mut ShellAction,
    tokens: &ShellTokens,
) {
    let theme = crate::playback_dialog::vlc_theme(ui.ctx());
    let files = draft.scope_kind == "item";
    let id = ui.make_persistent_id("share_path_search");
    let cursor = id.with("cursor");
    let mut index = ui.data(|d| d.get_temp::<usize>(cursor)).unwrap_or_default();
    let mut accept = false;
    let mut moved = false;
    if !draft.choosing {
        if files {
            draft.query.clone_from(&draft.target_path);
        } else {
            draft.query.clear();
        }
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let width = ui.available_width();
        let focused = ui.memory(|m| m.has_focus(id));
        if focused && draft.choosing {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    index = index.saturating_add(1);
                    moved = true;
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    index = index.saturating_sub(1);
                    moved = true;
                }
                accept = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            });
        }
        Frame::new()
            .fill(theme.map_or(style::FIELD, |t| t.bg_b2))
            .stroke(Stroke::new(1., if focused { theme.map_or(ROSE, |t| t.accent_main) } else { tokens.divider }))
            .inner_margin(egui::Margin::symmetric(12, 5))
            .corner_radius(if theme.is_some() { 6 } else { 22 })
            .show(ui, |ui| {
                ui.set_width((width - 26.).max(44.));
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                    crate::icons::paint_asset(
                        ui.painter(),
                        icon,
                        "magnifying-glass",
                        theme.map_or(Color32::LIGHT_GRAY, |t| t.fg_a2),
                    );
                    let w = (ui.available_width() - 60. - if files { 0. } else { 110. }).max(12.);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut draft.query)
                            .id(id)
                            .text_color(theme.map_or(Color32::WHITE, |t| t.fg_1))
                            .frame(Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .desired_width(w)
                            .min_size(vec2(w, 30.))
                            .align(egui::Align2::LEFT_CENTER)
                            .hint_text(if files {
                                "Search files or paths"
                            } else {
                                "Search folders"
                            }),
                    );
                    if draft.choosing && draft.candidates.is_none() {
                        edit.request_focus();
                    }
                    if edit.changed() {
                        draft.choosing = true;
                        draft.error_msg = None;
                        index = 0;
                        moved = true;
                    }
                    if !draft.query.is_empty()
                        && ui
                            .add_sized([26., 28.], Button::new("×").frame(false))
                            .on_hover_text("Clear search")
                            .clicked()
                    {
                        draft.query.clear();
                        draft.choosing = true;
                        draft.error_msg = None;
                        index = 0;
                        moved = true;
                        edit.request_focus();
                    }
                    if !files {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new(if cfg!(target_os = "macos") {
                                            "Browse Mac…"
                                        } else {
                                            "Browse…"
                                        })
                                        .strong()
                                        .color(theme.map_or(Color32::WHITE, |t| t.fg_1)),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                *action = ShellAction::BrowseShareFolder;
                            }
                        });
                    }
                });
            });
    });
    if !draft.choosing && files {
        return;
    }
    if !draft.choosing {
        if draft.scope_kind == "folder"
            && !state.root_folders.iter().any(|r| {
                valor_core::path_utils::path_is_within(Path::new(&draft.target_path), &r.path)
            })
        {
            ui.small("Saving adds this folder and scans its subfolders. Existing exclusions still apply.");
        }
    }
    let choices = draft
        .candidates
        .get_or_insert_with(|| candidates(state, items, files));
    if !draft.choosing && !files && !choices.iter().any(|(_, p)| p == &draft.target_path) {
        ui.label(&draft.target_path);
    }
    let query = draft.query.to_lowercase().replace('\\', "/");
    let terms: Vec<_> = query.split_whitespace().collect();
    let grid = !files && (terms.is_empty() || !draft.choosing);
    let matches: Vec<_> = choices
        .iter()
        .filter(|(key, _)| grid || terms.iter().all(|q| key.contains(q)))
        .collect();
    index = index.min(matches.len().saturating_sub(1));
    ui.data_mut(|d| d.insert_temp(cursor, index));
    if matches.is_empty() {
        ui.label(if files {
            "No matching library files."
        } else {
            "Browse to select another folder."
        });
    }
    let mut picked = accept.then_some(index);
    let mut list = ScrollArea::vertical()
        .id_salt("share_matches")
        .max_height(146.);
    if let Some(tk) = theme {
        use crate::skins::vlc::components::{option_row, OptionRight, OptionState};
        if moved { list = list.vertical_scroll_offset(index.saturating_sub(1) as f32 * (36. + ui.spacing().item_spacing.y)); }
        list.show_rows(ui, 36., matches.len(), |ui, range| {
            for i in range {
                let path = &matches[i].1;
                let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
                let selected = if draft.choosing { index == i } else { draft.target_path == *path };
                let state = if selected { OptionState::Selected } else { OptionState::Default };
                let response = option_row(ui, &tk, ui.available_width(), 36.,
                    Some(if files { "file" } else { "folder" }), false, name, None,
                    OptionRight::Check, state, None, 4);
                if response.on_hover_text(path).clicked() { picked = Some(i); }
            }
        });
    } else if grid && !matches.is_empty() {
        let cols = if ui.available_width() < 365. { 2 } else { 3 };
        let w = (ui.available_width() - 10. * (cols - 1) as f32) / cols as f32;
        let height = (w * 0.36).clamp(54., 68.);
        let selected = matches.iter().position(|m| m.1 == draft.target_path);
        let target_id = id.with("selected_path");
        if !draft.choosing
            && ui.data(|d| d.get_temp::<String>(target_id)).as_ref() != Some(&draft.target_path)
        {
            ui.data_mut(|d| d.insert_temp(target_id, draft.target_path.clone()));
            moved = true;
            index = selected.unwrap_or(0);
        }
        if moved {
            list = list.vertical_scroll_offset((index / cols) as f32 * (height + 34.));
        }
        list.max_height(height + 30.).show_rows(
            ui,
            height + 27.,
            matches.len().div_ceil(cols),
            |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.;
                        for i in row * cols..((row + 1) * cols).min(matches.len()) {
                            let path = &matches[i].1;
                            let name = Path::new(path)
                                .file_name()
                                .and_then(|v| v.to_str())
                                .unwrap_or(path);
                            let (r, response) =
                                ui.allocate_exact_size(vec2(w, height + 27.), Sense::click());
                            let active = selected == Some(i);
                            let focused =
                                ui.memory(|m| m.has_focus(id)) && index == i && draft.choosing;
                            let border = if active || focused || response.hovered() {
                                ROSE
                            } else {
                                EDGE
                            };
                            ui.painter().rect(
                                r,
                                14,
                                if active {
                                    crate::ui_kit::page_colors(ui.ctx()).1
                                } else {
                                    Color32::from_white_alpha(9)
                                },
                                Stroke::new(1., border),
                                egui::StrokeKind::Inside,
                            );
                            crate::icons::paint_asset(
                                ui.painter(),
                                Rect::from_center_size(r.center() - vec2(0., 13.), vec2(25., 25.)),
                                "folder",
                                if active {
                                    ROSE
                                } else {
                                    Color32::from_gray(166)
                                },
                            );
                            let font = FontId::proportional(13.);
                            let title = crate::ui_helpers::truncate_text_exact(
                                ui.painter(),
                                name,
                                font.clone(),
                                w - 14.,
                            );
                            ui.painter().text(
                                r.center() + vec2(0., 18.),
                                Align2::CENTER_CENTER,
                                title,
                                font,
                                Color32::WHITE,
                            );
                            if response
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(path)
                                .clicked()
                            {
                                picked = Some(i);
                            }
                        }
                    });
                }
            },
        );
    } else {
        if moved {
            list = list.vertical_scroll_offset(index.saturating_sub(1) as f32 * 59.);
        }
        list.max_height(173.)
            .show_rows(ui, 52., matches.len(), |ui, range| {
                for i in range {
                    let path = &matches[i].1;
                    let file = Path::new(path);
                    let name = file.file_name().and_then(|s| s.to_str()).unwrap_or(path);
                    let (r, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::click());
                    let selected = if draft.choosing {
                        i == index
                    } else {
                        draft.target_path == *path
                    };
                    if selected || response.hovered() {
                        ui.painter().rect(
                            r,
                            12,
                            crate::ui_kit::page_colors(ui.ctx()).1,
                            Stroke::new(1., ROSE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    crate::icons::paint_asset(
                        ui.painter(),
                        Rect::from_center_size(r.left_center() + vec2(26., 0.), vec2(21., 21.)),
                        if files { "film-strip" } else { "folder" },
                        if selected { ROSE } else { Color32::GRAY },
                    );
                    for (text, size, y, ink) in [
                        (name, 14., -9., Color32::WHITE),
                        (path.as_str(), 11., 9., theme.map_or(Color32::LIGHT_GRAY, |t| t.fg_a2)),
                    ] {
                        let font = FontId::proportional(size);
                        let line = crate::ui_helpers::truncate_text_exact(
                            ui.painter(),
                            text,
                            font.clone(),
                            (r.width() - 84.).max(1.),
                        );
                        let mut job = egui::text::LayoutJob::default();
                        let lower = line.to_lowercase();
                        let ranges: Vec<_> = terms
                            .iter()
                            .flat_map(|q| lower.match_indices(*q).map(|(i, s)| i..i + s.len()))
                            .collect();
                        let mut at = 0;
                        for (i, c) in line.char_indices() {
                            let color = if ranges.iter().any(|range| range.contains(&at)) {
                                ROSE
                            } else {
                                ink
                            };
                            job.append(
                                &line[i..i + c.len_utf8()],
                                0.,
                                egui::TextFormat::simple(font.clone(), color),
                            );
                            at += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                        }
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(
                            r.left_center() + vec2(49., y - g.size().y / 2.),
                            g,
                            ink,
                        );
                    }
                    if selected {
                        crate::icons::paint_asset(
                            ui.painter(),
                            Rect::from_center_size(
                                r.right_center() - vec2(21., 0.),
                                vec2(17., 17.),
                            ),
                            "check",
                            ROSE,
                        );
                    }
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(path)
                        .clicked()
                    {
                        picked = Some(i);
                    }
                }
            });
    }
    if let Some((_, path)) = picked.and_then(|i| matches.get(i).copied()) {
        draft.target_path.clone_from(path);
        draft.query.clone_from(path);
        draft.choosing = false;
        draft.error_msg = None;
        ui.memory_mut(|m| m.surrender_focus(id));
    }
}

fn settings(ui: &mut Ui, draft: &mut ShareModalState) {
    ui.colored_label(crate::playback_dialog::vlc_theme(ui.ctx()).map_or(style::MUTED, |t| t.fg_a2), "Who can access");
    let access = segments(
        ui,
        draft.access.as_str(),
        &[("open", "Network"), ("password", "Password"), ("private", "Direct")],
    );
    if draft.access != access {
        draft.access = access.to_owned();
        draft.error_msg = None;
    }
    if draft.access == "open" {
        ui.small("Anyone on this network can play this media.");
    }
    ui.add_space(6.);
    ui.colored_label(crate::playback_dialog::vlc_theme(ui.ctx()).map_or(style::MUTED, |t| t.fg_a2), "For how long");
    let value = (draft.one_play_only, draft.duration_mins);
    let first = segments(
        ui,
        value,
        &[
            ((false, 0), "Always"),
            ((false, 60), "1 hour"),
            ((false, 1440), "1 day"),
        ],
    );
    let next = segments(
        ui,
        first,
        &[
            ((true, 0), "One play"),
            ((false, 360), "6 hours"),
            ((false, 10080), "7 days"),
        ],
    );
    (draft.one_play_only, draft.duration_mins) = next;
    if draft.access == "password" {
        ui.columns(2, |cols| {
            if let Some(tk) = crate::playback_dialog::vlc_theme(cols[0].ctx()) {
                use crate::skins::vlc::components::input_field;
                let width = cols[0].available_width();
                input_field(&mut cols[0], &tk, width, 36., &mut draft.username, "Username (optional)", true, false);
                input_field(&mut cols[1], &tk, width, 36., &mut draft.password, "Password (required)", true, true);
                return;
            }
            cols[0].add(egui::TextEdit::singleline(&mut draft.username).hint_text("Username (optional)"));
            cols[1].add(
                egui::TextEdit::singleline(&mut draft.password)
                    .password(true)
                    .hint_text("Password (required)"),
            );
        });
    } else if draft.access == "private" {
        ui.small("Hides this server from discovery. Anyone with its address can still access this share.");
    }
}

#[test]
fn vlc_share_title_drags_the_dialog() {
    let ctx = egui::Context::default();
    let tk = crate::skins::vlc::tokens::VlcThemeTokens::for_dark(true);
    ctx.data_mut(|d| d.insert_temp(Id::unique("vlc_dialog_theme"), Some(tk)));
    let mut state = ShellState::new();
    state.open_share_modal("movies", "");
    let tokens = ShellTokens::from_skin_id("vlc");
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 900.));
    let mut start = screen.center();
    let id = Id::unique("share_rule_editor");
    for frame in 0..8 {
        let pos = start + vec2(if frame >= 5 { 80. } else { 0. }, 0.);
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if matches!(frame, 4 | 6) {
            events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                pressed: frame == 4, modifiers: Default::default() });
        }
        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
            show(ui.ctx(), &mut state, &[], &tokens, &mut ShellAction::None);
        });
        output.textures_delta.clear();
        let bounds = egui::AreaState::load(&ctx, id).unwrap().rect();
        if frame == 3 {
            start = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Share to network" => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            }).expect("share title");
        }
        if frame == 7 {
            assert!((bounds.center().x - screen.center().x - 80.).abs() < 2., "{bounds:?}");
            assert!(screen.contains_rect(bounds));
        }
    }
    assert!(state.share_modal.is_some());
}

pub(super) fn show(
    ctx: &egui::Context,
    state: &mut ShellState,
    items: &[MediaItem],
    tokens: &ShellTokens,
    action: &mut ShellAction,
) {
    let Some(mut draft) = state.share_modal.take() else {
        return;
    };
    let theme = crate::playback_dialog::vlc_theme(ctx);
    let mut palette = crate::music_eq::palette(tokens, state.settings.skin_id.eq_ignore_ascii_case("netflix"));
    if let Some(tk) = theme {
        palette.field_fill = tk.bg_b2;
        palette.divider = tk.divider_dim;
        palette.accent = tk.accent_main;
    }
    let tokens = &palette;
    let mut close = false;
    let id = Id::unique("share_rule_editor");
    let modal = if let Some(tk) = theme {
        let offset = ctx.data(|d| d.get_temp::<egui::Vec2>(id.with("offset"))).unwrap_or_default();
        Modal::new(id).area(Modal::default_area(id).anchor(Align2::CENTER_CENTER, offset).constrain(true))
            .frame(Frame::new().fill(tk.bg_a3).stroke(Stroke::new(1., tk.divider_bright))
                .corner_radius(8).inner_margin(20))
    } else { Modal::new(id).frame(style::panel()) };
    let modal = modal
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(224., 446.));


            ui.visuals_mut().override_text_color=Some(theme.map_or(Color32::WHITE, |t| t.fg_1));
            let mut submit = false;
            if let Some(tk) = theme {
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                let cancel = Rect::from_center_size(bar.right_center() - vec2(20., 0.), vec2(40., 40.));
                let hit = ui.interact(cancel, id.with("cancel"), Sense::click());
                if hit.hovered() || hit.has_focus() {
                    ui.painter().rect_filled(cancel, 6, tk.bg_a2);
                }
                crate::skins::vlc::icons::draw_svg_icon(ui.painter(), cancel.center(), 32., tokens.danger_text, "close");
                close = hit.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Cancel").clicked();
                let narrow = bar.width() < 320.;
                let create = if narrow {
                    ui.allocate_exact_size(vec2(bar.width(), 36.), Sense::hover()).0
                } else {
                    Rect::from_center_size(cancel.left_center() - vec2(64., 0.), vec2(112., 36.))
                };
                let ready = !draft.choosing && (LIBRARY.iter().any(|(key,_)| *key == draft.scope_kind) || !draft.target_path.is_empty());
                let mut actions = ui.new_child(egui::UiBuilder::new().max_rect(create)
                    .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)));
                submit = actions.add_enabled(ready, crate::playback_dialog::vlc_button(tk, "Create rule", true)
                    .min_size(vec2(96., 34.))).clicked();
                let mut r = bar;
                r.max.x = if narrow { cancel.left() } else { create.left() } - 8.;
                let handle = ui.interact(r, id.with("drag"), Sense::drag());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, "Share to network",
                    crate::skins::vlc::fonts::inter_medium(16.), tk.fg_1);
                let handle = handle.on_hover_and_drag_cursor(egui::CursorIcon::Grab);
                if handle.dragged() {
                    if let Some(area) = egui::AreaState::load(ctx, id) {
                        let limit = ((ctx.content_rect().size() - area.rect().size()) * 0.5).max(egui::Vec2::ZERO);
                        let delta = handle.total_drag_delta().unwrap_or_default();
                        let current = area.rect().center() - ctx.content_rect().center();
                        ctx.data_mut(|d| {
                            let origin = id.with("drag_origin");
                            if handle.drag_started() { d.insert_temp(origin, current); }
                            let start = d.get_temp::<egui::Vec2>(origin).unwrap_or(current);
                            d.insert_temp(id.with("offset"), (start + delta).clamp(-limit, limit));
                        });
                        ctx.request_repaint();
                    }
                }
                ui.add_space(8.);
            }
            let mut scope = draft.scope_kind.clone();
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width()-if theme.is_some() { 0. } else { 52. },44.),Layout::top_down(Align::Min),|ui|{
                    let active = if matches!(draft.scope_kind.as_str(),"folder"|"item") {draft.scope_kind.as_str()} else {"all"};
                    let tab=segments(ui,active,&[("all","Library"),("folder","Folder"),("item","File")]);
                    if tab!=active {scope=if tab=="all" {"movies"} else {tab}.to_owned();}
                });
                if theme.is_none() { close = style::dismiss_cross(ui); }
            });
            ui.add_space(12.);
            ScrollArea::vertical().id_salt("rule_form").auto_shrink([false,true]).max_height((ctx.content_rect().height()-if theme.is_some() { 184. } else { 224. }).max(100.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.;
                    ui.spacing_mut().interact_size.y = 36.;
                    ui.visuals_mut().extreme_bg_color = tokens.field_fill;
                    let widgets = &mut ui.visuals_mut().widgets;
                    widgets.inactive.weak_bg_fill = tokens.field_fill;
                    widgets.inactive.bg_fill = tokens.field_fill;
                    widgets.inactive.bg_stroke = Stroke::new(1.,tokens.divider);
                    for w in [&mut widgets.inactive,&mut widgets.hovered,&mut widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(10);
                    }

                    if scope != draft.scope_kind {
                        draft.scope_kind = scope;
                        draft.target_path.clear();
                        draft.query.clear();
                        draft.candidates = None;
                        draft.error_msg = None;
                        draft.choosing = matches!(draft.scope_kind.as_str(),"folder"|"item");
                    }
                    if !matches!(draft.scope_kind.as_str(),"folder"|"item") {
                        library_choices(ui,&mut draft,items,state);
                    } else {
                        ui.add_space(5.);
                        choose(ui, &mut draft, state, items, action, tokens);
                    }
                    ui.add_space(5.);
                    settings(ui,&mut draft);
                    if let Some(error) = &draft.error_msg { ui.colored_label(tokens.danger_text, error); }
                    if theme.is_some() { ui.add_space(16.); }
                });
            if theme.is_none() { ui.add_space(20.); }
            ui.vertical_centered(|ui| {
                let category=LIBRARY.iter().find(|(key,_)|*key==draft.scope_kind);
                let ready = !draft.choosing && (category.is_some() || !draft.target_path.is_empty());
                let create = Button::new(RichText::new("Create rule").size(16.).strong().color(Color32::WHITE))
                    .fill(style::PRIMARY).min_size(vec2(ui.available_width().min(240.),48.)).corner_radius(24);
                if ready && submit || (theme.is_none() && ui.add_enabled(ready, create).clicked()) {
                    if category.is_none() && state.is_path_excluded(Path::new(&draft.target_path)) {
                        draft.error_msg = Some("This location is excluded. Include it in your library first or choose another folder.".into());
                    } else if draft.access == "password" && draft.password.trim().is_empty() {
                        draft.error_msg = Some("Enter a password for protected sharing.".into());
                    } else {
                        let label = if let Some((_,name))=category { (*name).to_owned() } else {
                            Path::new(&draft.target_path).file_name().and_then(|s| s.to_str())
                                .unwrap_or(&draft.target_path).to_owned()
                        };
                        *action = ShellAction::AddValorShareRule {
                            scope_kind: draft.scope_kind.clone(), target_path: draft.target_path.clone(),
                            label, access_mode: draft.access.clone(),
                            username: if draft.access == "password" { draft.username.clone() } else { String::new() },
                            password: if draft.access == "password" { draft.password.clone() } else { String::new() },
                            duration_mins: draft.duration_mins, one_play_only: draft.one_play_only,
                        };
                        close = true;
                    }
                }
                if draft.choosing && !draft.target_path.is_empty() && ui.button("Keep selection").clicked() {
                    draft.choosing = false;
                }
                close |= theme.is_none() && ui.add_sized([88.,34.],Button::new(RichText::new("Cancel").color(theme.map_or(style::LINK, |t| t.fg_a2))).frame(false)).clicked();
            });

        });
    if !close && !modal.should_close() {
        state.share_modal = Some(draft);
    }
}

#[test]
fn vlc_share_actions_and_password_masking() {
    for cancel in [false, true] {
        let ctx = egui::Context::default();
        let tk = crate::skins::vlc::tokens::VlcThemeTokens::for_dark(true);
        ctx.data_mut(|d| d.insert_temp(Id::unique("vlc_dialog_theme"), Some(tk)));
        let mut state = ShellState::new();
        state.open_share_modal("movies", "");
        let draft = state.share_modal.as_mut().unwrap();
        draft.access = "password".into();
        draft.password = "test-mask".into();
        let tokens = ShellTokens::from_skin_id("vlc");
        let mut action = ShellAction::None;
        let mut pos = egui::Pos2::ZERO;
        for frame in 0..6 {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame >= 4 {
                events.push(egui::Event::PointerButton {
                    pos, button: egui::PointerButton::Primary, pressed: frame == 4,
                    modifiers: Default::default(),
                });
            }
            let mut output = ctx.run_ui(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(960., 800.))),
                events, ..Default::default()
            }, |ui| show(ui.ctx(), &mut state, &[], &tokens, &mut action));
            output.textures_delta.clear();
            if frame == 3 {
                let labels: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text(), t.pos + t.galley.size() * 0.5)),
                    _ => None,
                }).collect();
                assert!(!labels.iter().any(|(s, _)| s.contains("test-mask") || *s == "Cancel"));
                let create = labels.iter().find(|(s, _)| *s == "Create rule").unwrap().1;
                let title = labels.iter().find(|(s, _)| *s == "Share to network").unwrap().1;
                assert!((create.y - title.y).abs() < 3.);
                pos = if cancel {
                    ctx.read_response(Id::unique("share_rule_editor").with("cancel")).unwrap().rect.center()
                } else { create };
            }
        }
        assert!(state.share_modal.is_none());
        if cancel {
            assert!(matches!(action, ShellAction::None));
        } else {
            assert!(matches!(action, ShellAction::AddValorShareRule { password, .. } if password == "test-mask"));
        }
    }
}

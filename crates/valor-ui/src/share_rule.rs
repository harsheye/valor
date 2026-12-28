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
    let mut next = current;
    let w = ui.available_width();
    let (bar, _) = ui.allocate_exact_size(vec2(w, 44.), Sense::hover());
    ui.painter().rect_filled(bar, 13, style::FIELD);
    let width = (w - 8.) / choices.len() as f32;
    for (i, &(value, title)) in choices.iter().enumerate() {
        let r = Rect::from_min_size(bar.min + vec2(4. + i as f32 * width, 4.), vec2(width, 36.));
        let resp = ui.interact(r, ui.scope_id().with(("segment", title)), Sense::click());
        let selected = value == current;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, title));
        if selected || resp.hovered() || resp.has_focus() {
            ui.painter().rect(
                r,
                10,
                style::SELECTED,
                Stroke::new(1., style::PRIMARY),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(if width < 90. { 12. } else { 14. }),
            if selected { Color32::WHITE } else { style::MUTED },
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
        if style::choice(ui, title, Some(&detail), draft.scope_kind == key) {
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
            .fill(style::FIELD)
            .stroke(Stroke::new(1., if focused { ROSE } else { tokens.divider }))
            .inner_margin(egui::Margin::symmetric(12, 5))
            .corner_radius(22)
            .show(ui, |ui| {
                ui.set_width((width - 26.).max(44.));
                ui.horizontal(|ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                    crate::icons::paint_asset(
                        ui.painter(),
                        icon,
                        "magnifying-glass",
                        Color32::LIGHT_GRAY,
                    );
                    let w = (ui.available_width() - 60. - if files { 0. } else { 110. }).max(12.);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut draft.query)
                            .id(id)
                            .text_color(Color32::WHITE)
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
                                        .color(Color32::WHITE),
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
    if grid && !matches.is_empty() {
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
                        (path.as_str(), 11., 9., Color32::LIGHT_GRAY),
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
    ui.colored_label(style::MUTED, "Who can access");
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
    ui.colored_label(style::MUTED, "For how long");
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
    let palette = crate::music_eq::palette(tokens, state.settings.skin_id.eq_ignore_ascii_case("netflix"));
    let tokens = &palette;
    let mut close = false;
    let modal = Modal::new(Id::unique("share_rule_editor"))
        .frame(style::panel())
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(224., 446.));


            ui.visuals_mut().override_text_color=Some(Color32::WHITE);
            let mut scope = draft.scope_kind.clone();
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width()-52.,44.),Layout::top_down(Align::Min),|ui|{
                    let active = if matches!(draft.scope_kind.as_str(),"folder"|"item") {draft.scope_kind.as_str()} else {"all"};
                    let tab=segments(ui,active,&[("all","Library"),("folder","Folder"),("item","File")]);
                    if tab!=active {scope=if tab=="all" {"movies"} else {tab}.to_owned();}
                });
                close=ui.add_sized([36.,36.],Button::new("×").fill(style::FIELD).corner_radius(18)).on_hover_text("Close").clicked();
            });
            ui.add_space(12.);
            ScrollArea::vertical().id_salt("rule_form").auto_shrink([false,true]).max_height((ctx.content_rect().height()-224.).max(100.))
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
                });
            ui.add_space(20.);
            ui.vertical_centered(|ui| {
                let category=LIBRARY.iter().find(|(key,_)|*key==draft.scope_kind);
                let ready = !draft.choosing && (category.is_some() || !draft.target_path.is_empty());
                if ui.add_enabled(ready, Button::new(RichText::new("Create rule").size(16.).strong().color(Color32::WHITE))
                    .fill(style::PRIMARY).min_size(vec2(ui.available_width().min(240.),48.)).corner_radius(24)).clicked() {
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
                close |= ui.add_sized([88.,34.],Button::new(RichText::new("Cancel").color(style::LINK)).frame(false)).clicked();
            });

        });
    if !close && !modal.should_close() {
        state.share_modal = Some(draft);
    }
}

use super::{MediaItem, ShellAction, ShellState, ShellTokens};
use crate::shell_state::ShareModalState;
use egui::{vec2, Align, Button, Frame, Id, Layout, Modal, RichText, ScrollArea, Stroke, Ui};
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

fn dropdown<T: Copy + PartialEq>(ui: &mut Ui, label: &str, current: T, options: &[(T, &str)]) -> T {
    ui.strong(label);
    let mut value = current;
    let width = ui.available_width();
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 34.;
        ui.spacing_mut().button_padding.x = 10.;
        egui::ComboBox::from_id_salt(("share_rule", label))
            .width(width)
            .height(252.)
            .selected_text(
                options
                    .iter()
                    .find(|(v, _)| *v == current)
                    .map_or("Choose…", |o| o.1),
            )
            .show_ui(ui, |ui| {
                let t = crate::motion::popup(ui, ui.id().with(label), crate::motion::reduced(ui.ctx()));
                crate::motion::dropdown(ui, egui::vec2(width, (options.len() as f32 * 40.).min(252.)), t);
                ui.set_min_width((width - 16.).max(1.));
                for &(v, name) in options {
                    ui.selectable_value(&mut value, v, name);
                }
            });
    });
    value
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
    if !draft.choosing && draft.query != draft.target_path {
        draft.query.clone_from(&draft.target_path);
    }
    ui.strong(if files { "File" } else { "Folder" });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let width = ui.available_width() - if files { 0. } else { 142. };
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
            .fill(tokens.field_fill)
            .stroke(Stroke::new(
                1.,
                if focused {
                    tokens.accent
                } else {
                    tokens.divider
                },
            ))
            .inner_margin(egui::Margin::symmetric(8, 3))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.set_width((width - 18.).max(44.));
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 34.).max(12.);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut draft.query)
                            .id(id)
                            .frame(Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .desired_width(w)
                            .min_size(vec2(w, 30.))
                            .align(egui::Align2::LEFT_CENTER)
                            .hint_text(if files {
                                "Search files or paths"
                            } else {
                                "Search folders or paths"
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
                });
            });
        if !files
            && ui
                .add_sized([136., 38.], Button::new("Browse This PC…").corner_radius(8))
                .clicked()
        {
            *action = ShellAction::BrowseShareFolder;
        }
    });
    if !draft.choosing {
        if draft.scope_kind == "folder"
            && !state.root_folders.iter().any(|r| {
                valor_core::path_utils::path_is_within(Path::new(&draft.target_path), &r.path)
            })
        {
            ui.small("Saving adds this folder and scans its subfolders. Existing exclusions still apply.");
        }
        return;
    }
    let choices = draft
        .candidates
        .get_or_insert_with(|| candidates(state, items, files));
    let query = draft.query.to_lowercase().replace('\\', "/");
    let terms: Vec<_> = query.split_whitespace().collect();
    let matches: Vec<_> = choices
        .iter()
        .filter(|(key, _)| terms.iter().all(|q| key.contains(q)))
        .collect();
    index = index.min(matches.len().saturating_sub(1));
    ui.data_mut(|d| d.insert_temp(cursor, index));
    if matches.is_empty() {
        ui.label(if files {
            "No matching library files."
        } else {
            "Use Browse This PC to select another folder."
        });
    }
    let mut picked = accept.then_some(index);
    let mut list = ScrollArea::vertical()
        .id_salt("share_matches")
        .max_height(146.);
    if moved {
        list = list.vertical_scroll_offset(
            index.saturating_sub(2) as f32 * (32. + ui.spacing().item_spacing.y),
        );
    }
    list.show_rows(ui, 32., matches.len(), |ui, range| {
        for i in range {
            let path = &matches[i].1;
            let button = Button::new("")
                .left_text(path.as_str())
                .truncate()
                .fill(if i == index {
                    tokens.hover_fill
                } else {
                    tokens.field_fill
                })
                .min_size(vec2(ui.available_width(), 32.));
            if ui
                .push_id(i, |ui| ui.add(button).on_hover_text(path))
                .inner
                .clicked()
            {
                picked = Some(i);
            }
        }
    });
    if let Some((_, path)) = picked.and_then(|i| matches.get(i).copied()) {
        draft.target_path.clone_from(path);
        draft.query.clone_from(path);
        draft.choosing = false;
        draft.error_msg = None;
        ui.memory_mut(|m| m.surrender_focus(id));
    }
}

fn settings(ui: &mut Ui, draft: &mut ShareModalState) {
    ui.columns(2, |cols| {
        let access = dropdown(
            &mut cols[0],
            "Access",
            draft.access.as_str(),
            &[
                ("open", "Anyone on this network"),
                ("password", "Require password"),
                ("private", "Direct requests only"),
            ],
        );
        if draft.access != access {
            draft.access = access.to_owned();
            draft.error_msg = None;
        }
        (draft.one_play_only, draft.duration_mins) = dropdown(
            &mut cols[1],
            "Duration",
            (draft.one_play_only, draft.duration_mins),
            &[
                ((false, 0), "Always"),
                ((true, 0), "One play"),
                ((false, 60), "1 hour"),
                ((false, 360), "6 hours"),
                ((false, 1440), "24 hours"),
                ((false, 10080), "7 days"),
            ],
        );
    });
    if draft.access == "password" {
        ui.columns(2, |cols| {
            cols[0].add(
                egui::TextEdit::singleline(&mut draft.username).hint_text("Username (optional)"),
            );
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
    let palette = crate::music_eq::palette(
        tokens,
        state.settings.skin_id.eq_ignore_ascii_case("netflix"),
    );
    let tokens = &palette;
    let mut close = false;
    let modal = Modal::new(Id::unique("share_rule_editor"))
        .frame(Frame::new().fill(tokens.chrome_bg).stroke(Stroke::new(1., tokens.divider))
            .inner_margin(22).corner_radius(20))
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 72.).clamp(230., 548.));
            ui.horizontal(|ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(40.,40.),egui::Sense::hover());
                ui.painter().rect_filled(icon,12,tokens.soft_accent);
                crate::icons::paint_asset(ui.painter(),icon.shrink(9.),"folder-plus",tokens.text_primary);
                ui.vertical(|ui| {
                    ui.label(RichText::new("New sharing rule").strong().size(18.).color(tokens.text_primary));
                    ui.label(RichText::new("Choose what to share and who can access it.").size(12.).color(tokens.text_secondary));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui.add_sized([30., 30.], Button::new("×")).on_hover_text("Close").clicked();
                });
            });
            ui.add_space(12.);
            ScrollArea::vertical().id_salt("rule_form").auto_shrink([false,true]).max_height((ctx.content_rect().height()-170.).max(100.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 7.;
                    ui.spacing_mut().interact_size.y = 36.;
                    ui.visuals_mut().extreme_bg_color = tokens.field_fill;
                    let widgets = &mut ui.visuals_mut().widgets;
                    widgets.inactive.weak_bg_fill = tokens.field_fill;
                    widgets.inactive.bg_fill = tokens.field_fill;
                    widgets.inactive.bg_stroke = Stroke::new(1.,tokens.divider);
                    for w in [&mut widgets.inactive,&mut widgets.hovered,&mut widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(10);
                    }
                    let scope = dropdown(ui, "What to share", draft.scope_kind.as_str(), &[
                        ("folder", "Folder and subfolders"), ("item", "Single library file"),
                        ("all", "Entire library")]);
                    if scope != draft.scope_kind {
                        draft.scope_kind = scope.to_owned();
                        draft.target_path.clear();
                        draft.query.clear();
                        draft.candidates = None;
                        draft.error_msg = None;
                        draft.choosing = draft.scope_kind != "all";
                    }
                    if draft.scope_kind != "all" {
                        ui.add_space(5.);
                        choose(ui, &mut draft, state, items, action, tokens);
                    }
                    ui.add_space(5.);
                    Frame::new().fill(tokens.window_bg).corner_radius(12).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        settings(ui, &mut draft);
                    });
                    ui.add_space(4.);
                    ui.label(RichText::new("File rules override folder rules. The closest folder takes priority over the library.").size(12.).color(tokens.text_secondary));
                    if let Some(error) = &draft.error_msg { ui.colored_label(tokens.danger_text, error); }
                });
            ui.add_space(14.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ready = !draft.choosing && (draft.scope_kind == "all" || !draft.target_path.is_empty());
                if ui.add_enabled(ready, Button::new(RichText::new("Create rule").strong().color(tokens.text_on_accent))
                    .fill(tokens.accent).min_size(vec2(122., 38.)).corner_radius(12)).clicked() {
                    if draft.scope_kind != "all" && state.is_path_excluded(Path::new(&draft.target_path)) {
                        draft.error_msg = Some("This location is excluded. Include it in This PC first or choose another folder.".into());
                    } else if draft.access == "password" && draft.password.trim().is_empty() {
                        draft.error_msg = Some("Enter a password for protected sharing.".into());
                    } else {
                        let label = if draft.scope_kind == "all" { "Entire Library".to_owned() } else {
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
                close |= ui.add_sized([82., 36.], Button::new("Cancel").fill(tokens.field_fill).corner_radius(12)).clicked();
            });
        });
    if !close && !modal.should_close() {
        state.share_modal = Some(draft);
    }
}

use crate::{shell::ShellAction, shell_state::ShellState};
use std::path::PathBuf;

pub fn show(ctx: &egui::Context, state: &mut ShellState, action: &mut ShellAction) {
    let Some(root) = state.exclude_modal_root.clone() else {
        return;
    };
    let mut current = state
        .exclude_modal_current
        .clone()
        .filter(|p| valor_core::path_utils::directory_in_root(p, &root))
        .unwrap_or_else(|| root.clone());
    let mut close = false;
    use egui::{Align, Button, Color32, Layout, RichText};
    use crate::dialog_style::{dismiss_cross, MUTED};
    let modal = egui::Modal::new(egui::Id::unique("exclude_subfolder"))
        .frame(crate::more::frame().fill(Color32::from_rgb(26,25,29)).corner_radius(16).inner_margin(18))
        .show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 60.).clamp(210., 432.));
        ui.spacing_mut().item_spacing.y = 8.;
        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Exclude subfolder").size(19.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = dismiss_cross(ui));
        });
        let path = root.display().to_string();
        ui.add(egui::Label::new(RichText::new(&path).size(13.).color(MUTED)).truncate()).on_hover_text(path);
        if !root.is_dir() {
            ui.label("The parent folder is unavailable.");
        } else {
            if current != root {
                if ui.add(Button::new("↑ Parent").corner_radius(16).min_size(egui::vec2(92.,32.))).clicked() {
                    current.pop();
                    if !valor_core::path_utils::directory_in_root(&current, &root) {
                        current = root.clone();
                    }
                }
                if let Ok(relative) = current.strip_prefix(&root) {
                    ui.strong(relative.display().to_string());
                }
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt(&current)
                .max_height(ctx.content_rect().height() * 0.52)
                .show(ui, |ui| {
                    let Ok(entries) = std::fs::read_dir(&current) else {
                        ui.label("Could not read this folder.");
                        return;
                    };
                    let mut dirs: Vec<PathBuf> = entries
                        .flatten()
                        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                        .map(|e| e.path())
                        .filter(|p| {
                            let name = p.file_name().unwrap_or_default().to_string_lossy();
                            !name.starts_with('.')
                                && !name.eq_ignore_ascii_case("$recycle.bin")
                                && !name.eq_ignore_ascii_case("System Volume Information")
                                && valor_core::path_utils::directory_in_root(p, &root)
                        })
                        .collect();
                    dirs.sort();
                    if dirs.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.add_space(14.);
                            let (r, _) = ui.allocate_exact_size(egui::vec2(28.,28.), egui::Sense::hover());
                            crate::icons::paint_asset(ui.painter(), r, "folder", MUTED);
                            ui.label(RichText::new("No subfolders here.").size(14.).color(MUTED));
                            ui.add_space(14.);
                        });
                    }
                    for (index, dir) in dirs.into_iter().enumerate() {
                        if index > 0 { ui.separator(); }
                        let excluded = state.is_path_excluded(&dir);
                        ui.horizontal(|ui| {
                            let name = dir.file_name().unwrap_or_default().to_string_lossy();
                            if ui
                                .add_sized(
                                    [(ui.available_width() - 94.).max(1.), 36.],
                                    egui::Button::new(format!("▸  {name}"))
                                        .truncate()
                                        .frame(false),
                                )
                                .on_hover_text(name.as_ref())
                                .clicked()
                            {
                                current = dir.clone();
                            }
                            if ui
                                .add_sized([82.,32.], Button::new(if excluded { "Restore" } else { "Exclude" }).corner_radius(16).fill(crate::more::HOVER))
                                .clicked()
                                && valor_core::path_utils::directory_in_root(&dir, &root)
                            {
                                *action = if excluded {
                                    ShellAction::IncludeSubfolder(dir)
                                } else {
                                    ShellAction::ExcludeSubfolder(dir)
                                };
                                close = true;
                            }
                        });
                    }
                });
        }
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close |= ui.add_sized([88.,34.], Button::new(crate::tr("Close")).fill(crate::more::HOVER).corner_radius(17)).clicked();
        });
    });
    if close || modal.should_close() {
        state.exclude_modal_root = None;
        state.exclude_modal_current = None;
    } else {
        state.exclude_modal_current = Some(current);
    }
}

#[test]
fn exclusion_picker_resets_outside_path_and_keeps_settings_open() {
    let ctx = egui::Context::default();
    let mut state = ShellState::new();
    let root = std::env::current_dir().unwrap();
    state.open_settings();
    state.exclude_modal_root = Some(root.clone());
    state.exclude_modal_current = root.parent().map(PathBuf::from);
    let mut out = ctx.run_ui(Default::default(), |ui| {
        show(ui.ctx(), &mut state, &mut ShellAction::None);
    });
    out.textures_delta.clear();
    assert_eq!(state.exclude_modal_current, Some(root));
    assert!(state.dismiss_overlay(&ctx));
    assert!(state.exclude_modal_root.is_none());
    assert!(state.in_settings());
}


#[test]
fn empty_folder_dismisses_without_excluding() {
    let root = std::env::temp_dir().join(format!("valor-empty-picker-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let ctx = egui::Context::default();
    let mut state = ShellState::new();
    state.exclude_modal_root = Some(root.clone());
    let mut target = None;
    for n in 0..5 {
        let mut input = egui::RawInput { time: Some(n as f64 * 0.25), ..Default::default() };
        if n >= 3 {
            let pos = target.expect("red dismiss control");
            input.events = vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed: n == 3, modifiers: Default::default(),
            }];
        }
        let mut action = ShellAction::None;
        let mut out = ctx.run_ui(input, |ui| show(ui.ctx(), &mut state, &mut action));
        out.textures_delta.clear();
        assert!(matches!(action, ShellAction::None));
        if n == 2 {
            assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "No subfolders here.")));
            target = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == egui::Color32::from_rgb(255,63,79) =>
                    Some(points[0].lerp(points[1], 0.5)),
                _ => None,
            });
        }
    }
    std::fs::remove_dir(root).unwrap();
    assert!(state.exclude_modal_root.is_none());
}

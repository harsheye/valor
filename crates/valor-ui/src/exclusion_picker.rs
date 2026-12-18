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
    let modal = egui::Modal::new(egui::Id::unique("exclude_subfolder")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.).clamp(260., 520.));
        ui.heading("Exclude subfolder");
        ui.label(root.display().to_string());
        if !root.is_dir() {
            ui.label("The parent folder is unavailable.");
        } else {
            if current != root {
                if ui.button("↑ Parent").clicked() {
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
                        ui.label("No subfolders here.");
                    }
                    for dir in dirs {
                        let excluded = state.is_path_excluded(&dir);
                        ui.horizontal(|ui| {
                            let name = dir.file_name().unwrap_or_default().to_string_lossy();
                            if ui
                                .add_sized(
                                    [ui.available_width() - 90., 30.],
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
                                .button(if excluded { "Restore" } else { "Exclude" })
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
        close |= ui.button("Close").clicked();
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
    state.settings_modal_open = true;
    state.exclude_modal_root = Some(root.clone());
    state.exclude_modal_current = root.parent().map(PathBuf::from);
    let mut out = ctx.run_ui(Default::default(), |ui| {
        show(ui.ctx(), &mut state, &mut ShellAction::None);
    });
    out.textures_delta.clear();
    assert_eq!(state.exclude_modal_current, Some(root));
    assert!(state.dismiss_overlay(&ctx));
    assert!(state.exclude_modal_root.is_none());
    assert!(state.settings_modal_open);
}

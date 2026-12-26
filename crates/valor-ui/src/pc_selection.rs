use crate::{
    shell::ShellAction,
    shell_state::{ShellState, ThisPcViewMode},
};
use egui::{Color32, Key, Response, Ui};
use std::path::{Path, PathBuf};
use valor_core::models::MediaItem;

struct Drag(Vec<PathBuf>);

pub fn files(state: &ShellState) -> &[MediaItem] {
    if state.this_pc_view == ThisPcViewMode::Columns {
        if let Some(folder) = state
            .folder_cache
            .folder_cards
            .iter()
            .find(|f| Some(&f.path) == state.this_pc_column_selected.as_ref())
        {
            return &folder.kids;
        }
    }
    &state.folder_cache.visible_videos
}

fn selected(state: &ShellState) -> Vec<PathBuf> {
    files(state)
        .iter()
        .filter(|v| state.selected_media.contains(&v.id))
        .map(|v| PathBuf::from(&v.file_path))
        .filter(|p| p.is_absolute())
        .collect()
}
fn group(state: &ShellState, path: PathBuf) -> Vec<PathBuf> {
    let paths = selected(state);
    if paths.contains(&path) {
        paths
    } else {
        vec![path]
    }
}

pub fn interact(
    ui: &Ui,
    resp: &Response,
    state: &mut ShellState,
    id: &str,
    path: &str,
    accent: Color32,
) -> bool {
    if !Path::new(path).is_absolute() {
        return false;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        resp.dnd_set_drag_payload(Drag(group(state, path.into())));
    }
    let m = ui.input(|i| i.modifiers);
    let toggle = m.command || m.ctrl;
    let handled = resp.clicked()
        && (toggle || m.shift || state.select_mode || !state.selected_media.is_empty());
    if handled {
        if m.shift {
            let list = files(state);
            let end = list.iter().position(|v| v.id == id).unwrap_or(0);
            let start = list
                .iter()
                .position(|v| Some(&v.id) == state.pc_anchor.as_ref())
                .unwrap_or(end);
            let range: Vec<_> = list
                .iter()
                .take(start.max(end) + 1)
                .skip(start.min(end))
                .filter(|v| Path::new(&v.file_path).is_absolute())
                .map(|v| v.id.clone())
                .collect();
            if !toggle {
                state.selected_media.clear()
            }
            state.selected_media.extend(range);
        } else {
            state.pc_anchor = Some(id.into());
            if !state.select_mode && !toggle {
                state.selected_media.clear()
            }
            if !state.selected_media.remove(id) {
                state.selected_media.insert(id.into());
            }
        }
    }
    if state.selected_media.contains(id) {
        ui.painter()
            .rect_filled(resp.rect, 6, accent.gamma_multiply(0.18));
        ui.painter().rect_stroke(
            resp.rect,
            6,
            egui::Stroke::new(2., accent),
            egui::StrokeKind::Inside,
        );
    }
    handled
}

/// Native file drags are delivered as raw input, separate from egui's internal payloads.
pub fn external_drop(ui: &Ui, folder: Option<&Path>, action: &mut ShellAction) {
    let paths: Vec<_> = ui.ctx().input_mut(|i| {
        i.raw
            .dropped_files
            .drain(..)
            .map(|f| f.path().to_owned())
            .collect()
    });
    if !paths.is_empty() {
        *action = ShellAction::ImportFiles(paths, folder.map(Path::to_owned));
    }
}

pub fn explorer_drop(ui: &Ui, state: &ShellState, action: &mut ShellAction) {
    let folder = state.selected_folder.as_deref();
    if ui.input(|i| !i.raw.hovered_files.is_empty()) {
        let label = match folder {
            Some(p) if p.is_absolute() => "Drop to copy here or onto a folder",
            Some(_) => "Choose a local folder to import files",
            None => "Drop on a local folder or release to choose one",
        };
        let rect = ui.max_rect();
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("pc_import_hint"),
        ));
        let banner = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.bottom() - 24.),
            egui::vec2(360., 36.),
        );
        painter.rect_filled(banner, 8, Color32::from_black_alpha(215));
        painter.text(
            banner.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(14.),
            Color32::WHITE,
        );
    }
    external_drop(ui, folder, action);
}

pub fn target(ui: &Ui, r: &Response, path: &Path, accent: Color32, action: &mut ShellAction) {
    let native = r.contains_pointer()
        && ui.input(|i| !i.raw.hovered_files.is_empty() || !i.raw.dropped_files.is_empty());
    if native {
        external_drop(ui, Some(path), action);
    }
    if !path.is_absolute() || !native && r.dnd_hover_payload::<Drag>().is_none() {
        return;
    }
    ui.painter().rect_stroke(
        r.rect,
        6,
        egui::Stroke::new(2., accent),
        egui::StrokeKind::Inside,
    );
    if let Some(payload) = r.dnd_release_payload::<Drag>() {
        *action = ShellAction::MoveFiles(payload.0.clone(), Some(path.to_owned()));
    }
}

pub fn footer(ui: &mut Ui, state: &mut ShellState, action: &mut ShellAction) -> bool {
    if let Some(payload) = egui::DragAndDrop::payload::<Drag>(ui.ctx()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(pos) = ui.ctx().pointer_hover_pos() {
            egui::Area::new(egui::Id::unique("pc_drag_count"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .fixed_pos(pos + egui::vec2(14., 14.))
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(format!("Move {} selected", payload.0.len()));
                    });
                });
        }
    }
    let keyboard = !ui.ctx().egui_wants_keyboard_input()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.ctx().memory(|m| m.top_modal_layer().is_none());
    if keyboard && ui.input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(Key::A))
    {
        state.selected_media = files(state)
            .iter()
            .filter(|v| Path::new(&v.file_path).is_absolute())
            .map(|v| v.id.clone())
            .collect();
    }
    if state.selected_media.is_empty() {
        if state.select_mode
            && files(state)
                .iter()
                .any(|v| Path::new(&v.file_path).is_absolute())
        {
            ui.horizontal(|ui| {
                ui.label("Click files to select");
                if ui.button("Select all").clicked() {
                    state.selected_media = files(state)
                        .iter()
                        .filter(|v| Path::new(&v.file_path).is_absolute())
                        .map(|v| v.id.clone())
                        .collect();
                }
                if ui.button("Cancel").clicked()
                    || keyboard && ui.input(|i| i.key_pressed(Key::Escape))
                {
                    state.select_mode = false;
                    state.pc_anchor = None;
                }
            });
            return true;
        }
        return false;
    }
    let paths = selected(state);
    if paths.is_empty() {
        return false;
    }
    match action {
        ShellAction::MoveFile(p) if paths.contains(p) => {
            *action = ShellAction::MoveFiles(paths.clone(), None)
        }
        ShellAction::DeleteFile(p) if paths.contains(p) => {
            *action = ShellAction::DeleteFiles(paths.clone())
        }
        _ => {}
    }
    ui.horizontal(|ui| {
        ui.label(format!("{} selected", paths.len()));
        if ui.button("Move to…").clicked() {
            *action = ShellAction::MoveFiles(paths.clone(), None)
        }
        if ui.button("Delete…").clicked()
            || keyboard
                && ui.input(|i| {
                    i.key_pressed(Key::Delete)
                        || i.modifiers.command && i.key_pressed(Key::Backspace)
                })
        {
            *action = ShellAction::DeleteFiles(paths)
        }
        if ui.button("Clear").clicked() || keyboard && ui.input(|i| i.key_pressed(Key::Escape)) {
            state.selected_media.clear();
            state.pc_anchor = None;
            state.select_mode = false;
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Debug)]
    struct NativeFile(PathBuf);
    impl egui::DroppedFile for NativeFile {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            unreachable!()
        }
    }

    #[test]
    fn this_pc_finder_routes_drop_once() {
        let ctx = egui::Context::default();
        let mut state = ShellState::new();
        let root = std::env::temp_dir().join("library");
        state.selected_folder = Some(root.clone());
        let child = root.join("child");
        let src = std::env::temp_dir().join("from-finder.mp4");
        let frame = |pos, drop| {
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 600.),
                )),
                ..Default::default()
            };
            raw.events.push(egui::Event::PointerMoved(pos));
            if drop {
                raw.dropped_files
                    .push(std::sync::Arc::new(NativeFile(src.clone())));
            }
            let mut action = ShellAction::None;
            let mut out = ctx.run_ui(raw, |ui| {
                let response = ui.allocate_rect(
                    egui::Rect::from_min_max(egui::pos2(30., 30.), egui::pos2(200., 90.)),
                    egui::Sense::click(),
                );
                target(ui, &response, &child, Color32::WHITE, &mut action);
                explorer_drop(ui, &state, &mut action);
                assert!(ui.input(|i| i.raw.dropped_files.is_empty()));
            });
            out.textures_delta.clear();
            action
        };
        let inside = egui::pos2(80., 60.);
        frame(inside, false);
        assert_eq!(
            frame(inside, true),
            ShellAction::ImportFiles(vec![src.clone()], Some(child.clone()))
        );
        assert_eq!(
            frame(egui::pos2(400., 300.), true),
            ShellAction::ImportFiles(vec![src.clone()], Some(root))
        );
    }
}

use super::*;
mod library;
mod dialog;
pub(super) use dialog::queue_style;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct QueuePicker {
    tab: usize,
    query: String,
    link: String,
    library: library::Library,
    playlist: Option<String>,
    error: Option<&'static str>,
}

impl ValorShellApp {
    pub(super) fn queue_sources(&mut self, ctx: &egui::Context, show: bool, files: &mut bool) {
        if show {
            self.network.queue_picker = Some(QueuePicker::default());
        }
        let Some(mut picker) = self.network.queue_picker.take() else {
            return;
        };
        if matches!(self.state.settings.skin_id.as_str(), "netflix" | "oled-black") {
            match picker.dialog(ctx, &self.state, &mut self.textures) {
                dialog::Action::Close => return,
                dialog::Action::Files => {
                    *files = true;
                    return;
                }
                dialog::Action::Add if picker.tab == 2 => {
                    tracing::debug!("Inspecting queue link");
                    self.network.queue_link(picker.link.trim().to_owned());
                    return;
                }
                dialog::Action::Add => {
                    let paths = if picker.tab == 0 {
                        picker.library.paths()
                    } else {
                        self.state.playlists.iter()
                            .find(|list| Some(&list.id) == picker.playlist.as_ref())
                            .map(|list| self.playlist_media_paths(&list.item_ids))
                            .unwrap_or_default()
                    };
                    if !paths.is_empty() {
                        tracing::debug!(count = paths.len(), tab = picker.tab, "Adding media to queue");
                        self.apply_shell_action(ShellAction::EnqueueMedia(paths), ctx);
                        return;
                    }
                    tracing::warn!(tab = picker.tab, "Queue selection has no available media");
                    picker.error = Some("No available media in this selection");
                }
                dialog::Action::Keep => {}
            }
            self.network.queue_picker = Some(picker);
            return;
        }
        let mut paths = Vec::new();
        let mut inspect = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("player-queue-sources")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width()-60.).clamp(250., 470.));
            ui.heading("Add to queue");
            ui.horizontal_wrapped(|ui| {
                for (index, name) in ["Library", "Playlists", "Network"].iter().enumerate() {
                    ui.selectable_value(&mut picker.tab, index, *name);
                }
                if ui.button("Files…").clicked() {
                    *files = true;
                    close = true;
                }
            });
            ui.separator();
            match picker.tab {
                0 => {
                    ui.add(egui::TextEdit::singleline(&mut picker.query).hint_text("Search movies and episodes").desired_width(f32::INFINITY));
                    let query = picker.query.trim().to_lowercase();
                    egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.5).show(ui, |ui| {
                        let mut found = false;
                        for item in self.state.library_cache.active_items.iter().filter(|m| !m.is_missing && !m.file_path.is_empty()) {
                            let title = match (item.season_number, item.episode_number) {
                                (Some(s), Some(e)) => format!("{} · S{s:02}E{e:02}", item.series_id.as_ref().unwrap_or(&item.title)),
                                _ => item.title.clone(),
                            };
                            if !query.is_empty() && !title.to_lowercase().contains(&query) { continue; }
                            found = true;
                            if ui.selectable_label(false, title).clicked() { paths.push(PathBuf::from(&item.file_path)); }
                        }
                        if !found { ui.weak("No available titles"); }
                    });
                }
                1 => {
                    egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.5).show(ui, |ui| {
                        if self.state.playlists.is_empty() { ui.weak("No playlists yet"); }
                        for list in &self.state.playlists {
                            if ui.selectable_label(false, format!("{} · {}", list.name, list.item_ids.len())).clicked() {
                                paths = self.playlist_media_paths(&list.item_ids);
                            }
                        }
                    });
                }
                _ => {
                    let edit = ui.add(egui::TextEdit::singleline(&mut picker.link).hint_text("Video or ZIP URL").desired_width(f32::INFINITY));
                    let valid = matches!(picker.link.trim().split_once("://"), Some(("https" | "http", rest)) if !rest.is_empty());
                    inspect = ui.add_enabled(valid, egui::Button::new("Add link")).clicked()
                        || valid && edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
            }
            ui.separator();
            close |= ui.button("Cancel").clicked();
        });
        if close || modal.should_close() {
            return;
        }
        if inspect {
            self.network.queue_link(picker.link.trim().to_owned());
        } else if !paths.is_empty() {
            self.apply_shell_action(ShellAction::EnqueueMedia(paths), ctx);
        } else {
            self.network.queue_picker = Some(picker);
        }
    }
}

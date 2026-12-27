use crate::{
    shell::{format_file_size, format_gallery_duration, ShellAction},
    shell_state::{LibrarySubView, NavItem, ShellState},
    shell_tokens::ShellTokens,
    view_models::LibraryTab,
};
use egui::{vec2, Color32, Frame, Id, Mesh, Modal, Rect, RichText, Stroke, Ui};
use valor_core::models::MediaItem;

fn palette(state: &ShellState) -> ([u8; 3], [u8; 3], f32, f32) {
    use NavItem::*;
    if state.selected_folder.is_some()
        || (state.selected_nav == Library && state.library_subview == LibrarySubView::Folders)
    {
        return ([57, 169, 193], [55, 95, 204], 0.08, 0.04);
    }
    match state.selected_nav {
        Home => ([196, 75, 125], [93, 58, 190], 0.75, 0.0),
        Library if state.library_subview == LibrarySubView::Favourites => {
            ([232, 69, 111], [181, 72, 171], 0.1, 0.35)
        }
        Library if state.library_tab == LibraryTab::Series => {
            ([52, 137, 226], [113, 54, 207], 0.88, 0.1)
        }
        Library if state.library_tab == LibraryTab::Videos => {
            ([38, 183, 147], [54, 121, 187], 0.4, 0.0)
        }
        Library if state.library_tab == LibraryTab::Movies => {
            ([137, 83, 229], [220, 106, 57], 0.22, 0.0)
        }
        Library | Playlists | Music => ([233, 152, 61], [190, 63, 103], 0.86, 0.28),
        Servers => ([37, 159, 230], [51, 197, 181], 0.95, 0.65),
        Scans => ([92, 173, 112], [182, 156, 63], 0.12, 0.82),
        Stats => ([113, 121, 231], [89, 181, 202], 0.55, 0.04),
        History => ([178, 36, 60], [95, 46, 75], 0.06, 0.0),
        Settings => ([93, 128, 175], [125, 101, 183], 0.4, 0.1),
        Theme => ([177, 97, 213], [75, 141, 180], 0.82, 0.0),
    }
}

pub fn paint(ui: &Ui, rect: Rect, state: &ShellState, light: bool) {
    let (a, b, x, y) = palette(state);
    let mut mesh = Mesh::default();
    for row in 0..=12 {
        for col in 0..=20 {
            let u = col as f32 / 20.;
            let v = row as f32 / 12.;
            let glow = |x: f32, y: f32| (-4. * (u - x).powi(2) - 3.8 * (v - y).powi(2)).exp();
            let first = glow(x, y);
            let second = 0.58 * glow(1. - x, 1. - y);
            let sum = (first + second).max(0.001);
            let channel = |i: usize| ((a[i] as f32 * first + b[i] as f32 * second) / sum) as u8;
            let alpha = if light { 36. } else { 54. };
            mesh.colored_vertex(
                rect.min + vec2(rect.width() * u, rect.height() * v),
                Color32::from_rgba_unmultiplied(
                    channel(0),
                    channel(1),
                    channel(2),
                    (sum * alpha) as u8,
                ),
            );
            if row > 0 && col > 0 {
                let n = row * 21 + col;
                mesh.add_triangle(n - 22, n - 21, n);
                mesh.add_triangle(n - 22, n, n - 1);
            }
        }
    }
    ui.painter().add(mesh);
}

fn media_fields(state: &ShellState, m: &MediaItem) -> Vec<(&'static str, String)> {
    let meta = state
        .video_metadata
        .read()
        .get(&m.file_path)
        .cloned()
        .unwrap_or_default();
    let mut fields = Vec::new();
    if let Some((s, e)) = m.season_number.zip(m.episode_number) {
        fields.push(("Episode", format!("S{s:02}E{e:02}")));
    }
    if m.duration > 0. {
        fields.push(("Duration", format_gallery_duration(m.duration)));
    }
    if let Some((w, h)) = meta.size.or_else(|| m.width.zip(m.height)) {
        fields.push(("Resolution", format!("{w} × {h}")));
    }
    if m.size_bytes > 0 {
        fields.push(("File size", format_file_size(m.size_bytes)));
    }
    if let Some(codec) = &m.video_codec {
        fields.push(("Video", codec.clone()));
    }
    if let Some(codec) = &m.audio_codec {
        fields.push(("Audio", codec.clone()));
    }
    if let Some(date) = meta.recorded {
        fields.push(("Recorded", date.format("%d %b %Y · %H:%M").to_string()));
    }
    if let Some(date) = meta.modified {
        fields.push(("Modified", date.format("%d %b %Y · %H:%M").to_string()));
    }
    if let Some(location) = meta.location {
        fields.push(("Near", location));
    }
    fields
}

pub fn dialogs(
    ui: &Ui,
    state: &mut ShellState,
    tokens: &ShellTokens,
    items: &[MediaItem],
    action: &mut ShellAction,
) {
    let frame = Frame::new()
        .fill(tokens.chrome_bg)
        .stroke(Stroke::new(1., tokens.divider))
        .corner_radius(16)
        .inner_margin(22);
    let screen = ui.ctx().content_rect();
    if let Some(payload) = state.history_ui.repeat_watch.as_ref() {
        let mut confirmed = false;
        let response = Modal::new(Id::unique("repeat_trakt_watch"))
            .frame(frame)
            .show(ui.ctx(), |ui| {
                ui.set_width((screen.width() - 68.).clamp(180., 380.));
                ui.spacing_mut().item_spacing = vec2(10., 12.);
                ui.heading("Mark watched again?");
                let episode = payload
                    .season_number
                    .zip(payload.episode_number)
                    .map(|(s, e)| format!(" · S{s:02}E{e:02}"))
                    .unwrap_or_default();
                ui.strong(format!("{}{episode}", payload.title));
                ui.label("This will add another play to your Trakt watch history.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                    confirmed = ui
                        .add(
                            egui::Button::new(
                                RichText::new("Mark watched again").color(tokens.text_on_accent),
                            )
                            .fill(tokens.accent),
                        )
                        .clicked();
                });
            });
        if confirmed || response.should_close() {
            if let Some(payload) = state
                .history_ui
                .repeat_watch
                .take()
                .filter(|_| confirmed && !state.settings.trakt_access_token.is_empty())
            {
                state
                    .history_ui
                    .trakt
                    .pending
                    .insert(payload.fingerprint.clone());
                *action = ShellAction::MarkTraktWatched(payload);
            }
        }
        return;
    }
    let Some(fp) = state.selected_media_info.as_deref() else {
        return;
    };
    let media = state
        .library_cache
        .active_items
        .iter()
        .chain(items)
        .find(|m| m.fingerprint == fp)
        .or_else(|| state.history_metadata.get(fp));
    let history = state.history_ui.cached_snapshot.as_ref().and_then(|h| {
        h.day_groups
            .iter()
            .flat_map(|d| d.items.iter())
            .find(|i| i.fingerprint == fp)
    });
    if state.selected_nav == NavItem::History
        && state.settings.skin_id.eq_ignore_ascii_case("netflix")
    {
        let mut fields = media.map(|m| media_fields(state, m)).unwrap_or_default();
        if let Some(total) = history.and_then(|h| state.media_telemetry.get(&h.fingerprint)) {
            fields.push(("Skips used (all sessions)", total.skips_used.to_string()));
        }
        if crate::history::netflix::media_info(ui.ctx(), media, history, fields) {
            state.selected_media_info = None;
        }
        return;
    }
    let response = Modal::new(Id::unique("media_information"))
        .frame(frame)
        .show(ui.ctx(), |ui| {
            ui.set_width((screen.width() - 68.).clamp(180., 480.));
            ui.spacing_mut().item_spacing = vec2(10., 10.);
            ui.heading("Media information");
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 185.).max(80.))
                .show(ui, |ui| {
                    if let Some(m) = media {
                        ui.strong(&m.title);
                        let local = !crate::media_pages::card_is_remote(&m.file_path);
                        let fields = media_fields(state, m);
                        for (name, value) in fields {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_sized(
                                    [98., 20.],
                                    egui::Label::new(
                                        RichText::new(name).color(tokens.text_secondary),
                                    )
                                    .halign(egui::Align::Min),
                                );
                                ui.label(value);
                            });
                        }
                        if local {
                            ui.separator();
                            ui.add(egui::Label::new(&m.file_path).wrap().selectable(true));
                            if ui.button("Copy file path").clicked() {
                                ui.ctx().copy_text(m.file_path.clone());
                            }
                        } else {
                            ui.label("Remote stream");
                        }
                    } else if let Some(h) = history {
                        ui.strong(&h.title);
                        ui.label(format!(
                            "Last watched {}",
                            h.last_watched.format("%d %b %Y · %H:%M")
                        ));
                        ui.label(&h.overview);
                        if !crate::media_pages::card_is_remote(&h.file_path.to_string_lossy()) {
                            ui.label(h.file_path.display().to_string());
                        }
                    } else {
                        ui.label("This item is no longer in the library.");
                    }
                });
            ui.separator();
            if ui.button("Close").clicked() {
                ui.close();
            }
        });
    if response.should_close() {
        state.selected_media_info = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::trakt::TraktMarkPayload;
    use egui::{Context, Event, Pos2, RawInput};

    fn dialog_frame(
        ctx: &Context,
        state: &mut ShellState,
        events: Vec<Event>,
    ) -> (ShellAction, Vec<(String, Pos2)>) {
        let mut action = ShellAction::None;
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 650.))),
                events,
                ..Default::default()
            },
            |ui| {
                dialogs(ui, state, &ShellTokens::default(), &[], &mut action);
            },
        );
        out.textures_delta.clear();
        let labels = out
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect();
        (action, labels)
    }

    #[test]
    fn repeat_watch_requires_explicit_confirmation() {
        for confirm in [false, true] {
            let mut state = ShellState::new();
            state.settings.trakt_access_token = "test".into();
            let payload = TraktMarkPayload {
                fingerprint: "fp".into(),
                title: "Test show".into(),
                season_number: Some(1),
                episode_number: Some(7),
                imdb_id: None,
                tmdb_id: None,
            };
            assert_eq!(
                state.history_ui.request_watch(payload.clone(), true),
                ShellAction::None
            );
            let ctx = Context::default();
            dialog_frame(&ctx, &mut state, vec![]);
            let (action, labels) = dialog_frame(&ctx, &mut state, vec![]);
            assert_eq!(action, ShellAction::None);
            let pos = labels
                .iter()
                .find(|(label, _)| {
                    label
                        == if confirm {
                            "Mark watched again"
                        } else {
                            "Cancel"
                        }
                })
                .unwrap()
                .1;
            for pressed in [true, false] {
                let (action, _) = dialog_frame(
                    &ctx,
                    &mut state,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
                assert_eq!(
                    action,
                    if !pressed && confirm {
                        ShellAction::MarkTraktWatched(payload.clone())
                    } else {
                        ShellAction::None
                    }
                );
            }
            assert!(state.history_ui.repeat_watch.is_none());
            assert_eq!(state.history_ui.trakt.pending.contains("fp"), confirm);
        }
    }

    #[test]
    fn library_pages_use_distinct_palettes() {
        let mut state = ShellState::new();
        state.selected_nav = NavItem::Library;
        let mut colors = std::collections::HashSet::new();
        for tab in [
            LibraryTab::Movies,
            LibraryTab::Series,
            LibraryTab::Videos,
            LibraryTab::Playlists,
        ] {
            state.library_tab = tab;
            state.library_subview = LibrarySubView::Category;
            assert!(colors.insert(palette(&state).0));
        }
        for view in [LibrarySubView::Folders, LibrarySubView::Favourites] {
            state.library_subview = view;
            assert!(colors.insert(palette(&state).0));
        }
    }
}

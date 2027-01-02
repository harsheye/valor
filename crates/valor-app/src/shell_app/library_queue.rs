use super::*;
use egui::{vec2, Button, Color32, RichText, Stroke};

#[derive(Default)]
pub(super) struct LibraryQueue {
    pub(super) paths: Vec<PathBuf>,
    current: usize,
    expanded: bool,
    position: Option<egui::Pos2>,
}

enum Edit {
    Play(usize),
    Move(usize, usize),
    Remove(usize),
    Clear,
    Add,
}

impl LibraryQueue {
    pub(super) fn append(&mut self, paths: Vec<PathBuf>) {
        if self.paths.is_empty() {
            self.expanded = true;
        }
        self.paths.extend(paths);
    }

    pub(super) fn undo_append(&mut self, start: usize, paths: &[PathBuf]) {
        if self.paths.get(start..) == Some(paths) {
            while self.paths.len() > start {
                self.edit(Edit::Remove(self.paths.len() - 1));
            }
        }
    }

    fn remember(&mut self, snapshot: &valor_player::PlayerSnapshot) {
        if snapshot.queue.is_empty() {
            return;
        }
        if snapshot.queue.len() == 1 && !self.paths.iter().any(|p| p == &snapshot.queue[0].path) {
            return;
        }
        self.paths = snapshot
            .queue
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        self.current = snapshot.queue_index.min(self.paths.len() - 1);
        self.expanded = true;
    }

    fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Move(a, b) => {
                self.paths.swap(a, b);
                if self.current == a {
                    self.current = b;
                } else if self.current == b {
                    self.current = a;
                }
            }
            Edit::Remove(i) => {
                self.paths.remove(i);
                if self.current > i || self.current == self.paths.len() {
                    self.current = self.current.saturating_sub(1);
                }
            }
            Edit::Clear => *self = Self::default(),
            _ => {}
        }
    }
}

impl ValorShellApp {
    pub(super) fn retain_library_queue(&mut self, snapshot: &valor_player::PlayerSnapshot) {
        if self.state.settings.skin_id == "netflix" {
            self.library_queue.remember(snapshot);
            self.network
                .keep_queue_archives(&self.library_queue.paths, &mut self.state);
        } else {
            self.network.release_queued_archives(&mut self.state);
        }
    }

    pub(super) fn library_queue_panel(&mut self, ctx: &egui::Context) {
        if self.state.settings.skin_id != "netflix" {
            return;
        }
        let mut files = false;
        self.queue_sources(ctx, false, &mut files);
        if files {
            if let Some(mut paths) = rfd::FileDialog::new().pick_files() {
                self.music.separate(&mut paths, true);
                self.library_queue.append(paths);
            }
        }
        let queue = &mut self.library_queue;
        let count = queue.paths.len();
        if count == 0 || self.network.queue_picker.is_some() {
            return;
        }
        let edit = draw_queue(ctx, queue, &self.state);
        match edit {
            Some(Edit::Play(i)) => {
                let paths = queue.paths.clone();
                self.open_queue_at(paths, i);
            }
            Some(Edit::Add) => self.network.queue_picker = Some(Default::default()),
            Some(e) => {
                queue.edit(e);
                self.network
                    .keep_queue_archives(&queue.paths, &mut self.state);
            }
            None => {}
        }
    }
}

fn draw_queue(
    ctx: &egui::Context,
    queue: &mut LibraryQueue,
    state: &valor_ui::shell_state::ShellState,
) -> Option<Edit> {
    let count = queue.paths.len();
    let screen = ctx.content_rect();
    let w = (screen.width() - 56.).clamp(222., 370.);
    let mut edit = None;
    let muted = Color32::from_gray(186);
    let button = |s: &str| {
        Button::new(RichText::new(s.to_owned()).size(16.).color(Color32::WHITE))
            .frame(false)
            .min_size(vec2(26., 30.))
    };
    let pos = queue
        .position
        .unwrap_or_else(|| egui::pos2(screen.right() - w - 52., screen.top() + 110.));
    egui::Window::new("Up next")
        .id(egui::Id::unique("netflix-library-queue"))
        .current_pos(pos)
        .movable(false)
        .resizable(false)
        .title_bar(false)
        .auto_sized()
        .frame(
            egui::Frame::new()
                .fill(Color32::from_gray(24))
                .inner_margin(14)
                .corner_radius(14)
                .stroke(Stroke::new(1., Color32::from_white_alpha(38))),
        )
        .show(ctx, |ui| {
            ui.set_width(if queue.expanded { w } else { 150. });
            ui.spacing_mut().item_spacing = vec2(5., 8.);
            let header = ui.horizontal(|ui| {
                let (grip, _) = ui.allocate_exact_size(vec2(20., 22.), egui::Sense::hover());
                for y in [-4., 0., 4.] {
                    let center = grip.center() + vec2(0., y);
                    ui.painter().line_segment(
                        [center - vec2(7., 0.), center + vec2(7., 0.)],
                        Stroke::new(2., stream_ui::RED),
                    );
                }
                ui.label(
                    RichText::new(format!("Up next  ·  {count}"))
                        .strong()
                        .size(16.)
                        .color(Color32::WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(button(if queue.expanded { "−" } else { "+" }))
                        .on_hover_text(if queue.expanded {
                            "Minimize queue"
                        } else {
                            "Show queue"
                        })
                        .clicked()
                    {
                        queue.expanded = !queue.expanded;
                    }
                });
            });
            let mut grip = header.response.rect;
            grip.max.x -= 34.;
            let drag = ui
                .interact(grip, ui.scope_id().with("queue-drag"), egui::Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            if drag.dragged() {
                queue.position =
                    Some(header.response.rect.min - vec2(15., 15.) + drag.drag_delta());
                ctx.request_repaint();
            }
            if !queue.expanded {
                return;
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((screen.height() - 250.).clamp(60., 300.))
                .show_rows(ui, 38., count, |ui, range| {
                    for i in range {
                        let path = &queue.paths[i];
                        let raw = path.to_string_lossy();
                        let cache = &state.library_cache;
                        let title = cache
                            .path_index
                            .get(raw.as_ref())
                            .and_then(|j| cache.active_items.get(*j))
                            .map(|item| item.title.clone())
                            .or_else(|| {
                                state
                                    .all_remote_items
                                    .iter()
                                    .find(|r| r.matches_stream(&raw))
                                    .map(|r| r.playback_title())
                            })
                            .unwrap_or_else(|| {
                                if valor_player::is_network_source(path) {
                                    valor_player::display_name_from_url(&raw)
                                } else {
                                    path.file_stem()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .into_owned()
                                }
                            });
                        ui.horizontal(|ui| {
                            let color = if i == queue.current {
                                Color32::WHITE
                            } else {
                                muted
                            };
                            let title = format!("{}   {}", i + 1, title);
                            if ui
                                .add_sized(
                                    vec2(ui.available_width() - 100., 38.),
                                    Button::new(RichText::new(&title).color(color))
                                        .truncate()
                                        .frame(false),
                                )
                                .on_hover_text(&title)
                                .clicked()
                            {
                                edit = Some(Edit::Play(i));
                            }
                            if ui
                                .add_enabled(i > 0, button("↑"))
                                .on_hover_text("Move up")
                                .clicked()
                            {
                                edit = Some(Edit::Move(i, i - 1));
                            }
                            if ui
                                .add_enabled(i + 1 < count, button("↓"))
                                .on_hover_text("Move down")
                                .clicked()
                            {
                                edit = Some(Edit::Move(i, i + 1));
                            }
                            if ui.add(button("×")).on_hover_text("Remove").clicked() {
                                edit = Some(Edit::Remove(i));
                            }
                        });
                    }
                });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.;
                if ui
                    .add(
                        Button::new(RichText::new("Play queue").strong().color(Color32::BLACK))
                            .fill(Color32::WHITE)
                            .corner_radius(18)
                            .min_size(vec2(108., 34.)),
                    )
                    .clicked()
                {
                    edit = Some(Edit::Play(queue.current));
                }
                if ui.add(button("+ Add")).clicked() {
                    edit = Some(Edit::Add);
                }
                if ui.add(button("Clear")).clicked() {
                    edit = Some(Edit::Clear);
                }
            });
        });
    edit
}

#[test]
fn library_queue_opens_without_playing_and_can_be_dragged() {
    use egui::{Event, PointerButton, Pos2, Rect};
    let mut q = LibraryQueue::default();
    q.append(vec!["First.mkv".into()]);
    let state = valor_ui::shell_state::ShellState::new();
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(940., 600.));
    let mut time = 0.;
    let mut frame = |events| {
        time += 0.25;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                assert!(draw_queue(ui.ctx(), &mut q, &state).is_none());
            },
        );
        out.textures_delta.clear();
        out.shapes
    };
    frame(vec![]);
    frame(vec![]);
    let shapes = frame(vec![]);
    let label = |name: &str| {
        shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    assert!(label("Play queue").y > label("1   First").y);
    let at = label("Up next  ·  1");
    let id = egui::Id::unique("netflix-library-queue");
    let rect = || ctx.memory(|m| m.area_rect(id)).unwrap();
    let prev = rect();
    frame(vec![
        Event::PointerMoved(at),
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
    ]);
    frame(vec![Event::PointerMoved(at - vec2(85., 0.))]);
    frame(vec![Event::PointerMoved(at - vec2(120., 0.))]);
    assert!(rect().left() < prev.left(), "{:?} {:?}", prev, rect());
}

#[test]
fn library_queue_survives_exit_and_follows_reorder() {
    let mut q = LibraryQueue::default();
    q.append(vec!["one".into()]);
    assert!(q.expanded);
    q.append(vec!["two".into()]);
    let mut snap = valor_player::PlayerSnapshot::default();
    snap.queue = q
        .paths
        .iter()
        .map(|p| valor_player::PlayerQueueEntry {
            path: p.clone(),
            title: String::new(),
            duration_secs: None,
        })
        .collect();
    snap.queue_index = 1;
    q.remember(&snap);
    q.edit(Edit::Move(1, 0));
    assert_eq!(q.paths[q.current], PathBuf::from("two"));
    q.edit(Edit::Remove(0));
    assert_eq!(q.paths[q.current], PathBuf::from("one"));
    q.edit(Edit::Clear);
    assert!(q.paths.is_empty());
}

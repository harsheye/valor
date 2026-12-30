use super::*;

fn filename(item: &MediaItem) -> &str {
    if valor_core::network_history::is_network(&item.file_path) {
        return "";
    }
    item.file_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
}

fn episode(item: &MediaItem) -> Option<(u32, u32)> {
    item.season_number
        .zip(item.episode_number)
        .or_else(|| valor_core::path_utils::extract_episode_code(filename(item)))
        .or_else(|| valor_core::path_utils::extract_episode_code(&item.title))
}

pub(in crate::playlists_tab) fn episode_title(item: &MediaItem) -> String {
    let code = match episode(item) {
        Some((s, e)) => format!("S{s:02}E{e:02}"),
        None => match item.episode_number {
            Some(e) => format!("E{e:02}"),
            None => return item.title.clone(),
        },
    };
    if item.title.to_ascii_uppercase().contains(&code) {
        item.title.clone()
    } else {
        format!("{code}   {}", item.title)
    }
}

#[derive(Clone)]
struct Entry {
    title: String,
    detail: String,
    path: String,
    search: String,
    series: String,
    number: Option<(u32, u32)>,
}

#[derive(Default, Clone)]
struct Picker {
    query: String,
    entries: Vec<Entry>,
    results: Vec<usize>,
    selected: HashSet<usize>,
}

impl Picker {
    fn new(pl: &Collection, items: &[MediaItem]) -> Self {
        let ids: HashSet<_> = pl.item_ids.iter().map(String::as_str).collect();
        let paths: HashSet<_> = pl.item_ids.iter().map(|k| k.to_ascii_lowercase()).collect();
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for m in items {
            if m.is_missing
                || ids.contains(m.id.as_str())
                || (!m.fingerprint.is_empty() && ids.contains(m.fingerprint.as_str()))
                || paths.contains(&m.file_path.to_ascii_lowercase())
                || !seen.insert(&m.file_path)
            {
                continue;
            }
            let title = episode_title(m);
            let mut parts = Vec::new();
            if m.duration > 0. {
                parts.push(crate::view_models::format_duration_compact(m.duration));
            }
            if let Some(h) = m.height.filter(|h| *h > 0) {
                parts.push(format!("{h}p"));
            }
            let file = filename(m);
            parts.push(if file.is_empty() {
                "Network video".into()
            } else {
                file.to_owned()
            });
            let number = episode(m);
            let aliases = number
                .map(|(s, e)| format!("s{s}e{e} season {s} episode {e}"))
                .unwrap_or_default();
            let search = format!("{title} {file} {aliases}").to_lowercase();
            entries.push(Entry {
                title,
                detail: parts.join("   ·   "),
                path: m.file_path.clone(),
                search,
                series: m.title.to_lowercase(),
                number,
            });
        }
        entries.sort_by(|a, b| {
            (&a.series, a.number, &a.detail).cmp(&(&b.series, b.number, &b.detail))
        });
        Self {
            results: (0..entries.len()).collect(),
            entries,
            ..Self::default()
        }
    }

    fn filter(&mut self) {
        let q = self.query.to_lowercase();
        let words: Vec<_> = q.split_whitespace().collect();
        self.results.clear();
        self.results.extend(
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| words.iter().all(|w| e.search.contains(w)).then_some(i)),
        );
    }

    fn search(&mut self, ui: &mut Ui, first: bool) -> bool {
        let id = ui.scope_id().with("episode_search");
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        let focus = ui.memory(|m| m.has_focus(id));
        ui.painter().rect(
            r,
            7,
            BG,
            Stroke::new(1., if focus { ACCENT } else { TRACK }),
            StrokeKind::Inside,
        );
        let c = r.left_center() + vec2(18., -1.);
        let stroke = Stroke::new(1.6, SECONDARY_TEXT);
        ui.painter().circle_stroke(c, 6., stroke);
        ui.painter()
            .line_segment([c + vec2(4., 4.), c + vec2(9., 9.)], stroke);
        let edit = ui.place(
            r.shrink2(vec2(36., 6.)),
            egui::TextEdit::singleline(&mut self.query)
                .id(id)
                .font(FontId::proportional(15.))
                .hint_text("Search titles, files or S01E07")
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY)
                .align(Align2::LEFT_CENTER),
        );
        if first {
            edit.request_focus();
        }
        let mut changed = edit.changed();
        if !self.query.is_empty() {
            let end = r.right_center() - vec2(18., 0.);
            icon(ui, end, CnxIcon::CloseX, 16., TEXT);
            if ui
                .interact(
                    Rect::from_center_size(end, Vec2::splat(30.)),
                    id.with("clear"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.query.clear();
                edit.request_focus();
                changed = true;
            }
        }
        if changed || first {
            self.filter();
        }
        changed || first
    }
}

const ROW_HEIGHT: f32 = 66.;

fn result_row(ui: &mut Ui, entry: &Entry, selected: bool, divider: bool) -> bool {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let active = response.hovered() || response.has_focus();
    let ink = if selected || active {
        ACCENT
    } else {
        SECONDARY_TEXT
    };
    if divider {
        ui.painter()
            .hline(r.x_range(), r.top(), Stroke::new(1., TRACK));
    }
    icon(
        ui,
        r.left_center() + vec2(14., 0.),
        CnxIcon::VideoTab,
        19.,
        ink,
    );
    let width = r.width() - 78.;
    line(ui, r.min + vec2(36., 11.), width, &entry.title, 15.5, TEXT);
    line(
        ui,
        r.min + vec2(36., 35.),
        width,
        &entry.detail,
        13.,
        SECONDARY_TEXT,
    );
    icon(
        ui,
        r.right_center() - vec2(19., 0.),
        if selected {
            CnxIcon::Check
        } else {
            CnxIcon::Plus
        },
        20.,
        ink,
    );
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{}\n{}", entry.title, entry.detail))
        .clicked()
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter()
        .hline(r.x_range(), r.top(), Stroke::new(1., TRACK));
}

fn key(pl_id: &str) -> egui::Id {
    egui::Id::unique("netflix_video_picker").with(pl_id)
}
pub(in crate::playlists_tab) fn clear_picker(ctx: &egui::Context, pl_id: &str) {
    ctx.data_mut(|d| d.remove::<Picker>(key(pl_id)));
}

pub(in crate::playlists_tab) fn picker(
    ctx: &egui::Context,
    pl: &Collection,
    items: &[MediaItem],
    action: &mut ShellAction,
) -> bool {
    let id = key(&pl.id);
    let saved = ctx.data_mut(|d| d.remove_temp::<Picker>(id));
    let first = saved.is_none();
    let mut data = saved.unwrap_or_else(|| Picker::new(pl, items));
    let dialog = egui::Modal::new(id)
        .frame(frame())
        .backdrop_color(Color32::from_black_alpha(185))
        .show(ctx, |ui| {
            let close = modal_heading(ui, "Add videos", 534.);
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_space(6.);
            let reset = data.search(ui, first);
            ui.add_space(12.);
            let n = data.results.len();
            let selected = data.selected.len();
            ui.label(
                RichText::new(format!(
                    "{n} result{}    ·    {selected} selected",
                    if n == 1 { "" } else { "s" }
                ))
                .size(13.)
                .color(SECONDARY_TEXT),
            );
            ui.add_space(10.);
            divider(ui);
            let available = (ctx.content_rect().height() - 268.).max(ROW_HEIGHT);
            let height = (available / ROW_HEIGHT).floor().min(7.) * ROW_HEIGHT;
            let mut area = egui::ScrollArea::vertical()
                .id_salt("picker_results")
                .max_height(height)
                .auto_shrink([false, false]);
            if reset {
                area = area.vertical_scroll_offset(0.);
            }
            if n == 0 {
                ui.allocate_ui(vec2(ui.available_width(), height), |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(if data.entries.is_empty() {
                            "No more videos to add"
                        } else {
                            "No matching videos"
                        })
                    });
                });
            } else {
                area.show_rows(ui, ROW_HEIGHT, n, |ui, range| {
                    for index in range {
                        let i = data.results[index];
                        let e = &data.entries[i];
                        let picked = data.selected.contains(&i);
                        if result_row(ui, e, picked, index > 0) {
                            if picked {
                                data.selected.remove(&i);
                            } else {
                                data.selected.insert(i);
                            }
                        }
                    }
                });
            }
            divider(ui);
            ui.add_space(8.);
            footer(ui, "Add selected", !data.selected.is_empty(), false, close)
        });
    if dialog.inner.cancel || dialog.should_close() {
        return false;
    }
    if dialog.inner.submit {
        let item_paths = data
            .entries
            .into_iter()
            .enumerate()
            .filter_map(|(i, e)| data.selected.contains(&i).then_some(e.path))
            .collect();
        *action = ShellAction::AddItemsToPlaylist {
            playlist_id: pl.id.clone(),
            item_paths,
        };
        return false;
    }
    ctx.data_mut(|d| d.insert_temp(id, data));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn episode_search_keeps_selection_and_adds_in_episode_order() {
        let now = chrono::Utc::now();
        let items: Vec<_> = [10, 2, 1]
            .into_iter()
            .map(|n| MediaItem {
                id: n.to_string(),
                title: "Series".into(),
                file_path: format!("/Videos/Series.S01E{n:02}.mkv"),
                season_number: Some(1),
                episode_number: (n != 2).then_some(n),
                fingerprint: format!("fp{n}"),
                peer_metadata: None,
                size_bytes: 0,
                duration: 1800.,
                width: None,
                height: None,
                video_codec: None,
                audio_codec: None,
                is_hdr: false,
                series_id: None,
                is_missing: false,
                created_at: now,
                updated_at: now,
            })
            .collect();
        let pl = Collection {
            id: "test".into(),
            name: "Shows".into(),
            collection_type: "playlist".into(),
            item_ids: vec!["fp1".into()],
            current_index: 0,
            last_played_at: None,
            is_pinned: false,
        };
        let ctx = egui::Context::default();
        let mut action = ShellAction::None;
        let mut run = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 500.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    picker(ui.ctx(), &pl, &items, &mut action);
                },
            );
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.))
                    } else {
                        None
                    }
                })
                .collect::<std::collections::HashMap<_, _>>()
        };
        for _ in 0..3 {
            run(vec![]);
        }
        let initial = run(vec![]);
        assert!(initial["S01E02   Series"].y < initial["S01E10   Series"].y);
        assert!(!initial.contains_key("S01E01   Series"));
        let filtered = run(vec![egui::Event::Text("series s01e10".into())]);
        assert!(!filtered.contains_key("S01E02   Series"), "{filtered:?}");
        let mut click = |pos| {
            for pressed in [true, false] {
                run(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            run(vec![])
        };
        let selected = click(filtered["S01E10   Series"]);
        let all = click(pos2(380., selected["1 result    ·    1 selected"].y - 42.));
        let both = click(all["S01E02   Series"]);
        click(both["Add selected"]);
        assert!(
            matches!(action,ShellAction::AddItemsToPlaylist{item_paths,..} if item_paths==[items[1].file_path.clone(),items[0].file_path.clone()])
        );
    }
}

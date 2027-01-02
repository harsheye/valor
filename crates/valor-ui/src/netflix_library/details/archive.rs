use super::*;

pub struct Archive {
    selection: Option<Selection>,
    pub(super) entries: Vec<(usize, MediaItem)>,
    pub(super) series: Vec<SeriesCardViewModel>,
    positions: Positions,
    initial_positions: Positions,
    history_revision: Option<u64>,
}

pub enum ArchiveAction {
    None,
    Close,
    AddPart,
    ChangeMatch(String),
    Play(usize, f64),
    Queue(Vec<usize>),
    Library(ShellAction),
}

pub(super) struct Controls<'a> {
    pub(super) archive: &'a Archive,
    remember: &'a mut bool,
    action: ArchiveAction,
}

impl Archive {
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }

    pub fn selected_movie(&self) -> Option<&MediaItem> {
        let selection = self.selection.as_ref()?;
        if selection.series.is_some() { return None; }
        self.entries.iter().find(|(_, item)| item.fingerprint == selection.fp).map(|(_, item)| item)
    }

    pub fn selected_series(&self) -> Option<&SeriesCardViewModel> {
        let key = self.selection.as_ref()?.series.as_ref()?;
        self.series.iter().find(|s| &s.series_key == key)
    }

    pub fn closed(&self) -> bool {
        self.selection.is_none()
    }
    pub fn new(entries: Vec<(usize, MediaItem)>, positions: Positions) -> Option<Self> {
        let items: Vec<_> = entries.iter().map(|(_, m)| m.clone()).collect();
        let series =
            crate::view_models::build_series_card_view_models(&items, &positions, &HashMap::new());
        let first = items.first()?;
        let mut archive = Self {
            selection: None,
            entries,
            series,
            initial_positions: positions.clone(),
            positions,
            history_revision: None,
        };
        archive.selection = Some(archive.select(first));
        Some(archive)
    }

    fn select(&self, item: &MediaItem) -> Selection {
        let group = self.series.iter().find(|s| {
            s.episodes
                .iter()
                .any(|ep| ep.fingerprint == item.fingerprint)
        });
        let target = group
            .and_then(|s| crate::view_models::series_play_target(&s.episodes, &self.positions))
            .unwrap_or(item);
        Selection::new(
            &target.fingerprint,
            group.map(|s| s.series_key.as_str()),
            target.season_number,
        )
    }

    fn refresh_history(&mut self, state: &ShellState, positions: &Positions) {
        if self.history_revision == Some(state.data_revision) {
            return;
        }
        self.history_revision = Some(state.data_revision);
        let key = |item: &MediaItem| {
            let fp = &item.fingerprint;
            let details = state.tmdb_library_details.get(fp);
            if item.episode_number == Some(0)
                || (item.episode_number.is_none()
                    && (item.series_id.is_some() || details.is_some_and(|d| d.media_type == "tv")))
            {
                return None;
            }
            let id = state
                .media_telemetry
                .get(fp)
                .and_then(|t| t.tmdb_id)
                .or_else(|| details.map(|d| d.tmdb_id))
                .or_else(|| item.peer_metadata.and_then(|m| m.tmdb_id))
                .filter(|&id| id > 0)?;
            Some(crate::media_stats::canonical_media_key(item, Some(id)))
        };
        let mut latest = HashMap::new();
        let mut record = |key: String, pos: &PlaybackPosition| {
            let current = latest.entry(key).or_insert_with(|| pos.clone());
            if pos.updated_at > current.updated_at {
                *current = pos.clone();
            }
        };
        for (fp, source) in &state.library_cache.source_key_by_fp {
            if let Some(pos) = positions.get(fp) {
                record(source.clone(), pos);
            }
        }
        for remote in &state.all_remote_items {
            if let Some(pos) = positions.get(&remote.fingerprint) {
                if let Some(source) = key(&remote.media_item()) {
                    record(source, pos);
                }
            }
        }
        let mut resolved = self.initial_positions.clone();
        for (_, item) in &self.entries {
            let fp = &item.fingerprint;
            let sibling = key(item).and_then(|k| latest.get(&k));
            for pos in positions.get(fp).into_iter().chain(sibling) {
                if resolved
                    .get(fp)
                    .is_none_or(|old| pos.updated_at > old.updated_at)
                {
                    resolved.insert(fp.clone(), pos.clone());
                }
            }
        }
        if resolved != self.positions {
            self.positions = resolved;
            let items: Vec<_> = self.entries.iter().map(|(_, m)| m.clone()).collect();
            self.series = crate::view_models::build_series_card_view_models(
                &items,
                &self.positions,
                &HashMap::new(),
            );
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        state: &mut ShellState,
        positions: &Positions,
        cache: &mut LruTextureCache,
        remember: &mut bool,
    ) -> ArchiveAction {
        self.refresh_history(state, positions);
        let Some(selection) = self.selection.take() else {
            return ArchiveAction::Close;
        };
        let root = selection.previous.is_none();
        let previous = state.netflix_detail.replace(selection);
        let mut controls = Controls {
            archive: self,
            remember,
            action: ArchiveAction::None,
        };
        let action = show_inner(
            ctx,
            state,
            if root { &self.positions } else { positions },
            cache,
            root.then_some(&mut controls),
        );
        let event = controls.action;
        self.selection = std::mem::replace(&mut state.netflix_detail, previous);
        if let ShellAction::EnqueueMedia(paths) = &action {
            let indices: Vec<_> = paths.iter().filter_map(|path| self.entries.iter()
                .find(|(_, media)| std::path::Path::new(&media.file_path) == path)
                .map(|(index, _)| *index)).collect();
            if !indices.is_empty() { return ArchiveAction::Queue(indices); }
        }
        if let ShellAction::PlayMediaFromMiniBar {
            path, start_secs, ..
        } = &action
        {
            if let Some((index, _)) = self
                .entries
                .iter()
                .find(|(_, m)| std::path::Path::new(&m.file_path) == path)
            {
                return ArchiveAction::Play(*index, *start_secs);
            }
        }
        if action != ShellAction::None {
            return ArchiveAction::Library(action);
        }
        if self.selection.is_none() {
            ArchiveAction::Close
        } else {
            event
        }
    }
}

impl Controls<'_> {
    pub(super) fn menu(&mut self, ui: &mut Ui, title: &str) {
        let is_vlc = crate::icons::Icon::is_vlc(ui.ctx());
        let is_zip = self
            .archive
            .entries
            .iter()
            .any(|(_, m)| m.fingerprint.starts_with("zip-"));
        let add_label = if is_zip { "Add part" } else { "Add link" };
        if is_vlc {
            let tk = crate::skins::vlc::palette(ui).tokens;
            let btn = |ui: &mut Ui, w: f32, icon: Option<&str>, label: &str| {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.), Sense::click());
                let bg = if resp.hovered() { tk.bg_a1 } else { tk.bg_b2 };
                ui.painter().rect(
                    rect,
                    4,
                    bg,
                    Stroke::new(1., tk.divider_bright),
                    egui::StrokeKind::Inside,
                );
                let fg = if resp.hovered() { tk.fg_1 } else { tk.fg_a2 };
                let font = crate::skins::vlc::fonts::inter_regular(13.5);
                let g = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
                let iw = if icon.is_some() { 22. } else { 0. };
                let mut x = rect.center().x - (iw + g.size().x) * 0.5;
                if let Some(name) = icon {
                    crate::skins::vlc::icons::draw_svg_icon(
                        ui.painter(),
                        egui::pos2(x + 8., rect.center().y),
                        16.,
                        fg,
                        name,
                    );
                    x += 22.;
                }
                ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, fg);
                resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
            };
            if is_zip && btn(ui, 108., Some("add"), add_label) {
                self.action = ArchiveAction::AddPart;
            }
            let change = if ui.available_width() >= 164. {
                btn(ui, 118., None, "Change TMDB")
            } else {
                crate::media_pages::vlc_detail_action(ui, "search", "Change TMDB", false).clicked()
            };
            if change {
                self.action = ArchiveAction::ChangeMatch(title.to_owned());
            }
        } else {
            let change = if ui.available_width() >= 164. {
                ui.add_sized([112., 36.], Button::new("Change TMDB").frame(false)).clicked()
            } else {
                circle_action_button(ui, ui.scope_id().with("change-match"), "search",
                    "Change TMDB", false, Color32::WHITE)
            };
            if change {
                self.action = ArchiveAction::ChangeMatch(title.to_owned());
            }
        }
        crate::media_pages::detail_popup(ui, 224., 80., |ui| {
            crate::more::begin(ui, 224., 80.);
            if crate::more::row(ui, "plus", add_label) {
                self.action = ArchiveAction::AddPart;
                ui.close();
            }
            ui.checkbox(self.remember, "Remember links on this device");
        });
    }

    pub(super) fn titles(&self, ui: &mut Ui, selection: &mut Selection) {
        let mut titles = self
            .archive
            .entries
            .iter()
            .map(|(_, m)| m)
            .filter(|m| {
                !self
                    .archive
                    .series
                    .iter()
                    .any(|s| s.episodes.iter().any(|ep| ep.fingerprint == m.fingerprint))
            })
            .chain(
                self.archive
                    .series
                    .iter()
                    .filter_map(|s| s.episodes.first()),
            )
            .peekable();
        let Some(first) = titles.next() else { return };
        if titles.peek().is_none() {
            return;
        }
        ui.add_space(18.);
        ui.heading(if self.archive.series.is_empty() {
            crate::tr("Movies")
        } else {
            "Titles"
        });
        for item in std::iter::once(first).chain(titles) {
            let next = self.archive.select(item);
            if ui
                .selectable_label(next.fp == selection.fp, &item.title)
                .clicked()
            {
                *selection = next;
            }
        }
    }
}

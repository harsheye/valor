use super::*;

/// Keep inspected entries out of the library until the player opens a real stream.
pub struct Archive {
    selection: Option<Selection>,
    pub(super) entries: Vec<(usize, MediaItem)>,
    pub(super) series: Vec<SeriesCardViewModel>,
    positions: Positions,
}

pub enum ArchiveAction {
    None,
    Close,
    AddPart,
    ChangeMatch(String),
    Play(usize, f64),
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
            positions,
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

    pub fn show(
        &mut self,
        ctx: &Context,
        state: &mut ShellState,
        positions: &Positions,
        cache: &mut LruTextureCache,
        remember: &mut bool,
    ) -> ArchiveAction {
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
        crate::media_pages::detail_popup(ui).show(|ui| {
            crate::more::begin(ui, 224., 112.);
            if crate::more::row(ui, "search", "Change match") {
                self.action = ArchiveAction::ChangeMatch(title.to_owned());
                ui.close();
            }
            let add = if self
                .archive
                .entries
                .iter()
                .any(|(_, m)| m.fingerprint.starts_with("zip-"))
            {
                "Add part"
            } else {
                "Add link"
            };
            if crate::more::row(ui, "plus", add) {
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
            "Movies"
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

use super::{stream_ui, tmdb_get_json, TmdbHit};
use egui::{RichText, Ui};
use std::sync::mpsc::{self, Receiver};
use valor_ui::shell_state::TmdbSeriesInfo;

type Seasons = Vec<(u32, u32)>;

pub(super) struct Mapping {
    pub hit: TmdbHit,
    seasons: Seasons,
    pending: Option<Receiver<Seasons>>,
    season: String,
    episode: String,
}

impl Mapping {
    pub fn new<'a>(
        hit: TmdbHit,
        cached: impl Iterator<Item = &'a TmdbSeriesInfo>,
        token: &str,
        ctx: &egui::Context,
    ) -> Self {
        let seasons = cached
            .map(cached_counts)
            .find(|rows| !rows.is_empty())
            .unwrap_or_default();
        let mut mapping = Self {
            hit,
            seasons,
            pending: None,
            season: String::new(),
            episode: String::new(),
        };
        if mapping.seasons.is_empty() && !token.is_empty() {
            let (tx, rx) = mpsc::channel();
            let token = token.to_owned();
            let ctx = ctx.clone();
            let id = mapping.hit.id;
            mapping.pending = Some(rx);
            std::thread::spawn(move || {
                let seasons =
                    tmdb_get_json(&token, &format!("https://api.themoviedb.org/3/tv/{id}"))
                        .map(|json| season_counts(&json))
                        .unwrap_or_default();
                let _ = tx.send(seasons);
                ctx.request_repaint();
            });
        }
        mapping
    }

    pub fn selection(&self) -> Option<(u32, u32)> {
        let s = self.season.trim().parse::<u32>().ok()?;
        let e = self.episode.trim().parse::<u32>().ok()?;
        if self.pending.is_some() || e == 0 || s > 9999 || e > 9999 {
            return None;
        }
        if !self.seasons.is_empty() && !self.seasons.iter().any(|&(n, count)| n == s && e <= count)
        {
            return None;
        }
        Some((s, e))
    }

    pub fn show(&mut self, ui: &mut Ui, close: &mut bool, back: &mut bool) -> bool {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    self.seasons = result.unwrap_or_default();
                    self.pending = None;
                }
            }
        }
        ui.set_width(stream_ui::width(ui.ctx(), 420.));
        ui.spacing_mut().item_spacing = egui::vec2(10., 12.);
        *close = stream_ui::header(ui, "Map link to episode", false);
        ui.label(RichText::new(&self.hit.title).size(19.).strong());
        ui.label(
            RichText::new(
                "Choose where this link belongs. Your watch position stays with the link.",
            )
            .color(stream_ui::SECONDARY),
        );
        if self.pending.is_some() {
            ui.label("Loading seasons…");
        } else if self.seasons.is_empty() {
            ui.weak(
                "Season list unavailable. Enter the numbers manually. Use season 0 for specials.",
            );
            ui.horizontal_wrapped(|ui| {
                ui.label("Season");
                ui.add(
                    egui::TextEdit::singleline(&mut self.season)
                        .desired_width(62.)
                        .char_limit(4),
                );
                ui.label("Episode");
                ui.add(
                    egui::TextEdit::singleline(&mut self.episode)
                        .desired_width(62.)
                        .char_limit(4),
                );
            });
        } else {
            use valor_ui::cnx_kit::cnx_select;
            let width = (ui.available_width() - 10.) / 2.;
            ui.horizontal(|ui| {
                let names: Vec<_> = self
                    .seasons
                    .iter()
                    .map(|&(n, _)| {
                        if n == 0 {
                            "Specials".into()
                        } else {
                            format!("Season {n}")
                        }
                    })
                    .collect();
                let labels: Vec<_> = names.iter().map(String::as_str).collect();
                let selected = self
                    .seasons
                    .iter()
                    .position(|&(n, _)| Some(n) == self.season.parse().ok());
                let title = selected.map_or("Select season", |i| labels[i]);
                if let Some(i) = cnx_select(
                    ui,
                    ui.make_persistent_id("map_season"),
                    width,
                    40.,
                    title,
                    &labels,
                    false,
                ) {
                    if selected != Some(i) {
                        self.season = self.seasons[i].0.to_string();
                        self.episode.clear();
                    }
                }
                let count = self
                    .seasons
                    .iter()
                    .find(|(n, _)| Some(*n) == self.season.parse().ok())
                    .map_or(0, |&(_, count)| count);
                let names: Vec<_> = (1..=count).map(|n| format!("Episode {n}")).collect();
                let labels: Vec<_> = names.iter().map(String::as_str).collect();
                let title = if self.episode.is_empty() {
                    "Select episode".into()
                } else {
                    format!("Episode {}", self.episode)
                };
                if let Some(i) = cnx_select(
                    ui,
                    ui.make_persistent_id(("map_episode", &self.season)),
                    width,
                    40.,
                    &title,
                    &labels,
                    count == 0,
                ) {
                    self.episode = (i + 1).to_string();
                }
            });
        }
        let selected = self.selection();
        if let Some((season, episode)) = selected {
            ui.strong(format!("S{season:02}E{episode:02}"));
        }
        ui.horizontal_wrapped(|ui| {
            let save = ui
                .add_enabled(
                    selected.is_some(),
                    stream_ui::button("Save mapping", true, 140.),
                )
                .clicked();
            *back = ui.add(stream_ui::button("Back", false, 88.)).clicked();
            save
        })
        .inner
    }
}

fn cached_counts(info: &TmdbSeriesInfo) -> Seasons {
    let mut counts = info.season_episode_counts.clone();
    if info.total_seasons == 1 && (1..=9999).contains(&info.total_episodes) {
        counts.entry(1).or_insert(info.total_episodes);
    }
    for &(season, episode) in info
        .episode_titles
        .keys()
        .chain(info.episode_details.keys())
    {
        if (1..=9999).contains(&episode) {
            let count = counts.entry(season).or_default();
            *count = (*count).max(episode);
        }
    }
    let mut rows: Seasons = counts
        .into_iter()
        .filter(|&(s, count)| s <= 9999 && (1..=9999).contains(&count))
        .collect();
    rows.sort_unstable();
    rows
}

pub(super) fn season_counts(json: &serde_json::Value) -> Seasons {
    let mut rows: Seasons = json["seasons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let s = u32::try_from(row["season_number"].as_u64()?).ok()?;
            let count = u32::try_from(row["episode_count"].as_u64()?).ok()?;
            (s <= 9999 && (1..=9999).contains(&count)).then_some((s, count))
        })
        .collect();
    rows.sort_unstable();
    rows
}

#[test]
fn episode_mapping_requires_explicit_valid_selection() {
    let mut m = Mapping::new(
        TmdbHit {
            id: 1,
            media_type: "tv".into(),
            title: "Test".into(),
            year: String::new(),
            rating: 0.,
            overview: String::new(),
        },
        std::iter::empty(),
        "",
        &egui::Context::default(),
    );
    assert_eq!(m.selection(), None);
    m.seasons = season_counts(&serde_json::json!({"seasons":[
        {"season_number":2,"episode_count":8},{"season_number":0,"episode_count":2}]}));
    m.season = "2".into();
    assert_eq!(m.selection(), None);
    m.episode = "9".into();
    assert_eq!(m.selection(), None);
    m.episode = "7".into();
    assert_eq!(m.selection(), Some((2, 7)));
    m.season = "0".into();
    m.episode = "1".into();
    assert_eq!(m.selection(), Some((0, 1)));
}

#[test]
fn episode_mapping_uses_series_page_metadata_without_fetching() {
    let mut state = super::ShellState::new();
    let picker = super::TmdbPicker {
        series: Some("test".into()),
        primary_fingerprint: Some("primary".into()),
        files: vec!["link".into()],
        ..Default::default()
    };
    let hit = TmdbHit {
        id: 42,
        media_type: "tv".into(),
        title: "Test".into(),
        year: String::new(),
        rating: 0.,
        overview: String::new(),
    };
    let ctx = egui::Context::default();
    state.tmdb_library_details.insert(
        "primary".into(),
        TmdbSeriesInfo {
            tmdb_id: 42,
            total_seasons: 1,
            total_episodes: 10,
            ..Default::default()
        },
    );
    let mut mapping = picker.mapping_for(hit.clone(), &state, "unused", &ctx);
    assert!(mapping.pending.is_none());
    assert_eq!(mapping.seasons, vec![(1, 10)]);
    mapping.season = "1".into();
    mapping.episode = "10".into();
    assert_eq!(mapping.selection(), Some((1, 10)));
    state.tmdb_series_cache.insert(
        "test".into(),
        TmdbSeriesInfo {
            tmdb_id: 42,
            season_episode_counts: [(2, 8), (1, 12), (0, 2)].into(),
            ..Default::default()
        },
    );
    let mapping = picker.mapping_for(hit.clone(), &state, "", &ctx);
    assert_eq!(mapping.seasons, vec![(0, 2), (1, 12), (2, 8)]);
    let other = TmdbHit { id: 43, ..hit };
    assert!(picker
        .mapping_for(other, &state, "", &ctx)
        .seasons
        .is_empty());
}

#[test]
fn mapping_popup_accepts_mouse_and_keyboard_inside_modal() {
    use egui::{vec2, Event, Key, Modifiers, Pos2, Rect};
    let ctx = egui::Context::default();
    let info = TmdbSeriesInfo {
        season_episode_counts: [(1, 10), (2, 20)].into(),
        ..Default::default()
    };
    let mut mapping = Mapping::new(
        TmdbHit {
            id: 1,
            media_type: "tv".into(),
            title: "Test".into(),
            year: String::new(),
            rating: 0.,
            overview: String::new(),
        },
        std::iter::once(&info),
        "",
        &ctx,
    );
    let mut frame = |events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(840., 710.))),
                events,
                ..Default::default()
            },
            |_| {
                let modal = stream_ui::dialog(egui::Id::unique("mapping_test")).show(&ctx, |ui| {
                    mapping.show(ui, &mut false, &mut false);
                });
                assert!(!modal.should_close());
            },
        );
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.))
                }
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>()
    };
    let click = |pos, pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let key = |key| {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]
    };
    for _ in 0..4 {
        frame(vec![]);
    }
    for name in ["Select season", "Season 2", "Select episode"] {
        let labels = frame(vec![]);
        let pos = *labels
            .get(name)
            .unwrap_or_else(|| panic!("missing {name} in {labels:?}"));
        frame(click(pos, true));
        frame(click(pos, false));
        for _ in 0..3 {
            frame(vec![]);
        }
    }
    frame(key(Key::End));
    frame(key(Key::Enter));
    assert_eq!(mapping.selection(), Some((2, 20)));
}

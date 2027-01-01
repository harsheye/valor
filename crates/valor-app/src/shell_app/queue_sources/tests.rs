use super::*;
use std::sync::Arc;

fn media(name: &str, number: Option<u32>) -> MediaItem {
    let now = chrono::Utc::now();
    MediaItem {
        peer_metadata: None,
        id: name.into(),
        fingerprint: name.into(),
        file_path: format!("/{name}.mkv"),
        title: name.into(),
        duration: 60.,
        size_bytes: 1,
        width: None,
        height: None,
        is_hdr: false,
        video_codec: None,
        audio_codec: None,
        series_id: number.map(|_| "Series".into()),
        season_number: number.map(|_| 1),
        episode_number: number,
        is_missing: false,
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn grouped_selection_survives_search_and_rechecks_availability() {
    let mut items = Arc::new(vec![
        media("Second", Some(2)),
        media("Movie", None),
        media("First", Some(1)),
        media("Missing", Some(3)),
    ]);
    Arc::make_mut(&mut items)[3].is_missing = true;
    let mut lib = library::Library::default();
    lib.refresh(&items);
    assert_eq!(lib.results, [0, 1]);
    assert_eq!(lib.titles[0].indices, [2, 0]);
    lib.toggle(0);
    lib.toggle(2);
    lib.filter("s01e02");
    assert_eq!(lib.results, [0]);
    lib.filter(" movie ");
    assert_eq!(lib.results, [1]);
    assert_eq!(
        lib.paths(),
        [PathBuf::from("/First.mkv"), PathBuf::from("/Second.mkv")]
    );
    Arc::make_mut(&mut items)[2].is_missing = true;
    lib.refresh(&items);
    assert_eq!(lib.paths(), [PathBuf::from("/Second.mkv")]);
    lib.toggle(0);
    assert!(lib.paths().is_empty());
}

#[test]
fn queue_dialog_fits_network_and_playlist_content() {
    for skin in ["netflix", "oled-black"] {
        let ctx = egui::Context::default();
        valor_ui::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = skin.into();
        let mut picker = QueuePicker::default();
        let mut textures = valor_ui::LruTextureCache::new();
        let mut time = 0.;
        let mut measure = |tab, state: &ShellState, height| {
            picker.tab = tab;
            let mut footer = None;
            for _ in 0..3 {
                time += 0.5;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., height),
                    )),
                    time: Some(time),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    picker.dialog(ui.ctx(), state, &mut textures);
                });
                out.textures_delta.clear();
                footer = out.shapes.iter().find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Cancel" => {
                        Some(t.pos.y + t.galley.size().y / 2.)
                    }
                    _ => None,
                });
            }
            let rect = ctx
                .memory(|m| m.area_rect(egui::Id::unique("player-queue-sources")))
                .unwrap();
            assert!((32.0..=56.0).contains(&(rect.bottom() - footer.unwrap())));
            assert!(rect.top() >= 0. && rect.bottom() <= height);
            rect.height()
        };
        let library = measure(0, &state, 800.);
        let network = measure(2, &state, 800.);
        let empty = measure(1, &state, 800.);
        assert!(empty < network && network < 380. && network < library);
        for i in 0..12 {
            state.playlists.push(valor_core::models::Collection {
                id: i.to_string(),
                name: format!("Playlist {i}"),
                collection_type: "playlist".into(),
                item_ids: vec!["Movie".into()],
                current_index: 0,
                last_played_at: None,
                is_pinned: false,
            });
            if i == 0 {
                let single = measure(1, &state, 800.);
                assert!(single > empty && single < 360.);
            }
        }
        let many = measure(1, &state, 800.);
        assert!(many > network && many <= library + 20.);
        assert!(measure(1, &state, 480.) < many);
    }
}

#[test]
fn queue_dialog_theme_layout_and_source_actions() {
    use dialog::Action;
    use egui::{Event, PointerButton, RawInput};
    for skin in ["netflix", "oled-black"] {
        let ctx = egui::Context::default();
        valor_ui::cnx_theme::install_cnx_fonts(&ctx);
        let mut state = ShellState::new();
        state.settings.skin_id = skin.into();
        for (name, item_ids) in [("Empty", vec![]), ("Watch later", vec!["Movie".into()])] {
            state.playlists.push(valor_core::models::Collection {
                id: name.into(),
                name: name.into(),
                collection_type: "playlist".into(),
                item_ids,
                current_index: 0,
                last_played_at: None,
                is_pinned: false,
            });
        }
        state.library_cache.active_items = Arc::new(vec![
            media("First", Some(1)),
            media("Second", Some(2)),
            media("Movie", None),
        ]);
        let mut picker = QueuePicker::default();
        let mut textures = valor_ui::LruTextureCache::new();
        let mut time = 0.;
        let mut frame = |picker: &mut QueuePicker, events| {
            time += 0.1;
            let mut action = Action::Keep;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960., 640.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = picker.dialog(ui.ctx(), &state, &mut textures);
                },
            );
            out.textures_delta.clear();
            let labels = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_string(), t.pos + t.galley.size() / 2.))
                    }
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>();
            (action, labels)
        };
        frame(&mut picker, vec![]);
        let (_, labels) = frame(&mut picker, vec![]);
        assert!(labels.contains_key("2 episodes"));
        assert!(!labels.contains_key("S01E01"));
        let delta = labels["Movie"] - labels["Series"];
        if skin == "netflix" {
            assert!(delta.x > 180. && delta.y.abs() < 1.);
        } else {
            assert!(delta.y > 70. && delta.x.abs() < 16.);
        }
        let mut click = |picker: &mut QueuePicker, label: &str| {
            frame(picker, vec![]);
            let pos = frame(picker, vec![]).1[label];
            let mut action = Action::Keep;
            for pressed in [true, false] {
                action = frame(
                    picker,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                )
                .0;
            }
            action
        };
        assert_eq!(click(&mut picker, "Add to queue"), Action::Keep);
        assert_eq!(click(&mut picker, "Series"), Action::Keep);
        assert_eq!(click(&mut picker, "S01E02"), Action::Keep);
        assert_eq!(click(&mut picker, "Back"), Action::Keep);
        assert_eq!(click(&mut picker, "Add to queue"), Action::Add);
        assert_eq!(picker.library.paths(), [PathBuf::from("/Second.mkv")]);
        click(&mut picker, "Playlists");
        click(&mut picker, "Empty");
        assert_eq!(click(&mut picker, "Add to queue"), Action::Keep);
        click(&mut picker, "Watch later");
        assert_eq!(click(&mut picker, "Add to queue"), Action::Add);
        assert_eq!(picker.playlist.as_deref(), Some("Watch later"));
        click(&mut picker, "Network");
        picker.link = "https://user:pass@example.org/archive.zip".into();
        assert_eq!(click(&mut picker, "Add to queue"), Action::Keep);
        picker.link = "https://example.org/archive.zip".into();
        assert_eq!(click(&mut picker, "Add to queue"), Action::Add);
        assert_eq!(click(&mut picker, "Cancel"), Action::Close);
        assert_eq!(click(&mut picker, "Files…"), Action::Files);
    }
}

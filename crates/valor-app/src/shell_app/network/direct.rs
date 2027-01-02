use super::*;
use valor_ui::media_stats::MediaSourceOption;

fn file_id(link: &str) -> Option<String> {
    let url = url::Url::parse(link).ok()?;
    let host = url.host_str()?;
    if !matches!(
        host,
        "pixeldrain.dev" | "pixeldrain.com" | "pixeldrain.eu.cc"
    ) && !host.ends_with(".pixeldrain.eu.cc")
    {
        return None;
    }
    let id = url
        .path()
        .strip_prefix("/api/file/")
        .or_else(|| url.path().strip_prefix("/u/"))?;
    (!id.is_empty() && !id.contains('/')).then(|| id.to_owned())
}

pub(super) fn same_file_links(links: &[String]) -> bool {
    links
        .first()
        .and_then(|l| file_id(l))
        .is_some_and(|id| links.iter().all(|l| file_id(l).as_ref() == Some(&id)))
}

fn same_title(a: &Item, b: &Item) -> bool {
    if b.server_kind != "network-direct" {
        return false;
    }
    if a.stream_url == b.stream_url {
        return true;
    }
    if let Some(id) = file_id(&a.stream_url) {
        if file_id(&b.stream_url) == Some(id) {
            return true;
        }
    }
    if a.episode_number != b.episode_number
        || a.season_number != b.season_number
        || a.kind != b.kind
    {
        return false;
    }
    if let (Some(x), Some(y)) = (a.tmdb_id, b.tmdb_id) {
        return x > 0 && x == y;
    }
    if a.year.zip(b.year).is_some_and(|(x, y)| x != y) {
        return false;
    }
    a.title.eq_ignore_ascii_case(&b.title)
        && !valor_player::is_generic_or_opaque_remote_title(&a.title)
        && (a.year.is_some() && a.year == b.year
            || a.size_bytes > 0 && a.size_bytes == b.size_bytes
            || a.episode_number.is_some())
}

pub(super) fn row(media: &DirectMedia, state: &ShellState) -> Item {
    let fp = valor_core::network_history::key(&media.url);
    let mut r = direct_item(
        media,
        state.tmdb_overrides.get(&fp),
        state.media_telemetry.get(&fp).and_then(|t| t.tmdb_id),
    );
    for other in &state.all_remote_items {
        if !same_title(&r, other) {
            continue;
        }
        r.duration_secs = r.duration_secs.max(other.duration_secs);
        r.tmdb_id = r.tmdb_id.or(other.tmdb_id).or_else(|| {
            state
                .media_telemetry
                .get(&other.fingerprint)
                .and_then(|t| t.tmdb_id)
        });
    }
    r
}

pub(super) fn preview(
    media: &DirectMedia,
    state: &mut ShellState,
    positions: &HashMap<String, valor_core::models::PlaybackPosition>,
) -> (Archive, valor_core::models::MediaItem) {
    let mut r = row(media, state);
    super::reuse_title_details(&mut r, state);
    let mut history = HashMap::new();
    let mut latest = positions.get(&r.fingerprint);
    for other in state
        .all_remote_items
        .iter()
        .filter(|other| same_title(&r, other))
    {
        if let Some(pos) = positions.get(&other.fingerprint) {
            if latest.is_none_or(|p| p.updated_at < pos.updated_at) {
                latest = Some(pos);
            }
        }
        if !state.tmdb_library_details.contains_key(&r.fingerprint) {
            if let Some(info) = state.tmdb_library_details.get(&other.fingerprint).cloned() {
                state
                    .tmdb_library_details
                    .insert(r.fingerprint.clone(), info);
            }
        }
    }
    if let Some(pos) = latest {
        r.duration_secs = pos.duration_secs;
        history.insert(r.fingerprint.clone(), pos.clone());
    }
    let item = r.media_item();
    (
        Archive::new(vec![(0, item.clone())], history).unwrap(),
        item,
    )
}

pub(super) fn alternatives(
    media: &DirectMedia,
    state: &ShellState,
    seconds: f64,
) -> Option<SourcePicker> {
    let r = row(media, state);
    let mut options = vec![MediaSourceOption::from_media_item(&r.media_item())];
    options[0].label = format!("Pasted link · {}", options[0].label);
    let mut seen = std::collections::HashSet::from([r.stream_url.clone()]);
    let drive_id = remote_zip::drive::file_id(&media.url);
    for m in &state.all_remote_items {
        // A rotated signature is not a second source. Keep the exact pasted URL.
        if drive_id.is_some() && remote_zip::drive::file_id(&m.stream_url) == drive_id {
            continue;
        }
        if m.playable() && same_title(&r, m) && seen.insert(m.stream_url.clone()) {
            let mut option = MediaSourceOption::from_media_item(&m.media_item());
            if option
                .expires_at_unix
                .is_some_and(|t| t <= chrono::Utc::now().timestamp())
            {
                continue;
            }
            option.label = format!("Saved link · {}", option.label);
            options.push(option);
        }
    }
    (options.len() > 1).then(|| SourcePicker {
        view: Default::default(),
        intent: PickerIntent::PlayDirect(media.clone()),
        canonical_key: valor_ui::media_stats::canonical_media_key(&r.media_item(), r.tmdb_id),
        title: r.title,
        options,
        resume_secs: seconds,
        audio_only: false,
        probe_rx: None,
    })
}

pub(super) fn links(input: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    remote_zip::split_links(input)
        .into_iter()
        .filter(|url| seen.insert(url.clone()))
        .collect()
}

pub(super) fn picker(links: Vec<String>) -> SourcePicker {
    let options = links
        .into_iter()
        .enumerate()
        .map(|(i, url)| {
            let raw = DirectMedia::from_cache(url);
            let mut option =
                MediaSourceOption::from_media_item(&direct_item(&raw, None, None).media_item());
            option.label = format!("Link {} · {}", i + 1, option.host);
            option
        })
        .collect();
    SourcePicker {
        view: Default::default(),
        intent: PickerIntent::Inspect,
        options,
        title: "Choose a link".into(),
        resume_secs: 0.,
        audio_only: false,
        probe_rx: None,
        canonical_key: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valor_core::models::PlaybackPosition;
    const OLD: &str = "https://pixeldrain.dev/api/file/example?download";
    const NEW: &str = "https://cdn35.pixeldrain.eu.cc/api/file/example?download";

    fn movie(url: &str) -> DirectMedia {
        DirectMedia {
            url: url.into(),
            raw_name: Some("Sample.Movie.1999.1080p.mkv".into()),
            file_name: Some("Sample Movie".into()),
            size_bytes: Some(23_242_694_284),
        }
    }

    #[test]
    fn drive_handoff_does_not_offer_old_signature() {
        let mut state = ShellState::default();
        let old = movie("https://drive.usercontent.google.com/download?id=sample&uuid=old");
        state.all_remote_items.push(row(&old, &state));
        let new = movie("https://drive.usercontent.google.com/download?id=sample&uuid=fresh");
        assert!(alternatives(&new, &state, 12.).is_none());
        assert_eq!(row(&new, &state).stream_url, new.url);
    }

    #[test]
    fn two_pasted_origins_offer_exact_links_and_no_automatic_selection() {
        for input in [format!("{NEW}\n{OLD}\n{NEW}"), format!("{NEW} {OLD}")] {
            let mut net = Network::default();
            net.open(super::super::clipboard::pasted_link(&input).unwrap());
            let picker = net.source_picker.unwrap();
            assert!(matches!(picker.intent, PickerIntent::Inspect));
            assert!(net.pending.is_none() && net.result.is_none());
            assert_eq!(picker.options.len(), 2);
            assert_eq!(picker.options[0].url_or_path, NEW);
            assert_eq!(picker.options[1].url_or_path, OLD);
        }
    }

    #[test]
    fn new_host_shares_resume_and_details_but_keeps_its_own_url() {
        let mut state = ShellState::new();
        state.settings.skin_id = "netflix".into();
        let old = direct_item(&movie(OLD), None, Some(796));
        let old_fp = old.fingerprint.clone();
        state.all_remote_items.push(old);
        state.tmdb_library_details.insert(
            old_fp.clone(),
            valor_ui::shell_state::TmdbSeriesInfo {
                tmdb_id: 796,
                name: "Sample Movie".into(),
                overview: "Saved movie description".into(),
                ..Default::default()
            },
        );
        let positions = HashMap::from([(
            old_fp.clone(),
            PlaybackPosition {
                fingerprint: old_fp,
                position_secs: 1183.,
                duration_secs: 5845.,
                completed: false,
                updated_at: chrono::Utc::now(),
            },
        )]);
        let (mut details, item) = preview(&movie(NEW), &mut state, &positions);
        assert_eq!(item.file_path, NEW);
        let metadata = item.peer_metadata.unwrap();
        assert_eq!(metadata.year, Some(1999));
        assert_eq!(metadata.tmdb_id, Some(796));
        let ctx = egui::Context::default();
        valor_ui::cnx_theme::install_cnx_fonts(&ctx);
        let mut textures = valor_ui::LruTextureCache::new();
        let mut click = None;
        let mut frame = |time, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 920.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if let ArchiveAction::Play(i, seconds) =
                        details.show(ui.ctx(), &mut state, &positions, &mut textures, &mut true)
                    {
                        click = Some((i, seconds));
                    }
                },
            );
            out.textures_delta.clear();
            out
        };
        let _ = frame(0., vec![]);
        let out = frame(0.4, vec![]);
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text(), t.pos + t.galley.size() / 2.)),
                _ => None,
            })
            .collect();
        assert!(labels
            .iter()
            .any(|(s, _)| s.contains("Saved movie description")));
        assert!(!labels
            .iter()
            .any(|(s, _)| s.contains("Ready to play") || s.contains(".mkv")));
        let pos = labels.iter().find(|(s, _)| *s == "Resume").unwrap().1;
        for pressed in [true, false] {
            let _ = frame(
                if pressed { 0.5 } else { 0.6 },
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(click, Some((0, 1183.)));
        let picker = alternatives(&movie(NEW), &state, 1183.).unwrap();
        assert_eq!(picker.options.len(), 2);
        assert_eq!(picker.options[0].url_or_path, NEW);
        assert_eq!(picker.options[1].url_or_path, OLD);
        assert_eq!(picker.resume_secs, 1183.);
        assert!(matches!(picker.intent,PickerIntent::PlayDirect(media) if media.url==NEW));
    }

    #[test]
    fn a_different_episode_does_not_offer_the_previous_link() {
        let mut state = ShellState::new();
        let mut old = movie(OLD);
        old.raw_name = Some("Test.Show.S01E01.mkv".into());
        let mut new = movie("https://media.example/2");
        new.raw_name = Some("Test.Show.S01E02.mkv".into());
        state
            .all_remote_items
            .push(direct_item(&old, None, Some(44)));
        assert!(alternatives(&new, &state, 0.).is_none());
    }
}

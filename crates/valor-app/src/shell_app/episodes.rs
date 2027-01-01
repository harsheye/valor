use super::ValorShellApp;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};
use valor_core::{
    db::Database,
    models::{MediaItem, MediaTelemetry},
};
use valor_ui::{
    series_provider::norm_path_eq,
    shell_state::{ServerMediaItem, ShellState},
};

fn title(i: &MediaItem) -> &str {
    i.series_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&i.title)
        .trim()
}
fn key(s: &str) -> String {
    ShellState::tmdb_cache_key(s)
}

impl ValorShellApp {
    pub(super) fn link_library_episodes(&mut self) {
        link(&mut self.items, &mut self.state, &self.db);
    }
    pub(super) fn episode_queue(&self, path: &Path) -> Option<Vec<PathBuf>> {
        let mut episodes = queue(
            path,
            &self.items,
            &self.state.all_remote_items,
            &self.state.media_telemetry,
        )?;
        if !self.state.settings.auto_next {
            episodes.truncate(1);
        }
        Some(episodes)
    }
    pub(super) fn expand_single(&self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        if let [path] = paths.as_slice() {
            if let Some(q) = self.episode_queue(path) {
                return q;
            }
        }
        paths
    }
    pub(super) fn playback_paths(&self, path: &Path, opened: PathBuf) -> Vec<PathBuf> {
        let mut q = self.expand_single(vec![path.to_owned()]);
        q[0] = opened;
        q
    }
    pub(super) fn open_explicit_queue(&mut self, paths: Vec<PathBuf>) {
        self.open_queue_at(paths, 0);
    }

    pub(super) fn open_queue_at(&mut self, mut paths: Vec<PathBuf>, index: usize) {
        if index >= paths.len() { return; }
        let resume = self.resume_secs_for(&paths[index]);
        let (first, server_started) = self.valor_open_url(&paths[index], resume, None);
        paths[index] = first;
        self.playback_started_at = chrono::Utc::now();
        self.state.mini_bar_dismissed_fingerprint = None;
        if let Err(e) = self.player.send(valor_player::PlayerCommand::Open {
            paths,
            start_index: index,
            start_position_secs: resume,
            origin: Default::default(),
            server_started,
        }) {
            self.player_error = Some(e);
        }
    }
}

fn link(items: &mut [MediaItem], state: &mut ShellState, db: &Database) {
    let mut matches = HashMap::<String, Option<u64>>::new();
    let mut titles = HashMap::new();
    let mut details = HashMap::new();
    let mut spellings = HashMap::new();
    for i in items.iter_mut().filter(|i| !i.is_missing) {
        if let Some(ov) = state.tmdb_overrides.get(&i.fingerprint) {
            valor_ui::view_models::accept_override_locally(i, ov);
        }
        if i.episode_number.is_none() {
            continue;
        }
        let name = title(i);
        if name.is_empty() {
            continue;
        }
        spellings
            .entry(key(name))
            .or_insert_with(|| name.to_owned());
        let info = state
            .tmdb_library_details
            .get(&i.fingerprint)
            .filter(|d| d.media_type == "tv");
        let Some(id) = state
            .media_telemetry
            .get(&i.fingerprint)
            .and_then(|t| t.tmdb_id)
            .or_else(|| info.map(|d| d.tmdb_id))
            .filter(|id| *id > 0)
        else {
            continue;
        };
        titles.entry(id).or_insert_with(|| name.to_owned());
        if let Some(d) = info.filter(|d| d.tmdb_id == id) {
            if !d.name.trim().is_empty() {
                titles.insert(id, d.name.clone());
            }
            details.entry(id).or_insert_with(|| d.clone());
        }
        let parsed = valor_library::parser::parse_media_filename(&i.file_path);
        for alias in [
            name,
            titles[&id].as_str(),
            if parsed.episode.is_some() {
                &parsed.title
            } else {
                ""
            },
        ] {
            let k = key(alias);
            if k.is_empty() {
                continue;
            }
            matches
                .entry(k)
                .and_modify(|old| {
                    if *old != Some(id) {
                        *old = None
                    }
                })
                .or_insert(Some(id));
        }
    }
    for i in items
        .iter_mut()
        .filter(|i| !i.is_missing && i.episode_number.is_some())
    {
        let k = key(title(i));
        if k.is_empty() {
            continue;
        }
        let Some(&Some(id)) = matches.get(&k) else {
            if !matches.contains_key(&k) {
                i.series_id = spellings.get(&k).cloned();
            }
            continue;
        };
        i.series_id = Some(titles[&id].clone());
        let fp = &i.fingerprint;
        let row = state.media_telemetry.entry(fp.clone()).or_default();
        if row.tmdb_id.is_none() {
            if let Err(e) = db.seed_media_tmdb_if_unset(fp, id) {
                tracing::warn!("Cannot save inherited TMDB match: {e}");
            }
            row.fingerprint = fp.clone();
            row.tmdb_id = Some(id);
        }
        if let Some(d) = details.get(&id) {
            state
                .tmdb_library_details
                .entry(fp.clone())
                .or_insert_with(|| d.clone());
        }
    }
}

fn queue(
    path: &Path,
    items: &[MediaItem],
    remote: &[ServerMediaItem],
    tele: &HashMap<String, MediaTelemetry>,
) -> Option<Vec<PathBuf>> {
    let raw = path.to_string_lossy();
    let mut later = BTreeMap::new();
    if let Some(cur) = remote.iter().find(|r| {
        r.matches_stream(&raw) || norm_path_eq(&r.stream_url, &raw)
            || r.resolutions.iter().any(|(_, u)| norm_path_eq(u, &raw))
    }) {
        let show = key(cur.series_name.as_deref()?);
        if show.is_empty() {
            return None;
        }
        let start = (cur.season_number.unwrap_or(1), cur.episode_number?);
        for r in remote {
            let Some(n) = r.episode_number else { continue };
            let pos = (r.season_number.unwrap_or(1), n);
            if pos > start
                && r.server_id == cur.server_id
                && !r.stream_url.is_empty()
                && match (cur.tmdb_id, r.tmdb_id) {
                    (Some(a), Some(b)) => a == b,
                    _ => r.series_name.as_deref().is_some_and(|s| key(s) == show),
                }
            {
                later
                    .entry(pos)
                    .or_insert_with(|| PathBuf::from(&r.stream_url));
            }
        }
    } else {
        let id = |i: &MediaItem| tele.get(&i.fingerprint).and_then(|t| t.tmdb_id);
        let (show, start, known) = if let Some(cur) = items
            .iter()
            .find(|i| !i.is_missing && norm_path_eq(&i.file_path, &raw))
        {
            (
                key(title(cur)),
                (cur.season_number.unwrap_or(1), cur.episode_number?),
                id(cur),
            )
        } else {
            if raw.contains("://") {
                return None;
            }
            let p = valor_library::parser::parse_media_filename(&raw);
            (
                key(&p.title),
                (p.season.unwrap_or(1), p.episode?),
                p.tmdb_id.map(u64::from),
            )
        };
        if show.is_empty() {
            return None;
        }
        let mut ids = items
            .iter()
            .filter(|i| !i.is_missing && i.episode_number.is_some() && key(title(i)) == show)
            .filter_map(id);
        let ambiguous = ids
            .next()
            .is_some_and(|first| ids.any(|other| other != first));
        for i in items {
            let Some(n) = i.episode_number else { continue };
            let pos = (i.season_number.unwrap_or(1), n);
            if pos <= start || i.is_missing || i.file_path.is_empty() {
                continue;
            }
            let same = match (known, id(i)) {
                (Some(a), Some(b)) => a == b,
                _ => !ambiguous && key(title(i)) == show,
            };
            if same {
                later
                    .entry(pos)
                    .or_insert_with(|| PathBuf::from(&i.file_path));
            }
        }
    }
    Some(
        std::iter::once(path.to_owned())
            .chain(later.into_values())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ep(path: &str, s: u32, n: u32) -> MediaItem {
        MediaItem {
            peer_metadata: None,
            id: path.into(),
            fingerprint: path.into(),
            file_path: path.into(),
            title: "The Substitute".into(),
            series_id: Some("The Substitute".into()),
            season_number: Some(s),
            episode_number: Some(n),
            duration: 1200.,
            size_bytes: 100,
            width: None,
            height: None,
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            is_missing: false,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }
    }
    #[test]
    fn inherits_id_across_folders() {
        let db = Database::in_memory().unwrap();
        let mut state = ShellState::new();
        let mut items = [
            ep("a/The.Substitute.S01E01.mkv", 1, 1),
            ep("b/The.Substitute.S02E03.mkv", 2, 3),
        ];
        items[1].series_id = Some("the.substitute".into());
        for i in &items {
            let series = i.series_id.as_deref().unwrap();
            db.save_series(series, series, None).unwrap();
            db.upsert_item(i).unwrap();
        }
        db.seed_media_tmdb_if_unset(&items[0].fingerprint, 45)
            .unwrap();
        state.media_telemetry = db.get_all_media_telemetry().unwrap();
        link(&mut items, &mut state, &db);
        assert_eq!(items[1].series_id, items[0].series_id);
        assert_eq!(
            db.get_all_media_telemetry().unwrap()[&items[1].fingerprint].tmdb_id,
            Some(45)
        );
        assert_eq!(items[1].episode_number, Some(3));
    }
    #[test]
    fn only_available_later_episodes_in_order() {
        let mut items = [
            ep("a/2", 1, 2),
            ep("b/1", 2, 1),
            ep("a/1", 1, 1),
            ep("b/3", 1, 3),
            ep("a/9", 1, 9),
            ep("a/4", 1, 4),
            ep("b/copy", 1, 3),
            ep("a/movie", 1, 6),
        ];
        items[4].series_id = Some("Other".into());
        items[5].is_missing = true;
        items[7].episode_number = None;
        let q = |p: &str| queue(Path::new(p), &items, &[], &HashMap::new());
        assert_eq!(q("a/2").unwrap(), ["a/2", "b/3", "b/1"].map(PathBuf::from));
        assert_eq!(q("b/1").unwrap(), [PathBuf::from("b/1")]);
        assert!(q("a/movie").is_none());
    }
    #[test]
    fn conflicting_ids_do_not_merge() {
        let db = Database::in_memory().unwrap();
        let mut state = ShellState::new();
        let mut items = [ep("a", 1, 1), ep("b", 1, 2), ep("c", 1, 3)];
        for (fp, id) in [("a", 1), ("b", 2)] {
            state.media_telemetry.entry(fp.into()).or_default().tmdb_id = Some(id);
        }
        link(&mut items, &mut state, &db);
        assert!(!state.media_telemetry.contains_key("c"));
        assert_eq!(
            queue(Path::new("a"), &items, &[], &state.media_telemetry).unwrap(),
            [PathBuf::from("a")]
        );
    }
}

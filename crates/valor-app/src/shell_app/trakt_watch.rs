use super::*;
use valor_core::models::MediaCategory;
use valor_ui::history::trakt::{TraktMarkPayload, TraktSyncEvent};

#[derive(Default)]
pub(super) struct Presence {
    active: Option<(u64, TraktMarkPayload, f64)>,
    retry: Option<(u64, std::time::Instant)>,
    worker: Option<mpsc::SyncSender<Report>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct Report {
    session: u64,
    action: &'static str,
    body: serde_json::Value,
    token: String,
}

fn playback_percent(snapshot: &valor_player::PlayerSnapshot) -> f64 {
    if snapshot.duration_secs > 0. && snapshot.position_secs.is_finite() {
        (100. * snapshot.position_secs / snapshot.duration_secs).clamp(0., 100.)
    } else {
        0.
    }
}

fn watching_body(media: &TraktMarkPayload, progress: f64) -> serde_json::Value {
    use serde_json::json;
    let mut ids = json!({});
    if let Some(id) = media.tmdb_id {
        ids["tmdb"] = json!(id);
    }
    if let Some(id) = &media.imdb_id {
        ids["imdb"] = json!(id);
    }
    let mut identity = json!({"ids":ids});
    if media.tmdb_id.is_none() && media.imdb_id.is_none() {
        identity = json!({"title": media.title});
    }
    match media.season_number.zip(media.episode_number) {
        Some((season, number)) => {
            json!({"show":identity, "episode":{"season":season,"number":number}, "progress":progress})
        }
        None => json!({"movie":identity, "progress":progress}),
    }
}

fn report_worker(rx: mpsc::Receiver<Report>) {
    let agent = integrations::https_agent();
    for Report {
        session,
        action,
        body,
        token,
    } in rx
    {
        tracing::debug!(session, action, "Sending Trakt playback state");
        let result = agent
            .post(format!("https://api.trakt.tv/scrobble/{action}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("trakt-api-key", trakt_client_id())
            .header("trakt-api-version", "2")
            .header("Content-Type", "application/json")
            .send(body.to_string().as_str());
        match result {
            Ok(r) if r.status().is_success() => {
                tracing::debug!(session, action, "Trakt playback accepted")
            }
            Ok(r) => tracing::warn!(
                session,
                action,
                status = r.status().as_u16(),
                "Trakt playback rejected"
            ),
            Err(e) => {
                tracing::warn!(session, action, cause=?std::mem::discriminant(&e), "Trakt transport failed")
            }
        }
    }
}

impl Presence {
    fn send(&mut self, action: &'static str, token: &str) -> bool {
        let Some((session, media, progress)) = &self.active else {
            return false;
        };
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel(4);
            match std::thread::Builder::new()
                .name("trakt-presence".into())
                .spawn(move || report_worker(rx))
            {
                Ok(thread) => {
                    self.thread = Some(thread);
                    self.worker = Some(tx);
                }
                Err(e) => {
                    tracing::warn!(session, error=%e, "Cannot start Trakt worker");
                    return false;
                }
            }
        }
        let report = Report {
            session: *session,
            action,
            token: token.into(),
            body: watching_body(media, *progress),
        };
        if let Some(tx) = &self.worker {
            if let Err(e) = tx.try_send(report) {
                tracing::warn!(session, action, error=%e, "Cannot queue Trakt playback");
                return false;
            }
        }
        true
    }

    pub(super) fn shutdown(&mut self, token: &str) {
        if !token.is_empty() {
            self.send("pause", token);
        }
        self.worker.take();
        if let Some(thread) = self.thread.take() {
            let start = std::time::Instant::now();
            while !thread.is_finished() && start.elapsed().as_millis() < 800 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }

    fn transition(&mut self, token: &str, snapshot: &valor_player::PlayerSnapshot) -> bool {
        use PlaybackState::*;
        let same = self.active.as_ref().is_some_and(|a| a.0 == snapshot.token);
        let progress = playback_percent(snapshot);
        if same {
            if let Some(active) = &mut self.active {
                active.2 = progress;
            }
            if matches!(snapshot.state, Playing | Seeking | Buffering | Loading) {
                return false;
            }
        }
        if self.active.is_some() {
            self.send("pause", token);
            self.active = None;
            self.retry = None;
        }
        snapshot.state == Playing
            && !self.retry.is_some_and(|(id, until)| {
                id == snapshot.token && until > std::time::Instant::now()
            })
    }
}

pub(super) fn completed(position: f64, duration: f64) -> bool {
    position.is_finite() && duration.is_finite() && duration > 0. && position / duration >= 0.95
}

pub(super) fn should_sync(
    settings: &valor_core::settings::Settings,
    position: &PlaybackPosition,
    previous: Option<&PlaybackPosition>,
) -> bool {
    settings.trakt_scrobble
        && !settings.trakt_access_token.trim().is_empty()
        && position.completed
        && !previous.is_some_and(|p| p.completed)
}

impl ValorShellApp {
    pub(super) fn update_trakt_presence(&mut self, snapshot: &valor_player::PlayerSnapshot) {
        let settings = &self.state.settings;
        let token = settings.trakt_access_token.trim();
        if token.is_empty() || !settings.trakt_scrobble {
            if !token.is_empty() && self.trakt_presence.active.is_some() {
                self.trakt_presence.send("pause", token);
            }
            self.trakt_presence.active = None;
            self.trakt_presence.retry = None;
            return;
        }
        if !self.trakt_presence.transition(token, snapshot) {
            return;
        }
        self.trakt_presence.retry = Some((
            snapshot.token,
            std::time::Instant::now() + std::time::Duration::from_secs(10),
        ));
        let Some(path) = snapshot.path.as_deref() else {
            return;
        };
        let Some(fp) = self.fingerprint_for_path(path) else {
            return;
        };
        let item = self
            .items
            .iter()
            .find(|m| m.fingerprint == fp)
            .or_else(|| self.state.network_tiles.get(&fp));
        let title = item
            .map(|m| m.title.clone())
            .or_else(|| self.resolved_network_title(&fp, path.to_str()))
            .or_else(|| snapshot.title.clone())
            .unwrap_or_default();
        let Some(media) = playback_payload(&self.state, item, &fp, &title, true) else {
            return;
        };
        let progress = playback_percent(snapshot);
        self.trakt_presence.active = Some((snapshot.token, media, progress));
        if !self.trakt_presence.send("start", token) {
            self.trakt_presence.active = None;
        }
    }

    pub(super) fn reset_trakt_account(&mut self) {
        self.trakt_presence = Default::default();
        // Replies from the old account must not update the new account's history.
        (self.trakt_tx, self.trakt_rx) = mpsc::channel();
        self.state.api_connection_checking.remove("trakt");
        self.state.history_ui.trakt = Default::default();
        self.state.history_ui.repeat_watch = None;
        self.state.history_ui.cached_snapshot = None;
        self.trakt_ratings_requested = false;
        self.state.trakt_ratings.clear();
    }

    pub(super) fn mark_played_on_trakt(&mut self, fp: &str, title: &str, automatic: bool) {
        let state = &self.state;
        let item = self
            .items
            .iter()
            .find(|m| m.fingerprint == fp)
            .or_else(|| state.network_tiles.get(fp));
        let Some(payload) = playback_payload(state, item, fp, title, automatic) else {
            return;
        };
        if state.history_ui.trakt.pending.contains(fp) {
            return;
        }
        if already_watched(&state.history_ui.trakt, &payload) {
            self.state
                .history_ui
                .trakt
                .watched_keys
                .insert(fp.to_owned());
            return;
        }
        self.state.history_ui.trakt.pending.insert(fp.to_owned());
        self.submit_trakt_watch(payload);
    }

    pub(super) fn submit_trakt_watch(&mut self, mut payload: TraktMarkPayload) {
        let token = self.state.settings.trakt_access_token.trim().to_owned();
        // Carry the TMDB token so the worker can resolve missing show/movie IDs off the UI thread.
        let tmdb_token = self.tmdb_token.clone();
        let tx = self.trakt_tx.clone();
        let fingerprint = payload.fingerprint.clone();
        let result = std::thread::Builder::new()
            .name("valor-trakt-mark".into())
            .spawn(move || {
                let ok = !token.is_empty() && post_watch(&token, &tmdb_token, &mut payload);
                let event = if ok {
                    TraktSyncEvent::MarkSucceeded {
                        fingerprint: payload.fingerprint,
                    }
                } else {
                    TraktSyncEvent::MarkFailed {
                        fingerprint: payload.fingerprint,
                    }
                };
                let _ = tx.send(event);
            });
        if result.is_err() {
            let _ = self
                .trakt_tx
                .send(TraktSyncEvent::MarkFailed { fingerprint });
        }
    }
}

fn already_watched(
    state: &valor_ui::history::trakt::TraktHistoryState,
    payload: &TraktMarkPayload,
) -> bool {
    let key = if let Some(id) = payload.tmdb_id {
        format!("tmdb:{id}")
    } else if let Some(id) = &payload.imdb_id {
        format!("imdb:{id}")
    } else {
        payload.title.to_lowercase()
    };
    let key = match payload.season_number.zip(payload.episode_number) {
        Some((s, e)) => format!("episode:{key}:{s}:{e}"),
        None => key,
    };
    state.confirmed_marks.contains(&payload.fingerprint)
        || state.watched_keys.contains(&payload.fingerprint)
        || state.watched_keys.contains(&key)
}

fn playback_payload(
    state: &valor_ui::shell_state::ShellState,
    item: Option<&MediaItem>,
    fp: &str,
    fallback: &str,
    automatic: bool,
) -> Option<TraktMarkPayload> {
    let peer = state
        .all_remote_items
        .iter()
        .find(|r| !fp.is_empty() && r.fingerprint == fp);
    let matched = item.and_then(|m| library_match(m, state));
    let parsed = valor_core::network_history::is_network(fp).then(|| {
        let from_name = network_titles::parse(fallback);
        if from_name.episode.is_some() {
            return from_name;
        }
        network_titles::title(fp, None)
            .map(|name| network_titles::parse(&name))
            .filter(|name| name.episode.is_some())
            .unwrap_or(from_name)
    });
    let season_number = matched
        .as_ref()
        .and_then(|m| m.season)
        .or_else(|| item?.season_number)
        .or_else(|| peer?.season_number)
        .or_else(|| parsed.as_ref()?.season);
    let episode_number = matched
        .as_ref()
        .and_then(|m| m.episode)
        .or_else(|| item?.episode_number)
        .or_else(|| peer?.episode_number)
        .or_else(|| parsed.as_ref()?.episode);
    let episode = season_number.zip(episode_number).is_some();
    let details = state.tmdb_library_details.get(fp);
    let category = item.map(|m| {
        valor_ui::view_models::classify_media_item_with_overrides(m, &state.tmdb_overrides)
    });
    if peer.is_some_and(|r| r.kind == "music") {
        return None;
    }
    if !episode
        && (season_number.is_some()
            || episode_number.is_some()
            || category == Some(MediaCategory::Series)
            || details.is_some_and(|d| d.media_type == "tv")
            || peer.is_some_and(|r| r.kind == "episode" || r.kind == "series"))
    {
        return None;
    }
    // Third-party servers may supply episode IDs instead of the parent show's IDs.
    let identity = peer.filter(|r| !episode || r.server_kind == "valor");
    // Look up the parent show in `tmdb_series_cache` as well — remote ZIP episodes
    // frequently store their show's TMDB/IMDb IDs only on the series cache entry.
    let series_lookup_title = matched
        .as_ref()
        .and_then(|m| m.series.as_deref())
        .or_else(|| peer.and_then(|r| r.series_name.as_deref()))
        .or_else(|| item.and_then(|m| m.series_id.as_deref()))
        .or_else(|| parsed.as_ref().map(|p| p.title.as_str()))
        .or_else(|| episode.then_some(fallback));
    let series_cache = episode
        .then_some(series_lookup_title)
        .flatten()
        .map(valor_ui::shell_state::ShellState::tmdb_cache_key)
        .filter(|key| !key.is_empty())
        .and_then(|key| state.tmdb_series_cache.get(&key));
    let tmdb_id = matched
        .as_ref()
        .and_then(|m| m.metadata.tmdb_id)
        .or_else(|| state.media_telemetry.get(fp).and_then(|t| t.tmdb_id))
        .or_else(|| {
            item.and_then(|m| m.peer_metadata.as_ref())
                .and_then(|p| p.tmdb_id)
        })
        .or_else(|| identity.and_then(|r| r.tmdb_id))
        .or_else(|| details.map(|d| d.tmdb_id))
        .or_else(|| series_cache.map(|s| s.tmdb_id))
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n > 0);
    let imdb_id = identity
        .and_then(|r| r.imdb_id.clone())
        .or_else(|| {
            details
                .filter(|d| tmdb_id.is_none_or(|id| d.tmdb_id == id as u64))
                .and_then(|d| d.imdb_id.clone())
        })
        .or_else(|| {
            series_cache
                .filter(|s| tmdb_id.is_none_or(|id| s.tmdb_id == id as u64))
                .and_then(|s| s.imdb_id.clone())
        })
        .filter(|id| !id.is_empty());
    // Prefer the cached canonical show name when it matches our resolved TMDB ID.
    let title = series_cache
        .filter(|s| !s.name.trim().is_empty() && tmdb_id.is_some_and(|id| s.tmdb_id == id as u64))
        .map(|s| s.name.as_str())
        .or_else(|| matched.as_ref().and_then(|m| m.series.as_deref()))
        .or_else(|| peer.and_then(|r| r.series_name.as_deref()))
        .or_else(|| details.map(|d| d.name.as_str()))
        .or_else(|| item.and_then(|m| m.series_id.as_deref()))
        .or_else(|| matched.as_ref().map(|m| m.title.as_str()))
        .or_else(|| parsed.as_ref().map(|p| p.title.as_str()))
        .unwrap_or(fallback)
        .trim();
    if fp.is_empty()
        || title.is_empty()
        || title.contains("://")
        || title.contains(['/', '\\'])
        || matches!(title, "Network media" | "Temporary stream" | "Remote media")
    {
        return None;
    }
    // Keep arbitrary personal clips out of automatic history.
    if automatic
        && tmdb_id.is_none()
        && imdb_id.is_none()
        && !episode
        && category != Some(MediaCategory::Movie)
        && !peer.is_some_and(|r| r.kind == "movie")
    {
        return None;
    }
    Some(TraktMarkPayload {
        fingerprint: fp.into(),
        title: title.into(),
        season_number,
        episode_number,
        tmdb_id,
        imdb_id,
    })
}

fn history_body(payload: &TraktMarkPayload) -> serde_json::Value {
    let watched_at = chrono::Utc::now().to_rfc3339();
    let mut ids = serde_json::Map::new();
    if let Some(id) = payload.tmdb_id {
        ids.insert("tmdb".into(), id.into());
    }
    if let Some(id) = payload.imdb_id.as_deref().filter(|id| !id.is_empty()) {
        ids.insert("imdb".into(), id.into());
    }

    if let (Some(s), Some(e)) = (payload.season_number, payload.episode_number) {
        serde_json::json!({
            "shows": [{
                "title": payload.title, "ids": ids,
                "seasons": [{
                    "number": s,
                    "episodes": [{ "number": e, "watched_at": watched_at }]
                }]
            }]
        })
    } else {
        serde_json::json!({
            "movies": [{
                "title": payload.title, "ids": ids,
                "watched_at": watched_at
            }]
        })
    }
}

fn post_watch(token: &str, tmdb_token: &str, payload: &mut TraktMarkPayload) -> bool {
    let cid = trakt_client_id();
    let auth = format!("Bearer {token}");
    let episode = payload.season_number.is_some() && payload.episode_number.is_some();
    // If neither TMDB nor IMDb ID was cached locally, resolve the TMDB ID before posting
    // so Trakt can match the exact show/movie instead of failing on bare title text.
    if payload.tmdb_id.is_none() && payload.imdb_id.is_none() && !tmdb_token.is_empty() {
        let kind = if episode { "tv" } else { "movie" };
        if let Some(id) = search_tmdb_id(tmdb_token, kind, &payload.title, None)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0)
        {
            payload.tmdb_id = Some(id);
        }
    }
    let body = history_body(payload);
    let body_text = match serde_json::to_string(&body) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let headers = [
        ("Authorization", auth.as_str()),
        ("trakt-api-version", "2"),
        ("trakt-api-key", cid.as_str()),
        ("User-Agent", VALOR_USER_AGENT),
    ];
    tracing::info!(episode, "Sending Trakt history");
    let (status, response, reached) = curl_http_json(
        "POST",
        "https://api.trakt.tv/sync/history",
        Some(&body_text),
        &headers,
    );
    let key = if episode { "episodes" } else { "movies" };
    if reached && (200..300).contains(&status) {
        if let Some(json) = response.as_ref() {
            let added = json["added"][key].as_u64().unwrap_or(0);
            let existing = json["existing"][key].as_u64().unwrap_or(0);
            tracing::info!(
                "Trakt POST /sync/history status={status} added={added} existing={existing}"
            );
            if added > 0 || existing > 0 {
                return true;
            }
            tracing::warn!(status, episode, "Trakt history match not confirmed");
            return false;
        }
    }
    // Log the exact HTTP status (e.g. 401 expired token, 429 rate limit, 0 network failure).
    tracing::warn!(status, reached, episode, "Trakt history failed");
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use valor_ui::shell_state::ShellState;

    #[test]
    fn trakt_presence_tracks_playback_transitions() {
        let (tx, rx) = mpsc::sync_channel(4);
        let mut presence = Presence {
            worker: Some(tx),
            ..Default::default()
        };
        let mut s = valor_player::PlayerSnapshot {
            token: 7,
            state: PlaybackState::Loading,
            position_secs: 25.,
            duration_secs: 100.,
            ..Default::default()
        };
        assert!(!presence.transition("test", &s));
        s.state = PlaybackState::Playing;
        assert!(presence.transition("test", &s));
        let mut media = TraktMarkPayload {
            fingerprint: "private".into(),
            title: "Example".into(),
            tmdb_id: Some(32),
            imdb_id: None,
            season_number: None,
            episode_number: None,
        };
        assert_eq!(
            watching_body(&media, 0.),
            serde_json::json!({"movie":{"ids":{"tmdb":32}}, "progress":0.})
        );
        media.season_number = Some(2);
        media.episode_number = Some(4);
        presence.active = Some((7, media, playback_percent(&s)));
        assert!(presence.send("start", "test"));
        let start = rx.try_recv().unwrap();
        assert_eq!(start.action, "start");
        assert_eq!(
            start.body,
            serde_json::json!({"show":{"ids":{"tmdb":32}}, "episode":{"season":2,"number":4},"progress":25.})
        );
        for state in [
            PlaybackState::Playing,
            PlaybackState::Buffering,
            PlaybackState::Seeking,
            PlaybackState::Playing,
        ] {
            s.state = state;
            assert!(!presence.transition("test", &s));
        }
        s.position_secs = 40.;
        s.state = PlaybackState::Paused;
        assert!(!presence.transition("test", &s));
        let pause = rx.try_recv().unwrap();
        assert_eq!(pause.action, "pause");
        assert_eq!(pause.body["progress"], 40.);
        assert!(!presence.transition("test", &s));
        assert!(rx.try_recv().is_err());
        s.state = PlaybackState::Playing;
        assert!(presence.transition("test", &s));
    }

    #[test]
    fn sync_only_on_new_completion_when_connected_and_enabled() {
        let mut settings = valor_core::settings::Settings::default();
        let mut position = PlaybackPosition {
            fingerprint: "item".into(),
            position_secs: 95.,
            duration_secs: 100.,
            completed: completed(95., 100.),
            updated_at: chrono::Utc::now(),
        };
        assert!(!should_sync(&settings, &position, None));
        settings.trakt_access_token = "test-token".into();
        assert!(should_sync(&settings, &position, None));
        assert!(!should_sync(&settings, &position, Some(&position)));
        settings.trakt_scrobble = false;
        assert!(!should_sync(&settings, &position, None));
        settings.trakt_scrobble = true;
        position.completed = completed(94.99, 100.);
        assert!(!should_sync(&settings, &position, None));
        assert!(!completed(45., 0.));
        assert!(!completed(f64::INFINITY, 60.));
    }

    #[test]
    fn watch_identity_and_request_are_episode_specific() {
        let mut state = ShellState::new();
        let fp = "https://example.org/Example.S02E04.mkv";
        let mut payload = playback_payload(&state, None, fp, "Example", true).unwrap();
        payload.tmdb_id = Some(32);
        let body = history_body(&payload);
        assert!(body.get("movies").is_none());
        assert_eq!(body["shows"][0]["ids"]["tmdb"], 32);
        assert_eq!(body["shows"][0]["seasons"][0]["number"], 2);
        assert_eq!(body["shows"][0]["seasons"][0]["episodes"][0]["number"], 4);
        let trakt = &mut state.history_ui.trakt;
        trakt.watched_keys.insert("episode:tmdb:32:2:3".into());
        assert!(!already_watched(trakt, &payload));
        trakt.watched_keys.insert("episode:tmdb:32:2:4".into());
        assert!(already_watched(trakt, &payload));
        assert!(!body.to_string().contains("example.org"));
    }

    #[test]
    fn skip_unidentified_clips_and_send_matched_movies() {
        let mut state = ShellState::new();
        assert!(playback_payload(&state, None, "clip", "Screen Recording", true).is_none());
        state.media_telemetry.insert(
            "movie".into(),
            valor_core::models::MediaTelemetry {
                tmdb_id: Some(22),
                ..Default::default()
            },
        );
        let payload = playback_payload(&state, None, "movie", "Example", true).unwrap();
        let body = history_body(&payload);
        assert_eq!(body["movies"][0]["ids"]["tmdb"], 22);
        assert!(body.get("shows").is_none());
        assert!(body["movies"][0]["watched_at"].is_string());
    }

    #[test]
    fn zip_episode_resolves_ids_from_series_cache() {
        // Remote ZIP episodes often only have TMDB/IMDb IDs stored on the parent
        // show entry in `tmdb_series_cache`, not on `tmdb_library_details`.
        let mut state = ShellState::new();
        let peer = valor_ui::shell_state::ServerMediaItem {
            fingerprint: "zip-tantara-s01e19".into(),
            server_kind: "network-zip".into(),
            kind: "episode".into(),
            title: "Tantara".into(),
            series_name: Some("Tantara".into()),
            season_number: Some(1),
            episode_number: Some(19),
            ..Default::default()
        };
        state.all_remote_items.push(peer);
        let cache_key = ShellState::tmdb_cache_key("Tantara");
        state.tmdb_series_cache.insert(
            cache_key,
            valor_ui::shell_state::TmdbSeriesInfo {
                tmdb_id: 245678,
                name: "Tantara".into(),
                media_type: "tv".into(),
                imdb_id: Some("tt9999999".into()),
                ..Default::default()
            },
        );
        let payload = playback_payload(&state, None, "zip-tantara-s01e19", "Tantara", true)
            .expect("ZIP episode should build Trakt payload");
        assert_eq!(payload.tmdb_id, Some(245678));
        assert_eq!(payload.imdb_id.as_deref(), Some("tt9999999"));
        assert_eq!(payload.season_number, Some(1));
        assert_eq!(payload.episode_number, Some(19));
        let body = history_body(&payload);
        assert_eq!(body["shows"][0]["ids"]["tmdb"], 245678);
        assert_eq!(body["shows"][0]["ids"]["imdb"], "tt9999999");
        assert_eq!(body["shows"][0]["seasons"][0]["episodes"][0]["number"], 19);
    }
}

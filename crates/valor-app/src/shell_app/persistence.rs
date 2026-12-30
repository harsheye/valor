use super::{ResumeSaveState, ValorShellApp};
use std::{collections::HashSet, path::Path, time::Instant};
use valor_core::{db::DbError, models::Collection};

impl ValorShellApp {
    pub(super) fn persistence_error(&mut self, message: &str, error: impl std::fmt::Display) {
        tracing::error!(%error, "{message}");
        self.state.status_toast = Some((message.to_owned(), Instant::now()));
    }

    // Commit in input order. In particular, a fast Undo must never overtake Delete.
    pub(super) fn delete_session(&mut self, id: String) {
        let Some(selected) = self.sessions.iter().find(|s| s.id == id) else { return };
        let same_opening = |s: &valor_core::models::WatchSession| {
            s.fingerprint == selected.fingerprint && s.start_time == selected.start_time
        };
        let saves: Vec<_> = self.sessions.iter().filter(|s| same_opening(s)).cloned().collect();
        if let Err(error) = self.db.delete_watch_checkpoints(&saves) {
            self.state.history_ui.removed_session_ids.remove(&id);
            self.state.history_ui.toast = None;
            self.persistence_error("Could not delete history entry", error);
            return;
        }
        let ids: HashSet<_> = saves.iter().map(|s| s.id.as_str()).collect();
        self.sessions.retain(|s| !ids.contains(s.id.as_str()));
        self.last_deleted_session = Some(saves);
        self.rebuild_network_tiles();
        self.state.bump_data_revision();
    }

    pub(super) fn undo_delete_session(&mut self, id: String) {
        let Some(session) = self.last_deleted_session.as_ref().filter(|saves| saves.iter().any(|s| s.id == id)) else {
            return;
        };
        if let Err(error) = self.db.record_watch_sessions_batch(session) {
            self.state.history_ui.removed_session_ids.insert(id);
            self.persistence_error("Could not restore history entry", error);
            return;
        }
        if let Some(saves) = self.last_deleted_session.take() {
            self.sessions.extend(saves);
            self.sessions.sort_by_key(|s| std::cmp::Reverse((s.start_time,s.end_time)));
        }
        self.rebuild_network_tiles();
        self.state.bump_data_revision();
    }

    pub(super) fn clear_history(&mut self, reset_positions: bool) {
        if let Err(error) = self.db.clear_watch_sessions(reset_positions) {
            self.persistence_error("Could not clear history", error);
            return;
        }
        self.last_deleted_session = None;
        self.state.history_ui.toast = None;
        self.state.history_ui.removed_session_ids.clear();
        self.sessions.clear();
        self.state.network_tiles.clear();
        self.history.clear();
        if reset_positions {
            self.positions.clear();
            self.resume_save_state = ResumeSaveState::default();
        }
        self.state.bump_data_revision();
    }

    pub(super) fn reload_playlists(&mut self) {
        match self.db.get_all_collections() {
            Ok(playlists) => self.state.playlists = playlists,
            Err(error) => self.persistence_error("Could not refresh playlists", error),
        }
    }

    pub(super) fn save_playlist(&mut self, playlist: &Collection) -> bool {
        if let Err(error) = self.db.save_collection(playlist) {
            self.persistence_error("Could not save playlist", error);
            return false;
        }
        self.reload_playlists();
        true
    }

    pub(super) fn playlist(&mut self, id: &str) -> Option<Collection> {
        match self.db.get_collection_by_id(id) {
            Ok(Some(playlist)) => Some(playlist),
            Ok(None) => {
                self.persistence_error("Playlist no longer exists", id);
                None
            }
            Err(error) => {
                self.persistence_error("Could not load playlist", error);
                None
            }
        }
    }

    // collection_items.item_id references items.id, including for files opened
    // directly from the folder browser before the next library scan and
    // network stream URLs added to a playlist.
    pub(super) fn playlist_item_id(&mut self, path: &str) -> Result<String, DbError> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(DbError::NotFound("playlist item".into()));
        }
        if valor_core::network_history::is_network(trimmed) {
            self.ensure_network_playlist_item_registered(trimmed);
        } else {
            self.ensure_media_item_registered(Path::new(trimmed));
        }
        let item = self
            .items
            .iter()
            .find(|i| i.file_path.eq_ignore_ascii_case(trimmed))
            .ok_or_else(|| DbError::NotFound("playlist item".into()))?;
        if item.fingerprint.starts_with("file:")
            || valor_core::network_history::is_network(&item.file_path)
        {
            self.db
                .set_kv(&format!("playlist-path/{}", item.id), &item.file_path)?;
        }
        Ok(item.id.clone())
    }

    pub(super) fn create_playlist(&mut self, name: String, paths: Vec<String>) {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            match self.playlist_item_id(&path) {
                Ok(id) => {
                    if seen.insert(id.clone()) {
                        let title = self
                            .items
                            .iter()
                            .find(|i| i.id == id)
                            .map(|i| i.title.to_lowercase())
                            .unwrap_or_default();
                        entries.push((title, id));
                    }
                }
                Err(error) => {
                    self.persistence_error(
                        "Could not create playlist. Check the selected files.",
                        error,
                    );
                    return;
                }
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let playlist = Collection {
            id: format!("pl_{}", chrono::Utc::now().timestamp_micros()),
            name,
            collection_type: "playlist".into(),
            item_ids: entries.into_iter().map(|(_, id)| id).collect(),
            current_index: 0,
            last_played_at: None,
            is_pinned: false,
        };
        if self.save_playlist(&playlist) {
            self.state.selected_playlist_id = Some(playlist.id);
            self.state.add_to_playlist_target = None;
        }
    }
}

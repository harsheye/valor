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
        if let Err(error) = self.db.delete_watch_session(&id) {
            self.state.history_ui.removed_session_ids.remove(&id);
            self.state.history_ui.toast = None;
            self.persistence_error("Could not delete history entry", error);
            return;
        }
        self.last_deleted_session = self
            .sessions
            .iter()
            .position(|s| s.id == id)
            .map(|index| self.sessions.remove(index));
        self.rebuild_network_tiles();
        self.state.bump_data_revision();
    }

    pub(super) fn undo_delete_session(&mut self, id: String) {
        let Some(session) = self.last_deleted_session.as_ref().filter(|s| s.id == id) else {
            return;
        };
        if let Err(error) = self.db.record_watch_session(session) {
            self.state.history_ui.removed_session_ids.insert(id);
            self.persistence_error("Could not restore history entry", error);
            return;
        }
        if let Some(session) = self.last_deleted_session.take() {
            let index = self
                .sessions
                .partition_point(|s| s.start_time > session.start_time);
            self.sessions.insert(index, session);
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
    // directly from the folder browser before the next library scan.
    pub(super) fn playlist_item_id(&mut self, path: &str) -> Result<String, DbError> {
        self.ensure_media_item_registered(Path::new(path));
        let item = self
            .items
            .iter()
            .find(|i| i.file_path.eq_ignore_ascii_case(path))
            .ok_or_else(|| DbError::NotFound("playlist item".into()))?;
        if item.fingerprint.starts_with("file:") {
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

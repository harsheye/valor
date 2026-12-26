use super::Database;
use crate::models::WatchSession;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

impl Database {
    // Only recover into a new library. An intentionally cleared database
    // must never be repopulated from an older snapshot.
    pub(super) fn initialize_history_json(&self, new_library: bool) {
        let Some(path) = self.path.as_ref().map(|p| p.with_extension("history.json")) else {
            return;
        };
        if new_library && path.exists() {
            let restore = || -> Result<(), Box<dyn std::error::Error>> {
                let reader = BufReader::new(std::fs::File::open(&path)?);
                let sessions: Vec<WatchSession> = serde_json::from_reader(reader)?;
                self.record_watch_sessions_batch(&sessions)?;
                Ok(())
            };
            if let Err(error) = restore() {
                tracing::warn!(%error, "Unable to restore history JSON");
            }
        } else {
            self.sync_history_json();
        }
    }

    pub(super) fn sync_history_json(&self) {
        let Some(db) = &self.path else {
            return;
        };
        // Serialize snapshots across UI and history workers. Never hold
        // the SQLite connection while writing the file.
        let _guard = self.history_writer.lock();
        if let Err(error) = self.write_history_json(&db.with_extension("history.json")) {
            tracing::warn!(%error, "History saved in SQLite but JSON backup failed");
        }
    }

    fn write_history_json(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let mut sessions = self.get_watch_sessions(i64::MAX as usize)?;
        for session in &mut sessions {
            let fp = &session.fingerprint;
            if crate::network_history::is_network(fp)
                && fp.contains("://")
                && !crate::network_history::reusable(fp)
            {
                // Old session IDs and titles could also contain signed links.
                session.id = format!("session_{}", blake3::hash(session.id.as_bytes()));
                session.fingerprint = crate::network_history::key(fp);
                session.item_title = "Temporary stream".into();
            }
        }
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        {
            let mut writer = BufWriter::new(tmp.as_file_mut());
            serde_json::to_writer(&mut writer, &sessions)?;
            writer.flush()?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}

#[test]
fn history_survives_removal_and_restores_until_explicitly_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("valor.db");
    let backup = path.with_extension("history.json");
    let now = chrono::Utc::now();
    let session = WatchSession {
        id: "s1".into(),
        fingerprint: "fp".into(),
        collection_id: None,
        item_title: "Episode".into(),
        start_time: now,
        end_time: now,
        start_pos_secs: 0.,
        end_pos_secs: 45.,
        completed: false,
        stopped_early: true,
    };
    {
        let db = Database::open(&path).unwrap();
        db.upsert_item(&crate::models::MediaItem {
            id: "item".into(),
            fingerprint: "fp".into(),
            file_path: "/videos/episode.mp4".into(),
            title: "Episode".into(),
            duration: 100.,
            size_bytes: 10_000_000,
            width: None,
            height: None,
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: None,
            season_number: None,
            episode_number: None,
            is_missing: false,
            created_at: now,
            updated_at: now,
            peer_metadata: None,
        })
        .unwrap();
        db.record_watch_session(&session).unwrap();
        db.delete_item_by_fingerprint("fp").unwrap();
        assert_eq!(db.get_watch_sessions(1).unwrap().as_slice(), std::slice::from_ref(&session));
    }
    std::fs::remove_file(&path).unwrap();
    let db = Database::open(&path).unwrap();
    assert_eq!(db.get_watch_sessions(1).unwrap().as_slice(), std::slice::from_ref(&session));
    db.delete_watch_session("s1").unwrap();
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "[]");
    db.record_watch_session(&session).unwrap();
    db.clear_watch_sessions(false).unwrap();
    assert_eq!(std::fs::read_to_string(backup).unwrap(), "[]");
}

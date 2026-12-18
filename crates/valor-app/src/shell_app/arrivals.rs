use chrono::{Local, NaiveDate};
use std::collections::HashSet;
use valor_core::{db::Database, models::MediaItem};

/// Start with today's imports on upgrade, then retain later arrivals across
/// restarts. The library's creation timestamp survives a metadata rescan.
pub(super) fn pending(db: &Database, items: &[MediaItem]) -> HashSet<String> {
    let today = Local::now().date_naive();
    let key = "home.arrivals.first-local-day";
    let first = db
        .get_kv(key)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<NaiveDate>().ok())
        .filter(|date| *date <= today)
        .unwrap_or_else(|| {
            if let Err(e) = db.set_kv(key, &today.to_string()) {
                tracing::warn!("Cannot save arrival date: {e}");
            }
            today
        });
    let watched = db.completed_fingerprints().unwrap_or_default();
    items
        .iter()
        .filter(|item| {
            let day = item.created_at.with_timezone(&Local).date_naive();
            !item.is_missing
                && !item.fingerprint.is_empty()
                && day >= first
                && day <= today
                && !watched.contains(&item.fingerprint)
        })
        .map(|item| item.fingerprint.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use valor_core::models::PlaybackPosition;
    #[test]
    fn arrivals_survive_midnight_and_restart_until_completion() {
        let db = Database::in_memory().unwrap();
        let now = chrono::Utc::now();
        let mut item = MediaItem {
            peer_metadata: None,
            id: "episode".into(),
            title: "Episode".into(),
            fingerprint: "ep".into(),
            file_path: "ep.mkv".into(),
            size_bytes: 10_000_000,
            duration: 100.,
            width: None,
            height: None,
            is_hdr: false,
            video_codec: None,
            audio_codec: None,
            series_id: Some("series".into()),
            season_number: Some(1),
            episode_number: Some(1),
            is_missing: false,
            created_at: now,
            updated_at: now,
        };
        assert!(pending(&db, std::slice::from_ref(&item)).contains("ep"));
        item.created_at -= chrono::Duration::days(2);
        assert!(pending(&db, std::slice::from_ref(&item)).is_empty());
        db.set_kv(
            "home.arrivals.first-local-day",
            &item
                .created_at
                .with_timezone(&Local)
                .date_naive()
                .to_string(),
        )
        .unwrap();
        let mut position = PlaybackPosition {
            fingerprint: "ep".into(),
            position_secs: 40.,
            duration_secs: 100.,
            completed: false,
            updated_at: now,
        };
        db.save_playback_position(&position).unwrap();
        assert!(pending(&db, std::slice::from_ref(&item)).contains("ep"));
        position.completed = true;
        db.save_playback_position(&position).unwrap();
        assert!(pending(&db, &[item]).is_empty());
    }
}

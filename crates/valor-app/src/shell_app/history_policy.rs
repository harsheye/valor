use std::path::Path;
use valor_core::{
    db::{Database, DbError},
    models::{PlaybackPosition, WatchSession},
    settings::Settings,
};

pub(super) struct Policy {
    pub history: bool,
    pub progress: bool,
}

impl Policy {
    pub fn for_path(settings: &Settings, path: &Path) -> Self {
        let rules = settings.vlc_history_exclusions.trim();
        Self {
            history: settings.keep_watch_history
                && (settings.skin_id != "vlc" || rules.is_empty() || !excluded(path, rules)),
            progress: settings.save_playback_progress,
        }
    }

    pub fn save(&self, db: &Database, position: &PlaybackPosition, session: &WatchSession) -> Result<(), DbError> {
        match (self.history, self.progress) {
            (true, true) => db.save_playback_session(position, session),
            (false, true) => db.save_playback_position(position),
            (true, false) => db.record_watch_session(session),
            (false, false) => Ok(()),
        }
    }
}

// Match ordered literal fragments without interpreting user input as a regex.
// URL queries and credentials are not part of the media path.
pub(super) fn excluded(path: &Path, rules: &str) -> bool {
    if rules.len() > 2048 { return true; }
    let raw = path.to_string_lossy();
    let target = if raw.contains("://") {
        let Ok(url) = url::Url::parse(&raw) else { return true };
        let decoded = percent_encoding::percent_decode_str(url.path()).decode_utf8_lossy();
        format!("{}{}", url.host_str().unwrap_or_default(), decoded)
    } else {
        raw.into_owned()
    };
    let target = target.replace('\\', "/").to_lowercase();
    rules.split(';').map(str::trim).filter(|s| !s.is_empty()).any(|rule| {
        let mut rest = target.as_str();
        for part in rule.replace('\\', "/").to_lowercase().split('*').filter(|p| !p.is_empty()) {
            let Some((_, suffix)) = rest.split_once(part) else { return false };
            rest = suffix;
        }
        true
    })
}

#[test]
fn vlc_history_path_rules() {
    let mut s = Settings::default();
    s.skin_id = "vlc".into();
    s.vlc_history_exclusions = r" Private Files ; Extras\*Demo*.mkv ; [test] ; ".into();
    for path in ["C:/EXTRAS/01demo-2.MKV", "/tmp/[test].mp4", "https://example.invalid/Private%20Files/movie"] {
        assert!(!Policy::for_path(&s, Path::new(path)).history);
    }
    for path in ["/demo/extras/movie.mkv", "https://example.invalid/test?name=demo.mkv", "/test"] {
        assert!(Policy::for_path(&s, Path::new(path)).history);
    }
    s.vlc_history_exclusions = "a".repeat(2049);
    assert!(!Policy::for_path(&s, Path::new("movie")).history);
    s.skin_id = "netflix".into();
    assert!(Policy::for_path(&s, Path::new("movie")).history);
    s.keep_watch_history = false;
    assert!(!Policy::for_path(&s, Path::new("movie")).history);
}

#[test]
fn vlc_history_sqlite_separates_resume() {
    let db = Database::in_memory().unwrap();
    let mut s = Settings::default();
    s.skin_id = "vlc".into();
    s.vlc_history_exclusions = "private".into();
    let now = chrono::Utc::now();
    for (name, progress, history) in [
        ("private-a", true, false), ("private-b", false, false),
        ("movie-a", true, true), ("movie-b", false, true),
    ] {
        s.save_playback_progress = progress;
        let pos = PlaybackPosition {
            fingerprint: name.into(), position_secs: 12., duration_secs: 60.,
            completed: false, updated_at: now,
        };
        let session = WatchSession {
            id: name.into(), fingerprint: name.into(), collection_id: None, item_title: name.into(),
            start_time: now, end_time: now, start_pos_secs: 0., end_pos_secs: 12.,
            completed: false, stopped_early: true,
        };
        Policy::for_path(&s, Path::new(name)).save(&db, &pos, &session).unwrap();
        assert_eq!(db.get_playback_position(name).unwrap().is_some(), progress);
        assert_eq!(db.get_watch_session_by_id(name).unwrap().is_some(), history);
    }
}

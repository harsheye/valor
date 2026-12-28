use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct TraktMarkPayload {
    pub fingerprint: String,
    pub title: String,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    pub imdb_id: Option<String>,
    pub tmdb_id: Option<u32>,
}

#[derive(Debug, Clone)]
pub enum TraktSyncEvent {
    WatchedCacheUpdated(HashSet<String>),
    MarkSucceeded {
        fingerprint: String,
    },
    MarkFailed {
        fingerprint: String,
    },
    /// Ratings the user gave on Trakt, keyed the same way as
    /// `ShellState::trakt_ratings` (`movie:<tmdb>` / `show:<tmdb>` /
    /// `episode:<tmdb>:<s>:<e>` + lowercase-title fallback).
    RatingsUpdated(std::collections::HashMap<String, f32>),
}

#[derive(Debug, Default)]
pub struct TraktHistoryState {
    pub syncing: bool,
    pub watched_keys: HashSet<String>,
    pub pending: HashSet<String>,
    pub locally_saved_pending: HashSet<String>,
    pub confirmed_marks: HashSet<String>,
    pub last_cache_refresh: Option<std::time::Instant>,
    pub backoff_until: Option<std::time::Instant>,
}

impl TraktHistoryState {
    pub fn apply_event(&mut self, ev: TraktSyncEvent) -> Option<String> {
        match ev {
            TraktSyncEvent::WatchedCacheUpdated(keys) => {
                self.syncing = false;
                self.watched_keys = keys;
                self.last_cache_refresh = Some(std::time::Instant::now());
                None
            }
            TraktSyncEvent::MarkSucceeded { fingerprint } => {
                self.pending.remove(&fingerprint);
                self.locally_saved_pending.remove(&fingerprint);
                self.watched_keys.insert(fingerprint.clone());
                self.confirmed_marks.insert(fingerprint);
                None
            }
            // A full history sync has no individual media fingerprint.
            TraktSyncEvent::MarkFailed { fingerprint } if fingerprint.is_empty() => {
                self.syncing = false;
                Some("Could not sync Trakt history. Try again.".to_owned())
            }
            TraktSyncEvent::MarkFailed { fingerprint } => {
                self.pending.remove(&fingerprint);
                if self.locally_saved_pending.remove(&fingerprint) {
                    Some("Marked watched in Valor only. Retry on Trakt.".into())
                } else {
                    Some("Could not mark watched on Trakt. Try again.".into())
                }
            }
            TraktSyncEvent::RatingsUpdated(_) => None,
        }
    }

    pub fn needs_refresh(&self) -> bool {
        match self.last_cache_refresh {
            None => true,
            Some(t) => t.elapsed() >= std::time::Duration::from_secs(30 * 60),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_sync_distinguishes_local_save_from_manual_mark() {
        let mut state = TraktHistoryState::default();
        state.locally_saved_pending.insert("episode".into());
        let failure = || TraktSyncEvent::MarkFailed { fingerprint: "episode".into() };
        assert!(state.apply_event(failure()).unwrap().contains("Valor only"));
        assert!(!state.apply_event(failure()).unwrap().contains("Valor only"));
        assert!(state.confirmed_marks.is_empty());
    }

    #[test]
    fn only_a_successful_mark_turns_the_icon_black() {
        let mut state = TraktHistoryState::default();
        let fingerprint = "fp".to_owned();
        state.pending.insert(fingerprint.clone());
        assert!(state
            .apply_event(TraktSyncEvent::MarkFailed {
                fingerprint: fingerprint.clone()
            })
            .is_some());
        assert!(state.pending.is_empty() && state.confirmed_marks.is_empty());
        state.pending.insert(fingerprint.clone());
        state.apply_event(TraktSyncEvent::MarkSucceeded {
            fingerprint: fingerprint.clone(),
        });
        assert!(state.pending.is_empty() && state.confirmed_marks.contains(&fingerprint));
    }

    #[test]
    fn failed_repeat_keeps_the_previous_watch() {
        let mut state = TraktHistoryState::default();
        state.apply_event(TraktSyncEvent::MarkSucceeded {
            fingerprint: "fp".into(),
        });
        state.apply_event(TraktSyncEvent::WatchedCacheUpdated(HashSet::new()));
        state.apply_event(TraktSyncEvent::MarkFailed {
            fingerprint: "fp".into(),
        });
        assert!(state.confirmed_marks.contains("fp"));
    }
}

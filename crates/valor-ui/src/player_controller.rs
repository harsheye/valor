use crate::{
    player_ui::{PlayerUiAction, PlayerUiState},
    series_provider::SeriesData,
    shell_tokens::ShellTokens,
};
use egui::Shape;
use std::path::PathBuf;
use valor_player::{PlaybackState, PlayerCommand, PlayerSnapshot, PlayerTrack};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerItem {
    pub id: String,
    pub title: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerEvent {
    TimeUpdate(f64),
    Ended,
    ItemChanged(Option<String>),
    TracksChanged,
}

#[derive(Debug, Clone, Default)]
pub struct PlayerEventTracker {
    last_time: f64,
    last_finished: bool,
    last_item_id: Option<String>,
    last_tracks_sig: (usize, usize, Option<i64>, Option<i64>),
}

impl PlayerEventTracker {
    #[expect(clippy::too_many_arguments, reason = "Preserve the public playback polling API for track and item updates.")]
    pub fn poll(
        &mut self,
        current_time: f64,
        finished: bool,
        item_id: Option<&str>,
        audio_tracks: &[PlayerTrack],
        subtitle_tracks: &[PlayerTrack],
        active_audio: Option<i64>,
        active_subtitle: Option<i64>,
    ) -> Vec<PlayerEvent> {
        let mut events = Vec::new();
        if (current_time - self.last_time).abs() > 0.01 {
            self.last_time = current_time;
            events.push(PlayerEvent::TimeUpdate(current_time));
        }
        if finished && !self.last_finished {
            events.push(PlayerEvent::Ended);
        }
        self.last_finished = finished;

        let item_owned = item_id.map(str::to_string);
        if item_owned != self.last_item_id {
            self.last_item_id = item_owned.clone();
            events.push(PlayerEvent::ItemChanged(item_owned));
        }

        let sig = (
            audio_tracks.len(),
            subtitle_tracks.len(),
            active_audio,
            active_subtitle,
        );
        if sig != self.last_tracks_sig {
            self.last_tracks_sig = sig;
            events.push(PlayerEvent::TracksChanged);
        }

        events
    }
}

pub type EpisodeArtwork<'a> = dyn FnMut(&crate::series_provider::EpisodeInfo) -> Option<egui::TextureId> + 'a;

pub struct PlayerController<'a> {
    pub playing: bool,
    pub current_time: f64,
    pub duration: f64,
    pub buffered: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub fullscreen: bool,
    pub current_item: Option<ControllerItem>,
    pub audio_tracks: Vec<PlayerTrack>,
    pub subtitle_tracks: Vec<PlayerTrack>,
    pub active_audio: Option<i64>,
    pub active_subtitle: Option<i64>,
    pub cues: String,
    pub buffering: bool,
    /// Live output level in 0.0-1.0 (0 when paused/muted/no audio).
    pub audio_peak: f32,
    /// True when audio is actually playing (not paused, muted, or silent).
    pub audio_active: bool,

    pub artwork: Option<&'a mut EpisodeArtwork<'a>>,
    events: Vec<PlayerEvent>,
    snapshot: &'a PlayerSnapshot,
    tokens: &'a ShellTokens,
    video_shape: Option<Shape>,
    ui_state: &'a mut PlayerUiState,
    error: Option<&'a str>,
    action: PlayerUiAction,
    command_sender: &'a mut dyn FnMut(PlayerCommand),
}

impl<'a> PlayerController<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        snapshot: &'a PlayerSnapshot,
        tokens: &'a ShellTokens,
        video_shape: Option<Shape>,
        ui_state: &'a mut PlayerUiState,
        error: Option<&'a str>,
        command_sender: &'a mut dyn FnMut(PlayerCommand),
    ) -> Self {
        let playing = snapshot.state == PlaybackState::Playing;
        let current_time = snapshot.position_secs.max(0.0);
        let duration = snapshot.duration_secs.max(0.0);
        let buffered = current_time;
        let volume = snapshot.volume;
        let muted = snapshot.muted;
        let speed = if snapshot.speed > 0.0 { snapshot.speed } else { 1.0 };
        let fullscreen = ui_state.is_fullscreen;

        let current_item = snapshot.path.as_ref().map(|p| {
            let id = p.to_string_lossy().to_string();
            let title = valor_player::resolve_snapshot_title(snapshot, ui_state.remote_title.as_deref());
            ControllerItem {
                id,
                title,
                path: p.clone(),
            }
        });

        let audio_tracks: Vec<PlayerTrack> = snapshot
            .tracks
            .iter()
            .filter(|t| t.kind == "audio")
            .cloned()
            .collect();
        let subtitle_tracks: Vec<PlayerTrack> = snapshot
            .tracks
            .iter()
            .filter(|t| t.kind == "sub")
            .cloned()
            .collect();

        let active_audio = audio_tracks.iter().find(|t| t.selected).map(|t| t.id);
        let active_subtitle = subtitle_tracks.iter().find(|t| t.selected).map(|t| t.id);
        let cues = ui_state.current_subtitle_cue.clone();
        let buffering = matches!(
            snapshot.state,
            PlaybackState::Buffering | PlaybackState::Loading | PlaybackState::Seeking
        ) || ui_state.is_seeking;

        let finished = matches!(snapshot.state, PlaybackState::Finished | PlaybackState::Ending);
        let audio_peak = snapshot.audio_peak.clamp(0.0, 1.0);
        let audio_active = playing && !muted && snapshot.volume > 0. && audio_peak > 0.004;
        let events = ui_state.controller_events.poll(
            current_time,
            finished,
            current_item.as_ref().map(|i| i.id.as_str()),
            &audio_tracks,
            &subtitle_tracks,
            active_audio,
            active_subtitle,
        );

        Self {
            playing,
            current_time,
            duration,
            buffered,
            volume,
            muted,
            speed,
            fullscreen,
            current_item,
            audio_tracks,
            subtitle_tracks,
            active_audio,
            active_subtitle,
            cues,
            buffering,
            audio_peak,
            audio_active,
            events,
            snapshot,
            tokens,
            video_shape,
            ui_state,
            error,
            action: PlayerUiAction::default(),
            artwork: None,
            command_sender,
        }
    }

    pub fn events(&self) -> &[PlayerEvent] {
        &self.events
    }

    pub fn play(&mut self) {
        (self.command_sender)(PlayerCommand::Play {
            token: self.snapshot.token,
        });
    }

    pub fn pause(&mut self) {
        (self.command_sender)(PlayerCommand::Pause {
            token: self.snapshot.token,
        });
    }

    pub fn toggle(&mut self) {
        (self.command_sender)(PlayerCommand::Toggle {
            token: self.snapshot.token,
        });
    }

    pub fn can_seek(&self) -> bool {
        !self.snapshot.seek_blocked || self.snapshot.effective_seek_window().is_some()
    }

    pub fn seek(&mut self, t: f64) {
        if !self.can_seek() { return; }
        let clamped = if self.duration > 0.0 {
            t.clamp(0.0, self.duration)
        } else {
            t.max(0.0)
        };
        let clamped = self.snapshot.seek_target(clamped);
        (self.command_sender)(PlayerCommand::Seek {
            token: self.snapshot.token,
            seconds: clamped,
            exact: self.snapshot.effective_seek_window().is_some(),
        });
    }

    pub fn skip(&mut self, delta: f64) {
        if !self.can_seek() { return; }
        (self.command_sender)(PlayerCommand::SkipRel {
            token: self.snapshot.token,
            seconds: delta,
        });
    }

    /// Skip to an absolute destination while keeping the last frame visible.
    pub fn skip_to(&mut self, t: f64, exact: bool) {
        if !self.can_seek() { return; }
        let (duration, token) = (self.duration, self.snapshot.token);
        let clamped = if duration > 0.0 {
            t.clamp(0.0, duration)
        } else {
            t.max(0.0)
        };
        let clamped = self.snapshot.seek_target(clamped);
        self.ui_state.skip_transition =
            Some(crate::player_ui::SkipTransitionState::new(clamped));
        self.ui_state.seek_hold = Some((clamped, std::time::Instant::now()));
        (self.command_sender)(PlayerCommand::Skip {
            token,
            seconds: clamped,
            exact,
        });
    }

    pub fn set_volume(&mut self, volume: f64) {
        (self.command_sender)(PlayerCommand::SetVolume {
            token: self.snapshot.token,
            volume: volume.clamp(0.0, valor_player::MAX_VOLUME),
        });
    }

    pub fn set_muted(&mut self, muted: bool) {
        (self.command_sender)(PlayerCommand::SetMute {
            token: self.snapshot.token,
            muted,
        });
    }

    pub fn set_speed(&mut self, speed: f64) {
        (self.command_sender)(PlayerCommand::SetSpeed {
            token: self.snapshot.token,
            speed: speed.clamp(0.25, 4.0),
        });
    }

    pub fn set_audio(&mut self, id: i64) {
        (self.command_sender)(PlayerCommand::SelectTrack {
            token: self.snapshot.token,
            id,
            kind: "audio".to_string(),
        });
    }

    pub fn set_subtitle(&mut self, id: Option<i64>) {
        match id {
            Some(track_id) => {
                (self.command_sender)(PlayerCommand::SelectTrack {
                    token: self.snapshot.token,
                    id: track_id,
                    kind: "sub".to_string(),
                });
            }
            None => {
                (self.command_sender)(PlayerCommand::DisableSubtitles {
                    token: self.snapshot.token,
                });
            }
        }
    }

    pub fn play_item(&mut self, id: &str) {
        // Never queue a TMDB-only episode: it is listed in the panel
        // (greyed out) but has no local file / server stream to open.
        if id.trim().is_empty() {
            return;
        }
        if let Some(series) = self.ui_state.series_data.as_ref() {
            let target_norm = id.replace('\\', "/").to_ascii_lowercase();
            let known_unavailable = series.seasons.iter().flat_map(|s| &s.episodes).any(|ep| {
                !ep.is_available
                    && ep.id.replace('\\', "/").to_ascii_lowercase() == target_norm
            });
            if known_unavailable {
                return;
            }
        }
        let target_norm = id.replace('\\', "/").to_ascii_lowercase();
        if let Some(idx) = self.snapshot.queue.iter().position(|q| {
            q.path
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase()
                == target_norm
        }) {
            (self.command_sender)(PlayerCommand::JumpTo {
                token: self.snapshot.token,
                index: idx,
            });
        } else {
            self.action.play_item_id = Some(id.to_string());
        }
    }

    pub fn next(&mut self) {
        if let Some(series) = self.ui_state.series_data.as_ref() {
            if let Some(next_ep) = series.next_episode.as_ref() {
                let id = next_ep.id.clone();
                self.play_item(&id);
                return;
            }
        }
        (self.command_sender)(PlayerCommand::Next {
            token: self.snapshot.token,
        });
    }

    pub fn prev(&mut self) {
        (self.command_sender)(PlayerCommand::Prev {
            token: self.snapshot.token,
        });
    }

    pub fn toggle_fullscreen(&mut self) {
        let target = !self.fullscreen;
        self.fullscreen = target;
        self.ui_state.is_fullscreen = target;
        self.action.toggle_fullscreen = Some(target);
    }

    pub fn exit(&mut self) {
        self.action.leave = true;
    }

    pub fn series(&self) -> Option<&SeriesData> {
        self.ui_state.series_data.as_deref()
    }

    pub fn visible_artwork(&mut self, ui: &egui::Ui, rect: egui::Rect, ep: &crate::series_provider::EpisodeInfo) -> Option<egui::TextureId> {
        if !ui.is_rect_visible(rect) { return None; }
        match self.artwork.as_mut() {
            Some(resolve) => resolve(ep),
            None => self.ui_state.episode_thumbnails.get(&ep.id).copied(),
        }
    }

    pub fn snapshot(&self) -> &PlayerSnapshot {
        self.snapshot
    }

    pub fn tokens(&self) -> &ShellTokens {
        self.tokens
    }

    pub fn take_video_shape(&mut self) -> Option<Shape> {
        self.video_shape.take()
    }

    pub fn error(&self) -> Option<&str> {
        self.error
    }

    pub fn ui_state(&self) -> &PlayerUiState {
        self.ui_state
    }

    pub fn ui_state_mut(&mut self) -> &mut PlayerUiState {
        self.ui_state
    }

    pub fn split_for_legacy(&mut self) -> (&PlayerSnapshot, &ShellTokens, &mut PlayerUiState) {
        (self.snapshot, self.tokens, self.ui_state)
    }

    pub(crate) fn show_options(&mut self, ui: &mut egui::Ui, opened: bool) {
        use crate::cnx_player::{self, PanelKind};
        let kind = if self.ui_state.subtitles_popup_open {
            PanelKind::SubsAudio
        } else if self.ui_state.panel == Some(crate::player_ui::PlayerPanel::Viewing) {
            PanelKind::Viewing
        } else { return };
        let layout = cnx_player::compute_layout(ui.max_rect(), 1., self.fullscreen, Some(kind), false);
        if let Some(rect) = layout.panel {
            let draw = if kind == PanelKind::Viewing {
                cnx_player::show_viewing_panel
            } else { cnx_player::show_subs_audio_panel };
            draw(ui, (rect, layout.is_sheet), self.snapshot, self.ui_state, &mut self.action, self.command_sender, opened);
        }
    }

    pub fn show_window_actions(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        crate::cnx_player::show_window_actions(ui, rect, self.ui_state, &mut self.action);
    }

    pub fn action_mut(&mut self) -> &mut PlayerUiAction {
        &mut self.action
    }

    pub fn raw_command(&mut self, cmd: PlayerCommand) {
        (self.command_sender)(cmd);
    }

    pub fn finish(self) -> PlayerUiAction {
        self.action
    }
}

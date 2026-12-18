use super::{PlayerCommand, PlayerService, PlayerUiState};
use std::time::{Duration, Instant};
use valor_core::settings::Settings;
use PlayerCommand::*;

#[derive(Default)]
pub(super) struct SoundPreferences {
    applied: Option<(f64, bool, String)>,
    save_due: Option<Instant>,
}

pub(super) fn preference_change(command: &PlayerCommand) -> Option<PlayerCommand> {
    matches!(
        command,
        SetVolume { .. }
            | SetMute { .. }
            | SetAudioDevice { .. }
            | SetEqualizer { .. }
            | SetAudioBoostPreset { .. }
            | SetAudioDownmix { .. }
            | SetAudioDelay { .. }
    )
    .then(|| command.clone())
}

impl SoundPreferences {
    pub(super) fn restore(&mut self, player: &PlayerService, ui: &mut PlayerUiState, s: &Settings) {
        self.apply_output(player, s);
        ui.eq_preset.clone_from(&s.player_eq_preset);
        ui.eq_bands = s.player_eq_bands;
        ui.audio_boost_preset.clone_from(&s.audio_boost_preset);
        ui.audio_downmix.clone_from(&s.audio_downmix);
        ui.audio_delay_secs = s.audio_delay_secs;
        let token = player.snapshot().read().token;
        for command in [
            SetEqualizer {
                token,
                bands_db: ui.eq_bands,
            },
            SetAudioBoostPreset {
                token,
                preset: ui.audio_boost_preset.clone(),
            },
            SetAudioDownmix {
                token,
                mode: ui.audio_downmix.clone(),
            },
            SetAudioDelay {
                token,
                secs: ui.audio_delay_secs,
            },
        ] {
            if let Err(error) = player.send(command) {
                tracing::warn!("Could not restore sound settings: {error}");
            }
        }
    }

    // The Settings page can also change these controls outside the player.
    fn apply_output(&mut self, player: &PlayerService, s: &Settings) {
        if self
            .applied
            .as_ref()
            .is_some_and(|(v, m, d)| *v == s.volume && *m == s.is_muted && d == &s.audio_device)
        {
            return;
        }
        let token = player.snapshot().read().token;
        for command in [
            SetMute {
                token,
                muted: s.is_muted,
            },
            SetVolume {
                token,
                volume: s.volume * 100.,
            },
            SetAudioDevice {
                token,
                device: s.audio_device.clone(),
            },
        ] {
            if let Err(error) = player.send(command) {
                tracing::warn!("Could not apply audio output: {error}");
            }
        }
        self.applied = Some((s.volume, s.is_muted, s.audio_device.clone()));
    }

    pub(super) fn remember(&mut self, change: PlayerCommand, ui: &PlayerUiState, s: &mut Settings) {
        match change {
            SetVolume { volume, .. } => {
                s.volume = volume.clamp(0., valor_player::MAX_VOLUME) / 100.
            }
            SetMute { muted, .. } => s.is_muted = muted,
            SetAudioDevice { device, .. } => s.audio_device = device,
            SetEqualizer { bands_db, .. } => {
                s.player_eq_bands = bands_db;
                s.player_eq_preset.clone_from(&ui.eq_preset);
            }
            SetAudioBoostPreset { preset, .. } => s.audio_boost_preset = preset,
            SetAudioDownmix { mode, .. } => s.audio_downmix = mode,
            SetAudioDelay { secs, .. } => s.audio_delay_secs = secs,
            _ => return,
        }
        self.applied = Some((s.volume, s.is_muted, s.audio_device.clone()));
        self.save_due = Some(Instant::now() + Duration::from_millis(400));
    }

    pub(super) fn update(&mut self, ctx: &egui::Context, player: &PlayerService, s: &Settings) {
        self.apply_output(player, s);
        if let Some(due) = self.save_due {
            if let Some(delay) = due.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(delay);
            } else {
                self.flush(s);
            }
        }
    }

    pub(super) fn flush(&mut self, s: &Settings) {
        if self.save_due.take().is_some() {
            if let Err(error) = s.save() {
                tracing::warn!("Could not save sound settings: {error}");
            }
        }
    }
}

#[test]
fn sound_roundtrip_preserves_boosted_volume_mute_and_effects() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut settings = Settings::default();
    let mut sound = SoundPreferences::default();
    let mut ui = PlayerUiState::default();
    ui.eq_preset = "Custom".into();
    let token = 1;
    for command in [
        SetVolume {
            token,
            volume: 137.,
        },
        SetMute { token, muted: true },
        SetAudioDevice {
            token,
            device: "test-output".into(),
        },
        SetEqualizer {
            token,
            bands_db: [2.; 10],
        },
        SetAudioDelay { token, secs: -0.15 },
        SetAudioBoostPreset {
            token,
            preset: "night".into(),
        },
        SetAudioDownmix {
            token,
            mode: "mono".into(),
        },
    ] {
        sound.remember(preference_change(&command).unwrap(), &ui, &mut settings);
    }
    settings.save_to_path(&path).unwrap();
    let saved = Settings::load_from_path(path).unwrap();
    assert_eq!(saved.volume, 1.37);
    assert!(saved.is_muted);
    assert_eq!(saved.audio_device, "test-output");
    assert_eq!(saved.player_eq_preset, "Custom");
    assert_eq!(saved.player_eq_bands, [2.; 10]);
    assert_eq!(saved.audio_delay_secs, -0.15);
    assert_eq!(saved.audio_boost_preset, "night");
    assert_eq!(saved.audio_downmix, "mono");
}

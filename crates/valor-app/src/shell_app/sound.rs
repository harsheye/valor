use super::{PlayerCommand, PlayerService, PlayerUiState};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use valor_core::settings::Settings;
use valor_player::PlayerTrack;
use PlayerCommand::*;

pub(super) const SERIES_TRACK_PREFS_KV: &str = "series_track_prefs_v1";

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(super) struct SeriesTrackPref {
    pub(super) audio_lang: Option<String>,
    pub(super) audio_title: Option<String>,
    pub(super) audio_occurrence: usize,
    pub(super) sub_off: bool,
    pub(super) sub_lang: Option<String>,
    pub(super) sub_title: Option<String>,
    pub(super) sub_occurrence: usize,
}

fn norm_lang(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim().to_ascii_lowercase();
    (!s.is_empty()).then_some(s)
}

fn track_occurrence(tracks: &[PlayerTrack], kind: &str, id: i64) -> usize {
    let Some(target) = tracks.iter().find(|t| t.kind == kind && t.id == id) else {
        return 0;
    };
    let lang = norm_lang(target.language.as_deref());
    tracks
        .iter()
        .filter(|t| t.kind == kind && norm_lang(t.language.as_deref()) == lang)
        .position(|t| t.id == id)
        .unwrap_or(0)
}

pub(super) fn pick_saved_track(
    tracks: &[PlayerTrack],
    kind: &str,
    lang: Option<&str>,
    title: Option<&str>,
    occurrence: usize,
) -> Option<i64> {
    let wanted_lang = norm_lang(lang);
    let wanted_title = title.map(|t| t.trim().to_ascii_lowercase()).filter(|t| !t.is_empty());
    let candidates: Vec<&PlayerTrack> = tracks
        .iter()
        .filter(|t| t.kind == kind && (wanted_lang.is_none() || norm_lang(t.language.as_deref()) == wanted_lang))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    if let Some(t) = candidates
        .get(occurrence)
        .filter(|tr| {
            wanted_title
                .as_deref()
                .is_none_or(|wt| tr.title.as_deref().is_some_and(|tt| tt.trim().to_ascii_lowercase() == wt))
        })
    {
        return Some(t.id);
    }
    if let Some(wt) = wanted_title.as_deref() {
        if let Some(t) = candidates
            .iter()
            .find(|tr| tr.title.as_deref().is_some_and(|tt| tt.trim().to_ascii_lowercase() == wt))
        {
            return Some(t.id);
        }
    }
    candidates
        .get(occurrence)
        .or_else(|| candidates.first())
        .map(|t| t.id)
}

#[derive(Default)]
pub(super) struct SeriesTrackMemory {
    pub(super) prefs: HashMap<String, SeriesTrackPref>,
    applied_token: Option<u64>,
}

impl SeriesTrackMemory {
    pub(super) fn load(&mut self, db: &valor_core::db::Database) {
        if let Ok(Some(json)) = db.get_kv(SERIES_TRACK_PREFS_KV) {
            if let Ok(map) = serde_json::from_str::<HashMap<String, SeriesTrackPref>>(&json) {
                self.prefs = map;
            }
        }
    }

    pub(super) fn save(&self, db: &valor_core::db::Database) {
        if let Ok(json) = serde_json::to_string(&self.prefs) {
            if let Err(error) = db.set_kv(SERIES_TRACK_PREFS_KV, &json) {
                tracing::warn!(%error, "Could not persist sound data");
            }
        }
    }

    pub(super) fn record_command(
        &mut self,
        series_key: &str,
        tracks: &[PlayerTrack],
        cmd: &PlayerCommand,
        db: &valor_core::db::Database,
    ) {
        let key = series_key.trim().to_lowercase();
        if key.is_empty() {
            return;
        }
        match cmd {
            PlayerCommand::SelectTrack { kind, id, .. } if kind == "audio" => {
                if let Some(tr) = tracks.iter().find(|t| t.kind == "audio" && t.id == *id) {
                    let entry = self.prefs.entry(key).or_default();
                    entry.audio_lang = norm_lang(tr.language.as_deref());
                    entry.audio_title = tr.title.clone();
                    entry.audio_occurrence = track_occurrence(tracks, "audio", *id);
                    self.save(db);
                }
            }
            PlayerCommand::SelectTrack { kind, id, .. } if kind == "sub" => {
                if let Some(tr) = tracks.iter().find(|t| t.kind == "sub" && t.id == *id) {
                    let entry = self.prefs.entry(key).or_default();
                    entry.sub_off = false;
                    entry.sub_lang = norm_lang(tr.language.as_deref());
                    entry.sub_title = tr.title.clone();
                    entry.sub_occurrence = track_occurrence(tracks, "sub", *id);
                    self.save(db);
                }
            }
            PlayerCommand::DisableSubtitles { .. } => {
                let entry = self.prefs.entry(key).or_default();
                entry.sub_off = true;
                self.save(db);
            }
            _ => {}
        }
    }

    pub(super) fn maybe_apply(
        &mut self,
        series_key: &str,
        token: u64,
        tracks: &[PlayerTrack],
        player: &PlayerService,
    ) {
        if tracks.is_empty() || self.applied_token == Some(token) {
            return;
        }
        let key = series_key.trim().to_lowercase();
        let Some(pref) = self.prefs.get(&key) else {
            self.applied_token = Some(token);
            return;
        };
        let has_audio = tracks.iter().any(|t| t.kind == "audio");
        let has_sub = tracks.iter().any(|t| t.kind == "sub");
        if let Some(ref lang) = pref.audio_lang {
            if has_audio {
                if let Some(id) = pick_saved_track(
                    tracks,
                    "audio",
                    Some(lang),
                    pref.audio_title.as_deref(),
                    pref.audio_occurrence,
                ) {
                    if !tracks.iter().any(|t| t.kind == "audio" && t.id == id && t.selected) {
                        let _ = player.send(PlayerCommand::SelectTrack {
                            token,
                            kind: "audio".into(),
                            id,
                        });
                    }
                }
            }
        }
        if pref.sub_off {
            if has_sub && tracks.iter().any(|t| t.kind == "sub" && t.selected) {
                let _ = player.send(PlayerCommand::DisableSubtitles { token });
            }
        } else if let Some(ref lang) = pref.sub_lang {
            if has_sub {
                if let Some(id) = pick_saved_track(
                    tracks,
                    "sub",
                    Some(lang),
                    pref.sub_title.as_deref(),
                    pref.sub_occurrence,
                ) {
                    if !tracks.iter().any(|t| t.kind == "sub" && t.id == id && t.selected) {
                        let _ = player.send(PlayerCommand::SelectTrack {
                            token,
                            kind: "sub".into(),
                            id,
                        });
                    }
                }
            }
        }
        if has_audio || has_sub {
            self.applied_token = Some(token);
        }
    }

    pub(super) fn reset_for_new_token(&mut self, token: u64) {
        if self.applied_token.is_some_and(|t| t != token) {
            self.applied_token = None;
        }
    }
}

#[derive(Default)]
pub(super) struct SoundPreferences {
    applied: Option<(f64, bool, String)>,
    save_due: Option<Instant>,
    pub(super) series_tracks: SeriesTrackMemory,
}

pub(super) fn preference_change(command: &PlayerCommand) -> Option<PlayerCommand> {
    matches!(
        command,
        SetVolume { .. }
            | SetMute { .. }
            | SetAudioDevice { .. }
            | SetEqualizer { .. }
            | SetAudioEffects { .. }
            | SetVideoEffects { .. }
            | SetPictureControls { .. }
            | SetSpeed { .. }
            | SetAudioBoostPreset { .. }
            | SetAudioDownmix { .. }
            | SetAudioDelay { .. }
    )
    .then(|| command.clone())
}

fn output_device(s: &Settings) -> &str {
    if matches!(s.skin_id.as_str(), "vlc" | "oled-black") && !s.audio_device.trim().is_empty() {
        &s.audio_device
    } else {
        "auto"
    }
}

#[test]
fn output_device_is_scoped_to_vlc_and_oled() {
    let mut s = Settings::default();
    s.audio_device = "headset".into();
    for skin in ["vlc", "netflix", "tissuepaper", "cnx", "oled-black"] {
        s.skin_id = skin.into();
        assert_eq!(output_device(&s), if matches!(skin, "vlc" | "oled-black") { "headset" } else { "auto" });
    }
}

impl SoundPreferences {
    pub(super) fn restore(&mut self, player: &PlayerService, ui: &mut PlayerUiState, s: &Settings) {
        self.apply_output(player, s);
        ui.eq_preset.clone_from(&s.player_eq_preset);
        ui.eq_bands = s.player_eq_bands;
        ui.audio_effects = s.player_audio_effects.clone();
        ui.video_effects = s.player_video_effects.clone();
        ui.waveform_enabled = s.vlc_waveform_seekbar;
        ui.sub_timeline_enabled = s.vlc_subtitle_timeline;
        ui.audio_boost_preset.clone_from(&s.audio_boost_preset);
        ui.audio_downmix.clone_from(&s.audio_downmix);
        ui.audio_delay_secs = s.audio_delay_secs;
        let picture = &s.player_picture;
        ui.picture_enabled = picture.enabled;
        ui.picture_lighting = picture.lighting;
        ui.picture_shadows = picture.shadows;
        ui.picture_contrast = picture.contrast;
        ui.picture_sharpness = picture.sharpness;
        ui.picture_vibrance = picture.vibrance;
        ui.picture_hue = picture.hue;
        ui.picture_deband = picture.deband;
        ui.picture_hdr_boost = picture.hdr_boost;
        let token = player.snapshot().read().token;
        let picture_command = ui.picture_controls_command(&player.snapshot().read(), picture.enabled);
        for command in [
            picture_command,
            SetSpeed { token, speed: s.playback_speed.clamp(0.1, 4.) },
            SetEqualizer {
                token,
                bands_db: ui.eq_bands,
            },
            SetAudioEffects {
                token,
                effects: ui.audio_effects.clone(),
            },
            SetVideoEffects {
                token,
                effects: ui.video_effects.clone(),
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

    fn apply_output(&mut self, player: &PlayerService, s: &Settings) {
        if self
            .applied
            .as_ref()
            .is_some_and(|(v, m, d)| *v == s.volume && *m == s.is_muted && d == output_device(s))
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
                device: output_device(s).to_owned(),
            },
        ] {
            if let Err(error) = player.send(command) {
                tracing::warn!("Could not apply audio output: {error}");
            }
        }
        self.applied = Some((s.volume, s.is_muted, output_device(s).to_owned()));
    }

    pub(super) fn remember(&mut self, change: PlayerCommand, ui: &PlayerUiState, s: &mut Settings) {
        match change {
            SetVolume { volume, .. } => {
                s.volume = volume.clamp(0., valor_player::MAX_VOLUME) / 100.
            }
            SetMute { muted, .. } => s.is_muted = muted,
            SetAudioDevice { device, .. } if matches!(s.skin_id.as_str(), "vlc" | "oled-black") => s.audio_device = device,
            SetSpeed { speed, .. } if speed.is_finite() => s.playback_speed = speed.clamp(0.1, 4.),
            SetPictureControls { enabled, lighting, shadows, contrast, sharpness, vibrance, hue, deband, hdr_boost, .. } => {
                s.player_picture = valor_core::settings::PictureSettings {
                    enabled, lighting, shadows, contrast, sharpness, vibrance, hue, deband, hdr_boost,
                };
            }
            SetEqualizer { bands_db, .. } => {
                s.player_eq_bands = bands_db;
                s.player_eq_preset.clone_from(&ui.eq_preset);
            }
            SetAudioEffects { effects, .. } => {
                s.player_audio_effects = effects;
            }
            SetVideoEffects { effects, .. } => {
                s.player_video_effects = effects;
            }
            SetAudioBoostPreset { preset, .. } => s.audio_boost_preset = preset,
            SetAudioDownmix { mode, .. } => s.audio_downmix = mode,
            SetAudioDelay { secs, .. } => s.audio_delay_secs = secs,
            _ => return,
        }
        self.applied = Some((s.volume, s.is_muted, output_device(s).to_owned()));
        self.save_due = Some(Instant::now() + Duration::from_millis(400));
    }

    pub(super) fn update(&mut self, ctx: &egui::Context, player: &PlayerService, state: &mut valor_ui::shell_state::ShellState) {
        self.apply_output(player, &state.settings);
        if let Some(due) = self.save_due {
            if let Some(delay) = due.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(delay);
            } else {
                self.flush(state);
            }
        }
    }

    pub(super) fn flush(&mut self, state: &mut valor_ui::shell_state::ShellState) {
        if self.save_due.take().is_some() {
            state.persist_settings();
        }
    }
}

#[test]
fn series_track_pref_picks_hindi_audio_and_second_english_subtitle() {
    let tracks = vec![
        PlayerTrack { id: 1, kind: "audio".into(), language: Some("hin".into()), title: Some("Hindi".into()), ..Default::default() },
        PlayerTrack { id: 2, kind: "audio".into(), language: Some("eng".into()), title: Some("English".into()), selected: true, ..Default::default() },
        PlayerTrack { id: 10, kind: "sub".into(), language: Some("eng".into()), title: Some("English (Forced)".into()), selected: true, ..Default::default() },
        PlayerTrack { id: 11, kind: "sub".into(), language: Some("eng".into()), title: Some("English".into()), ..Default::default() },
        PlayerTrack { id: 12, kind: "sub".into(), language: Some("eng".into()), title: Some("English".into()), ..Default::default() },
    ];
    let dir = tempfile::tempdir().unwrap();
    let db = valor_core::db::Database::open(dir.path().join("test.db")).unwrap();
    let mut mem = SeriesTrackMemory::default();
    mem.record_command("Our Sticky Love", &tracks, &PlayerCommand::SelectTrack { token: 1, kind: "audio".into(), id: 1 }, &db);
    mem.record_command("Our Sticky Love", &tracks, &PlayerCommand::SelectTrack { token: 1, kind: "sub".into(), id: 12 }, &db);

    let mut reloaded = SeriesTrackMemory::default();
    reloaded.load(&db);
    let pref = reloaded.prefs.get("our sticky love").unwrap();
    assert_eq!(pick_saved_track(&tracks, "audio", pref.audio_lang.as_deref(), pref.audio_title.as_deref(), pref.audio_occurrence), Some(1));
    assert_eq!(pick_saved_track(&tracks, "sub", pref.sub_lang.as_deref(), pref.sub_title.as_deref(), pref.sub_occurrence), Some(12));
}

#[test]
fn sound_roundtrip_preserves_boosted_volume_mute_and_effects() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut settings = Settings::default();
    settings.skin_id = "vlc".into();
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
        SetSpeed { token, speed: 1.5 },
        SetPictureControls { token, enabled: true, lighting: 12, shadows: 0, contrast: 4,
            sharpness: 0, vibrance: 0, hue: 0, deband: true, hdr_boost: 0 },
        SetAudioBoostPreset {
            token,
            preset: "night".into(),
        },
        SetAudioDownmix {
            token,
            mode: "mono".into(),
        },
        SetAudioEffects {
            token,
            effects: valor_core::settings::AudioEffectsSettings {
                preamp_db: -3.5,
                compressor_enabled: true,
                spatializer_enabled: true,
                widener_enabled: true,
                ..Default::default()
            },
        },
    ] {
        sound.remember(preference_change(&command).unwrap(), &ui, &mut settings);
    }
    settings.save_to_path(&path).unwrap();
    let saved = Settings::load_from_path(path).unwrap();
    assert_eq!(saved.playback_speed, 1.5);
    assert_eq!(saved.player_picture.lighting, 12);
    assert!(saved.player_picture.deband);
    assert_eq!(saved.volume, 1.37);
    assert!(saved.is_muted);
    assert_eq!(saved.audio_device, "test-output");
    assert_eq!(saved.player_eq_preset, "Custom");
    assert_eq!(saved.player_eq_bands, [2.; 10]);
    assert_eq!(saved.audio_delay_secs, -0.15);
    assert_eq!(saved.audio_boost_preset, "night");
    assert_eq!(saved.audio_downmix, "mono");
    assert_eq!(saved.player_audio_effects.preamp_db, -3.5);
    assert!(saved.player_audio_effects.compressor_enabled);
    assert!(saved.player_audio_effects.spatializer_enabled);
    assert!(saved.player_audio_effects.widener_enabled);
}

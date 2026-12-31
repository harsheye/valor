use super::{sound::SoundPreferences, Database, PlayerCommand, PlayerService, PlayerUiState};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use valor_core::settings::{AudioEffectsSettings, PictureSettings, Settings, VideoEffectsSettings};
use valor_player::{PlaybackState, PlayerSnapshot};
use valor_ui::skins::vlc::FileView;

// Explicit allowlist. Never serialize Settings, which also contains credentials.
macro_rules! playback_fields {
    ($($name:ident: $ty:ty),+ $(,)?) => {
        #[derive(Clone, PartialEq, Serialize, Deserialize)]
        struct Playback { $($name: $ty),+ }
        impl Playback {
            fn read(s: &Settings) -> Self { Self { $($name: s.$name.clone()),+ } }
            fn apply(&self, s: &mut Settings) { $(s.$name.clone_from(&self.$name);)+ }
        }
    };
}

playback_fields! {
    volume: f64, is_muted: bool, playback_speed: f64,
    player_picture: PictureSettings, player_eq_preset: String, player_eq_bands: [f32;10],
    player_audio_effects: AudioEffectsSettings, player_video_effects: VideoEffectsSettings,
    audio_delay_secs: f64, audio_downmix: String, audio_boost_preset: String,
    subtitle_scale_pct: u8, subtitle_font: String, subtitle_color: String,
    subtitle_backdrop: String, vlc_subtitle_gap: u8, tone_mapping_mode: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Profile {
    playback: Playback,
    view: FileView,
    sub_delay: f64,
    #[serde(default)]
    precise_seek: Option<bool>,
    #[serde(default)]
    input: Option<valor_core::settings::VlcInput>,
    #[serde(default)]
    sub_style: Option<valor_core::settings::VlcSubtitleStyle>,
    #[serde(default)]
    mono_font: Option<String>,
    #[serde(default)]
    layout: Option<valor_core::settings::VideoLayout>,
    hdr: bool,
    strength: u8,
    audio: Option<i64>,
    subtitle: Option<i64>,
    video: Option<i64>,
    deinterlace: Option<bool>,
}

impl Profile {
    fn defaults(s: &Settings) -> Self {
        let mut ui = PlayerUiState::default();
        if s.vlc_framing.list(false).contains(&s.vlc_framing.aspect.as_str()) {
            ui.view_aspect.clone_from(&s.vlc_framing.aspect);
        }
        if s.vlc_framing.list(true).contains(&s.vlc_framing.crop.as_str()) {
            ui.view_crop.clone_from(&s.vlc_framing.crop);
        }
        if s.vlc_video_layout.zoom_mode == 1 { ui.view_panscan = 1.; }
        Self {
            playback: Playback::read(s),
            view: FileView::capture(&ui),
            sub_delay: s.vlc_sub_delay.clamp(-5., 5.),
            precise_seek: None,
            input: None,
            sub_style: None,
            mono_font: None,
            layout: None,
            hdr: s.tone_mapping_mode != "clip",
            strength: ui.hdr_tm_strength,
            audio: None,
            subtitle: None,
            video: None,
            deinterlace: None,
        }
    }

    fn load(db: &Database, key: &str, s: &Settings) -> Self {
        match db.get_kv(key) {
            Ok(Some(raw)) => match serde_json::from_str(&raw) {
                Ok(profile) => return profile,
                Err(error) => {
                    tracing::warn!(%key, cause=?error.classify(), "Invalid playback profile")
                }
            },
            Ok(None) => {}
            Err(error) => tracing::warn!(%key, %error, "Could not load playback profile"),
        }
        Self::defaults(s)
    }
}

pub(super) struct Active {
    key: String,
    path: std::path::PathBuf,
    token: u64,
    profile: Profile,
    due: Option<Instant>,
    applied: bool,
    tracks_applied: bool,
}

fn preferred_track(tracks: &[valor_player::PlayerTrack], kind: &str, saved: Option<i64>, default: Option<i16>) -> Option<i64> {
    let valid = |t: &&valor_player::PlayerTrack| t.kind == kind && !t.external;
    if let Some(id) = saved {
        if (kind == "sub" && id == -1) || tracks.iter().filter(valid).any(|t| t.id == id) {
            return Some(id);
        }
    }
    match default? {
        -1 if kind == "sub" => Some(-1),
        n @ 1..=4096 => tracks.iter().filter(valid).nth(n as usize - 1).map(|t| t.id),
        _ => None,
    }
}

impl Active {
    pub(super) fn flush(&mut self, db: &Database) {
        if self.due.is_none() {
            return;
        }
        let result = serde_json::to_string(&self.profile)
            .map_err(|e| e.to_string())
            .and_then(|raw| db.set_kv(&self.key, &raw).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                self.due = None;
                tracing::debug!(token = self.token, "Saved playback profile");
            }
            Err(error) => {
                tracing::warn!(token=self.token, %error, "Could not save playback profile");
                self.due = Some(Instant::now() + Duration::from_secs(2));
            }
        }
    }

    pub(super) fn begin(
        slot: &mut Option<Self>,
        db: &Database,
        ctx: &eframe::egui::Context,
        snap: &PlayerSnapshot,
        ui: &mut PlayerUiState,
        player: &PlayerService,
        defaults: &Settings,
    ) {
        let Some(path) = snap.path.as_deref() else {
            return;
        };
        let token = snap.token;
        if slot
            .as_ref()
            .is_none_or(|a| a.token != token || a.path != path)
        {
            if let Some(old) = slot {
                old.flush(db);
            }
            let identity = ui
                .bookmark_fingerprint
                .as_deref()
                .filter(|v| !v.is_empty())
                .map(str::as_bytes)
                .unwrap_or_else(|| path.as_os_str().as_encoded_bytes());
            let key = valor_core::network_history::playback_key(identity);
            let profile = Profile::load(db, &key, defaults);
            profile.view.seed(ctx, path);
            *slot = Some(Self {
                key,
                token,
                path: path.to_owned(),
                profile,
                due: None,
                applied: false,
                tracks_applied: false,
            });
            tracing::debug!(token, "Loaded playback profile");
        }
        let active = slot.as_mut().unwrap();
        let p = &active.profile;
        ui.hdr_tm_enabled = p.hdr;
        ui.hdr_tm_strength = p.strength;
        ui.sub_delay_secs = p.sub_delay;
        let pref = &mut ui.vlc_preferences;
        pref.precise_seek = p.precise_seek.unwrap_or(defaults.vlc_precise_seek);
        pref.input = p.input.unwrap_or(defaults.vlc_input).validated();
        pref.sub_style = p.sub_style.unwrap_or(defaults.vlc_sub_style);
        pref.mono_font.clone_from(p.mono_font.as_ref().unwrap_or(&defaults.vlc_mono_font));
        pref.video_layout = p.layout.unwrap_or(defaults.vlc_video_layout);
        if let Some(on) = p.deinterlace {
            pref.video_layout.deinterlace = if on { 1 } else { 2 };
        }
        pref.sub_font.clone_from(&p.playback.subtitle_font);
        pref.sub_color.clone_from(&p.playback.subtitle_color);
        pref.sub_backdrop.clone_from(&p.playback.subtitle_backdrop);
        pref.sub_scale = p.playback.subtitle_scale_pct;
        pref.sub_gap = p.playback.vlc_subtitle_gap;
        ui.vlc_subtitle_gap = pref.sub_gap;
        pref.audio_delay = p.playback.audio_delay_secs;
        pref.audio_downmix.clone_from(&p.playback.audio_downmix);
        pref.eq_preset.clone_from(&p.playback.player_eq_preset);
        pref.eq_bands = p.playback.player_eq_bands;
        pref.tone_mapping.clone_from(&p.playback.tone_mapping_mode);
        if !matches!(snap.state, PlaybackState::Playing | PlaybackState::Paused) {
            return;
        }
        if !active.applied {
            let mut s = defaults.clone();
            p.playback.apply(&mut s);
            s.vlc_sub_style = pref.sub_style;
            s.vlc_mono_font.clone_from(&pref.mono_font);
            s.vlc_video_layout = pref.video_layout;
            let output = defaults.vlc_output.normalized();
            s.volume = output.startup_volume.map_or(s.volume, |v| f64::from(v) / 100.)
                .clamp(0., f64::from(output.max_volume) / 100.);
            s.is_muted |= !output.audio;
            player.set_video_preferences((&s).into());
            SoundPreferences::default().restore(player, ui, &s);
            ui.sub_scale = f64::from(s.subtitle_scale_pct) / 100.;
            ui.sub_color = s.subtitle_color;
            ui.sub_box_bg = s.subtitle_backdrop != "transparent";
            for cmd in [
                PlayerCommand::SetSubDelay {
                    token,
                    secs: p.sub_delay.clamp(-600., 600.),
                },
                PlayerCommand::SetHdrToneMapping {
                    token,
                    enabled: p.hdr,
                    strength: p.strength,
                },
            ] {
                if let Err(error) = player.send(cmd) {
                    tracing::warn!(token,%error,"Playback preference restore failed");
                }
            }
            if let Some(id) = p
                .video
                .filter(|id| output.video && ui.vlc_video_tracks.iter().any(|t| t.id == *id))
                .or_else(|| {
                    if output.video && ui.vlc_video_tracks.len() > 1 {
                        player.preferred_video_track(defaults.vlc_defaults.quality)
                    } else { None }
                })
            {
                if let Err(error) = player.select_video_track(id) {
                    tracing::warn!(token,%error,"Video selection failed");
                }
            }
            active.applied = true;
        }
        if !active.tracks_applied && !snap.tracks.is_empty() {
            for (kind, saved, fallback) in [
                ("audio", p.audio, defaults.vlc_defaults.audio),
                ("sub", p.subtitle, defaults.vlc_defaults.subtitle),
            ] {
                let Some(id) = preferred_track(&snap.tracks, kind, saved, fallback) else { continue };
                let cmd = if kind == "sub" && id == -1 {
                    PlayerCommand::DisableSubtitles { token }
                } else {
                    PlayerCommand::SelectTrack {
                        token,
                        id,
                        kind: kind.into(),
                    }
                };
                if let Err(error) = player.send(cmd) {
                    tracing::warn!(token,%error,"Track restore failed");
                }
            }
            active.tracks_applied = true;
        }
    }

    pub(super) fn observe(
        &mut self,
        ctx: &eframe::egui::Context,
        db: &Database,
        ui: &PlayerUiState,
        global: &Settings,
        action: &mut valor_ui::player_ui::PlayerUiAction,
        changes: &[PlayerCommand],
        tracks: &[PlayerCommand],
        player: &PlayerService,
    ) {
        let p = &mut self.profile;
        let view = FileView::capture(ui);
        let mut changed = p.view != view
            || p.sub_delay != ui.sub_delay_secs
            || p.hdr != ui.hdr_tm_enabled
            || p.strength != ui.hdr_tm_strength;
        p.view = view;
        p.sub_delay = ui.sub_delay_secs;
        p.hdr = ui.hdr_tm_enabled;
        p.strength = ui.hdr_tm_strength;
        if let Some(id) = action.vlc_video {
            p.video = Some(id);
            changed = true;
        }
        if let Some(on) = action.vlc_deinterlace {
            p.deinterlace = Some(on);
            changed = true;
        }
        for cmd in tracks {
            match cmd {
                PlayerCommand::SelectTrack { kind, id, .. } if kind == "audio" => {
                    p.audio = Some(*id)
                }
                PlayerCommand::SelectTrack { kind, id, .. } if kind == "sub" => {
                    p.subtitle = Some(*id)
                }
                PlayerCommand::DisableSubtitles { .. } => p.subtitle = Some(-1),
                _ => continue,
            }
            changed = true;
        }
        if !changes.is_empty() || action.vlc_settings.is_some() {
            let mut local = global.clone();
            p.playback.apply(&mut local);
            if let Some(prefs) = &mut action.vlc_settings {
                if prefs.precise_seek != p.precise_seek.unwrap_or(global.vlc_precise_seek) {
                    p.precise_seek = Some(prefs.precise_seek);
                    changed = true;
                }
                prefs.precise_seek = global.vlc_precise_seek;
                if prefs.input != p.input.unwrap_or(global.vlc_input).validated() {
                    p.input = Some(prefs.input.validated());
                    changed = true;
                }
                prefs.input = global.vlc_input;
                prefs.apply(&mut local);
                let mut previous = p.layout.unwrap_or(global.vlc_video_layout);
                if let Some(on) = p.deinterlace {
                    previous.deinterlace = if on { 1 } else { 2 };
                }
                if prefs.video_layout != previous {
                    p.layout = Some(prefs.video_layout);
                    p.deinterlace = None;
                    changed = true;
                }
                prefs.video_layout = global.vlc_video_layout;
                if prefs.sub_style != p.sub_style.unwrap_or(global.vlc_sub_style) {
                    p.sub_style = Some(prefs.sub_style);
                    changed = true;
                }
                prefs.sub_style = global.vlc_sub_style;
                if &prefs.mono_font != p.mono_font.as_ref().unwrap_or(&global.vlc_mono_font) {
                    p.mono_font = Some(prefs.mono_font.clone());
                    changed = true;
                }
                prefs.mono_font.clone_from(&global.vlc_mono_font);
                player.set_video_preferences((&local).into());
                // Only pass application-wide changes to the global settings handler.
                let mut global_changes = global.clone();
                prefs.apply(&mut global_changes);
                Playback::read(global).apply(&mut global_changes);
                *prefs = valor_ui::skins::vlc::data::Preferences::read(&global_changes);
            }
            for cmd in changes {
                SoundPreferences::default().remember(cmd.clone(), ui, &mut local);
            }
            let next = Playback::read(&local);
            changed |= p.playback != next;
            p.playback = next;
        }
        if changed {
            self.due = Some(Instant::now() + Duration::from_millis(350));
        }
        if self.due.is_some_and(|due| due <= Instant::now()) {
            self.flush(db);
        }
        if let Some(due) = self.due {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
    }
}

#[test]
fn framing_defaults_track_precedence_and_resume() {
    use valor_player::PlayerTrack;
    let tracks = [
        PlayerTrack { kind: "audio".into(), id: 7, ..Default::default() },
        PlayerTrack { kind: "sub".into(), id: 1, external: true, ..Default::default() },
        PlayerTrack { kind: "audio".into(), id: 11, ..Default::default() },
        PlayerTrack { kind: "sub".into(), id: 8, ..Default::default() },
    ];
    assert_eq!(preferred_track(&tracks, "audio", None, Some(2)), Some(11));
    assert_eq!(preferred_track(&tracks, "audio", Some(7), Some(2)), Some(7));
    assert_eq!(preferred_track(&tracks, "sub", Some(1), Some(1)), Some(8));
    assert_eq!(preferred_track(&tracks, "sub", None, Some(-1)), Some(-1));
    assert_eq!(preferred_track(&tracks, "audio", None, Some(-1)), None);
    assert_eq!(preferred_track(&tracks, "audio", None, Some(3)), None);
    let mut defaults = valor_core::settings::PlaybackDefaults::default();
    assert_eq!(defaults.resume(32., || unreachable!()), 32.);
    defaults.resume_mode = 1;
    assert_eq!(defaults.resume(32., || true), 32.);
    assert_eq!(defaults.resume(32., || false), 0.);
    assert_eq!(defaults.resume(0., || unreachable!()), 0.);
    defaults.resume_mode = 2;
    assert_eq!(defaults.resume(32., || unreachable!()), 0.);
}

#[test]
fn playback_profile_survives_reopen_and_isolates_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("profiles.db");
    let mut defaults = Settings::default();
    defaults.opensubtitles_api_key = "private-test-key".into();
    let key =
        valor_core::network_history::playback_key(b"https://example.org/?token=private-test-link");
    assert!(!key.contains("private-test-link"));
    let mut profile = Profile::defaults(&defaults);
    let mut ui = PlayerUiState::default();
    ui.view_zoom = 1.;
    ui.view_crop = "4:3".into();
    profile.view = FileView::capture(&ui);
    profile.playback.playback_speed = 1.5;
    profile.playback.player_audio_effects.playback.pitch = 3.5;
    profile.playback.player_audio_effects.playback.night = true;
    profile.playback.player_eq_bands[2] = 3.;
    profile.playback.is_muted = true;
    profile.audio = Some(3);
    profile.subtitle = Some(-1);
    profile.sub_delay = 0.5;
    profile.precise_seek = Some(false);
    profile.layout = Some(valor_core::settings::VideoLayout { position: 1, zoom_mode: 2, ..Default::default() });
    profile.sub_style = Some(valor_core::settings::VlcSubtitleStyle {
        opacity: 42, osd_shortcuts: false, feedback_half_seconds: 7,
        osd_filename: false, filename_seconds: 9, ..Default::default()
    });
    profile.mono_font = Some("Menlo".into());
    profile.input = Some(valor_core::settings::VlcInput { reverse: true, ..Default::default() });
    {
        let db = Database::open(&file).unwrap();
        let mut active = Active {
            key: key.clone(),
            token: 1,
            path: "one".into(),
            profile: profile.clone(),
            due: Some(Instant::now()),
            applied: true,
            tracks_applied: true,
        };
        active.flush(&db);
        assert!(active.due.is_none());
        assert!(!db
            .get_kv(&key)
            .unwrap()
            .unwrap()
            .contains("private-test-key"));
    }
    let db = Database::open(&file).unwrap();
    assert!(Profile::load(&db, &key, &defaults) == profile);
    let other = valor_core::network_history::playback_key(b"two");
    assert!(Profile::load(&db, &other, &defaults) == Profile::defaults(&defaults));
    db.set_kv(&other, "broken").unwrap();
    assert!(Profile::load(&db, &other, &defaults) == Profile::defaults(&defaults));
}

use libmpv2::Mpv;
use valor_core::settings::AudioEffectsSettings;

pub(super) fn matrix_needed(settings: &AudioEffectsSettings, tracks: &[crate::PlayerTrack]) -> bool {
    let fx = settings.playback.validated();
    if fx.passthrough || fx.dolby_mode == 2 || settings.spatializer_enabled || fx.karaoke {
        return false;
    }
    let Some(track) = tracks.iter().find(|t| t.selected && t.kind == "audio") else { return false };
    if track.channels.as_deref() != Some("2") { return false; }
    if fx.dolby_mode == 1 { return true; }
    let label = track.title.as_deref().unwrap_or("").to_ascii_lowercase();
    ["dolby surround", "pro logic", "prologic", "lt/rt"].iter().any(|s| label.contains(s))
}

pub(super) fn set_matrix(mpv: &Mpv, enabled: bool, token: u64) -> Result<(), String> {
    // Passive Lt/Rt matrix: sum to center and send the difference to a mono rear channel.
    let filters = if enabled {
        vec!["pan=4.0|FL=0.707*FL|FR=0.707*FR|FC=0.5*FL+0.5*FR|BC=0.5*FL-0.5*FR".into()]
    } else { Vec::new() };
    tracing::debug!(token, enabled, "Updating stereo matrix decoder");
    replace(mpv, "@valor-matrix", filters, token)
}

fn eq_parts(settings: &AudioEffectsSettings, bands: [f32; 10]) -> Vec<String> {
    let fx = settings.playback;
    let mut parts = crate::audio_graph::equalizer_filters_with_preamp(settings.preamp_db, [0.; 10]);
    if fx.equalizer {
        let passes = if fx.two_pass { 2 } else { 1 };
        // Split the gain between cascaded filters instead of doubling the boost.
        let half = bands.map(|db| db.clamp(-12., 12.) / passes as f32);
        for _ in 0..passes {
            parts.extend(crate::audio_graph::equalizer_filters(half));
        }
    }
    parts
}

fn filters(settings: &AudioEffectsSettings) -> Vec<String> {
    let fx = settings.playback.validated();
    let mut parts = Vec::new();
    if fx.pitch.abs() > 0.001 {
        let rate = (48000. * 2f64.powf(f64::from(fx.pitch) / 12.)).round();
        parts.push(format!("aresample=48000,asetrate={rate:.0},aresample=48000,atempo={:.8}", 48000. / rate));
    }
    if fx.karaoke {
        parts.push("aformat=channel_layouts=stereo,pan=stereo|c0=0.5*c0-0.5*c1|c1=0.5*c1-0.5*c0".into());
    }
    if fx.chorus {
        parts.push("chorus=0.6:0.7:45:0.35:0.4:2".into());
    }
    let mut base = settings.clone();
    if fx.surround && base.spatializer_enabled {
        base.spatializer_enabled = false;
        parts.push("aformat=channel_layouts=stereo,surround=chl_in=stereo:chl_out=5.1".into());
    }
    parts.extend(crate::audio_graph::audio_effects_filters(&base));
    if fx.normalize {
        let rms = 10f32.powf(fx.target_db / 20.);
        parts.push(format!("dynaudnorm=f=100:g=5:p=0.95:r={rms:.6}"));
    }
    if fx.night {
        parts.push("acompressor=threshold=0.063:ratio=5:attack=10:release=250:makeup=1.6".into());
    }
    parts
}

fn replace(mpv: &Mpv, label: &str, parts: Vec<String>, token: u64) -> Result<(), String> {
    // A missing filter is expected on the first restore.
    let _ = mpv.command("af", &["remove", label]);
    if parts.is_empty() { return Ok(()); }
    let chain = format!("{label}:lavfi=[{}]", parts.join(","));
    mpv.command("af", &["add", &chain]).map_err(|error| {
        tracing::warn!(token, label, %error, "Could not apply playback filters");
        format!("Audio filter {label}: {error}")
    })
}

pub(super) fn apply_eq(mpv: &Mpv, settings: &AudioEffectsSettings, bands: [f32; 10], token: u64) -> Result<(), String> {
    replace(mpv, "@eq", eq_parts(settings, bands), token)
}

pub(super) fn apply(mpv: &Mpv, settings: &AudioEffectsSettings, bands: [f32; 10], token: u64) -> Result<(), String> {
    let fx = settings.playback.validated();
    let mode = ["no", "track", "album"][usize::from(fx.replay_gain)];
    let size = [16_i64, 32, 8][usize::from(fx.resampling)];
    macro_rules! set {
        ($key:literal, $value:expr) => {
            mpv.set_property($key, $value).map_err(|error| {
                tracing::warn!(token, property = $key, %error, "Audio property rejected");
                format!("{}: {error}", $key)
            })?
        };
    }
    set!("replaygain", mode);
    set!("replaygain-preamp", f64::from(fx.replay_preamp));
    set!("audio-resample-filter-size", size);
    set!("audio-spdif", if fx.passthrough { "ac3,dts,eac3" } else { "" });
    apply_eq(mpv, settings, bands, token)?;
    replace(mpv, "@fx", filters(settings), token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vlc_matrix_track_selection_and_reset() {
        let mut settings = AudioEffectsSettings::default();
        let mut tracks = [crate::PlayerTrack {
            selected: true, kind: "audio".into(), channels: Some("2".into()),
            title: Some("English (Lt/Rt)".into()), ..Default::default()
        }];
        assert!(matrix_needed(&settings, &tracks));
        settings.playback.dolby_mode = 2;
        assert!(!matrix_needed(&settings, &tracks));
        tracks[0].title = None;
        settings.playback.dolby_mode = 0;
        assert!(!matrix_needed(&settings, &tracks));
        settings.playback.dolby_mode = 1;
        assert!(matrix_needed(&settings, &tracks));
        settings.playback.passthrough = true;
        assert!(!matrix_needed(&settings, &tracks));
        settings.playback.passthrough = false;
        tracks[0].channels = Some("6".into());
        assert!(!matrix_needed(&settings, &tracks));
        let mpv = super::super::PlayerService::create_mpv().unwrap();
        set_matrix(&mpv, true, 1).unwrap();
        set_matrix(&mpv, false, 1).unwrap();
    }

    #[test]
    fn rust_audio_eq_preserves_gain() {
        let mut settings = AudioEffectsSettings::default();
        settings.playback.two_pass = true;
        let mut bands = [0.; 10];
        bands[2] = 8.;
        let parts = eq_parts(&settings, bands);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|p| p.ends_with("g=4.0")));
        settings.playback.equalizer = false;
        assert!(eq_parts(&settings, bands).is_empty());
    }

    #[test]
    fn rust_audio_pitch_preserves_duration() {
        use std::process::Command;
        let mut settings = AudioEffectsSettings::default();
        settings.playback.pitch = 12.;
        let graph = filters(&settings).join(",");
        let output = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=2",
                "-af", &graph, "-ar", "48000", "-ac", "1", "-f", "f32le", "pipe:1"])
            .output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let samples: Vec<_> = output.stdout.chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
        assert!((93000..99000).contains(&samples.len()));
        let hz = samples[24000..72000].windows(2).filter(|p| p[0] <= 0. && p[1] > 0.).count();
        assert!((875..=885).contains(&hz), "{hz}");
    }

    #[test]
    fn rust_audio_mpv_roundtrip() {
        let mpv = super::super::PlayerService::create_mpv().unwrap();
        let mut settings = AudioEffectsSettings::default();
        let fx = &mut settings.playback;
        fx.replay_gain = 2;
        fx.replay_preamp = -3.;
        fx.resampling = 1;
        fx.night = true;
        fx.pitch = 2.;
        fx.normalize = true;
        fx.karaoke = true;
        fx.chorus = true;
        apply(&mpv, &settings, [0.; 10], 1).unwrap();
        assert_eq!(mpv.get_property::<String>("replaygain").unwrap(), "album");
        assert_eq!(mpv.get_property::<f64>("replaygain-preamp").unwrap(), -3.);
        assert_eq!(mpv.get_property::<i64>("audio-resample-filter-size").unwrap(), 32);
        apply(&mpv, &AudioEffectsSettings::default(), [0.; 10], 1).unwrap();
        assert_eq!(mpv.get_property::<String>("replaygain").unwrap(), "no");
    }
}

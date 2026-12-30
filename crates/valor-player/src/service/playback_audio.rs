use libmpv2::Mpv;
use valor_core::settings::AudioEffectsSettings;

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

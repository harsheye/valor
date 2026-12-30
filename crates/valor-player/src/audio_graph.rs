use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use valor_core::settings::{AudioEffectsSettings, VideoEffectsSettings};

/// Shared ten-band graphic EQ for video playback and the audio transport.
pub fn equalizer_filters(bands_db: [f32; 10]) -> Vec<String> {
    [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000]
        .into_iter()
        .zip(bands_db)
        .filter(|(_, gain)| gain.abs() > 0.1)
        .map(|(hz, gain)| format!("equalizer=f={hz}:t=q:w=1.4:g={:.1}", gain.clamp(-12., 12.)))
        .collect()
}

/// Ten-band graphic EQ with an optional preamp gain stage.
pub fn equalizer_filters_with_preamp(preamp_db: f32, bands_db: [f32; 10]) -> Vec<String> {
    let mut parts = Vec::new();
    if preamp_db.abs() > 0.1 {
        parts.push(format!("volume={:.1}dB", preamp_db.clamp(-12., 12.)));
    }
    parts.extend(equalizer_filters(bands_db));
    parts
}

/// FFmpeg audio effect filters for Compressor, Spatializer, and Stereo Widener.
pub fn audio_effects_filters(fx: &AudioEffectsSettings) -> Vec<String> {
    let mut parts = Vec::new();
    if fx.compressor_enabled {
        let detection = if fx.compressor_rms { 1 } else { 0 };
        let threshold_lin = 10_f32
            .powf(fx.compressor_threshold_db.clamp(-60., 0.) / 20.)
            .clamp(0.00098, 1.0);
        let makeup_lin = 10_f32
            .powf(fx.compressor_makeup_db.clamp(0., 24.) / 20.)
            .clamp(1.0, 64.0);
        parts.push(format!(
            "acompressor=detection={detection}:attack={:.2}:release={:.2}:threshold={threshold_lin:.5}:ratio={:.2}:knee={:.2}:makeup={makeup_lin:.3}",
            fx.compressor_attack_ms.clamp(0.5, 500.),
            fx.compressor_release_ms.clamp(10., 2000.),
            fx.compressor_ratio.clamp(1., 20.),
            fx.compressor_knee_db.clamp(1., 8.),
        ));
    }
    if fx.spatializer_enabled {
        let size = fx.spatializer_size.clamp(0., 1.);
        let d1 = 15. + size * 45.;
        let d2 = d1 * 1.9;
        let damp = fx.spatializer_damp.clamp(0., 1.);
        let wet = fx.spatializer_wet.clamp(0.05, 1.);
        let dec1 = (wet * 0.65 * (1. - damp * 0.45)).clamp(0.05, 0.9);
        let dec2 = (dec1 * 0.6).clamp(0.05, 0.85);
        parts.push(format!(
            "aecho={:.2}:{:.2}:{d1:.0}|{d2:.0}:{dec1:.2}|{dec2:.2}",
            fx.spatializer_dry.clamp(0.1, 1.0),
            (0.45 + wet * 0.5).clamp(0.1, 1.0),
        ));
        parts.push(format!(
            "crossfeed=range={:.2}:strength=0.25",
            fx.spatializer_width.clamp(0., 1.),
        ));
    }
    if fx.widener_enabled {
        parts.push(format!(
            "stereowiden=delay={:.1}:feedback={:.2}:crossfeed={:.2}:drymix={:.2}",
            fx.widener_delay_ms.clamp(1., 100.),
            fx.widener_feedback.clamp(0., 0.9),
            fx.widener_crossfeed.clamp(0., 0.8),
            fx.widener_drymix.clamp(0., 1.),
        ));
    }
    parts
}

/// FFmpeg video effect filters for pixel edge crop and color/film filters.
pub fn video_effects_filters(fx: &VideoEffectsSettings) -> Vec<String> {
    let mut parts = Vec::new();
    let (ct, cb, cl, cr) = (
        fx.crop_top.clamp(0, 500),
        fx.crop_bottom.clamp(0, 500),
        fx.crop_left.clamp(0, 500),
        fx.crop_right.clamp(0, 500),
    );
    if ct > 0 || cb > 0 || cl > 0 || cr > 0 {
        parts.push(format!(
            "crop=w='max(16,iw-{})':h='max(16,ih-{})':x='min({cl},max(0,iw-16))':y='min({ct},max(0,ih-16))'",
            cl + cr,
            ct + cb
        ));
    }
    if fx.negate_colors {
        parts.push("negate".to_string());
    }
    if fx.posterize {
        parts.push("lutrgb=r='floor(val/42)*42':g='floor(val/42)*42':b='floor(val/42)*42'".to_string());
    }
    if fx.cartoon {
        parts.push("edgedetect=mode=colormix:high=0.1".to_string());
    }
    let sepia = fx.sepia_intensity.clamp(0.0, 1.0);
    if sepia > 0.01 {
        let inv = 1.0 - sepia;
        let rr = inv + sepia * 0.393;
        let rg = sepia * 0.769;
        let rb = sepia * 0.189;
        let gr = sepia * 0.349;
        let gg = inv + sepia * 0.686;
        let gb = sepia * 0.168;
        let br = sepia * 0.272;
        let bg = sepia * 0.534;
        let bb = inv + sepia * 0.131;
        parts.push(format!(
            "colorchannelmixer={rr:.3}:{rg:.3}:{rb:.3}:0:{gr:.3}:{gg:.3}:{gb:.3}:0:{br:.3}:{bg:.3}:{bb:.3}"
        ));
    }
    if fx.color_extract {
        let [r, g, b] = fx.color_extract_rgb;
        let max_c = (r.max(g).max(b) as f32).max(1.0);
        let thr = fx.color_threshold.clamp(0.05, 1.0);
        let wr = r as f32 / max_c;
        let wg = g as f32 / max_c;
        let wb = b as f32 / max_c;
        let base_r = 0.299 * (1.0 - thr * 0.5);
        let base_g = 0.587 * (1.0 - thr * 0.5);
        let base_b = 0.114 * (1.0 - thr * 0.5);
        let er = (wr * thr).clamp(0.0, 1.0);
        let eg = (wg * thr).clamp(0.0, 1.0);
        let eb = (wb * thr).clamp(0.0, 1.0);
        parts.push(format!(
            "colorchannelmixer=rr={:.3}:rg={:.3}:rb={:.3}:gr={:.3}:gg={:.3}:gb={:.3}:br={:.3}:bg={:.3}:bb={:.3}",
            (base_r + er).clamp(0.0, 2.0),
            (base_g * (1.0 - wr * 0.6)).clamp(0.0, 2.0),
            (base_b * (1.0 - wr * 0.6)).clamp(0.0, 2.0),
            (base_r * (1.0 - wg * 0.6)).clamp(0.0, 2.0),
            (base_g + eg).clamp(0.0, 2.0),
            (base_b * (1.0 - wg * 0.6)).clamp(0.0, 2.0),
            (base_r * (1.0 - wb * 0.6)).clamp(0.0, 2.0),
            (base_g * (1.0 - wb * 0.6)).clamp(0.0, 2.0),
            (base_b + eb).clamp(0.0, 2.0),
        ));
    }
    if fx.film_grain > 0.5 {
        let g = fx.film_grain.clamp(0.0, 60.0);
        parts.push(format!("noise=alls={g:.1}:allf=t+u"));
    }
    parts
}

/// Extract a normalized `0.0..=1.0` peak envelope from a local media file using `ffmpeg`.
/// Intended to run on a background thread.
pub fn extract_waveform_peaks(path: &Path, bins: usize) -> Option<Vec<f32>> {
    if bins == 0 || !path.is_file() {
        return None;
    }
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "2000", "-f", "s16le", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;

    let mut stdout = child.stdout.take()?;
    const MAX_BYTES: usize = 16 * 1024 * 1024;
    let mut buf = Vec::with_capacity(256 * 1024);
    let mut chunk = [0u8; 32 * 1024];
    while buf.len() < MAX_BYTES {
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_BYTES - buf.len());
                buf.extend_from_slice(&chunk[..take]);
            }
            Err(_) => break,
        }
    }
    drop(stdout);
    let _ = child.kill();
    let _ = child.wait();

    let sample_count = buf.len() / 2;
    if sample_count < bins {
        return None;
    }
    let mut peaks = vec![0.0_f32; bins];
    let mut max_peak = 0.0_f32;
    for (i, peak) in peaks.iter_mut().enumerate() {
        let start = i * sample_count / bins;
        let end = ((i + 1) * sample_count / bins).max(start + 1).min(sample_count);
        let mut p = 0_i32;
        for s in start..end {
            let v = i16::from_le_bytes([buf[s * 2], buf[s * 2 + 1]]) as i32;
            p = p.max(v.abs());
        }
        let f = p as f32 / 32768.0;
        *peak = f;
        max_peak = max_peak.max(f);
    }
    if max_peak <= 0.001 {
        return None;
    }
    for p in &mut peaks {
        *p = (*p / max_peak).clamp(0.0, 1.0);
    }
    Some(peaks)
}

/// Locate a sidecar `.srt` or `.vtt` subtitle file matching `video_path`.
pub fn find_sidecar_subtitle(video_path: &Path) -> Option<std::path::PathBuf> {
    let parent = video_path.parent()?;
    let stem = video_path.file_stem()?.to_str()?;
    let stem_lower = stem.to_ascii_lowercase();
    for ext in ["srt", "vtt"] {
        let exact = parent.join(format!("{stem}.{ext}"));
        if exact.is_file() {
            return Some(exact);
        }
    }
    let entries = std::fs::read_dir(parent).ok()?;
    let mut best: Option<std::path::PathBuf> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("srt") | Some("vtt")) {
            continue;
        }
        if let Some(sub_stem) = p.file_stem().and_then(|s| s.to_str()) {
            let sub_lower = sub_stem.to_ascii_lowercase();
            if sub_lower == stem_lower || sub_lower.starts_with(&format!("{stem_lower}.")) {
                best = Some(p);
                if sub_lower == stem_lower {
                    break;
                }
            }
        }
    }
    best
}

fn parse_timestamp_secs(s: &str) -> Option<f64> {
    let trimmed = s.trim().split_whitespace().next()?;
    let normalized = trimmed.replace(',', ".");
    let parts: Vec<&str> = normalized.split(':').collect();
    match parts.as_slice() {
        [h, m, sec] => {
            let h: f64 = h.parse().ok()?;
            let m: f64 = m.parse().ok()?;
            let sec: f64 = sec.parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        [m, sec] => {
            let m: f64 = m.parse().ok()?;
            let sec: f64 = sec.parse().ok()?;
            Some(m * 60.0 + sec)
        }
        _ => None,
    }
}

/// Parse subtitle cue intervals `(start_secs, end_secs)` from an `.srt` or `.vtt` file,
/// merging adjacent cues separated by less than 0.4 seconds.
pub fn parse_subtitle_cues(path: &Path) -> Vec<(f64, f64)> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_subtitle_cues_str(&raw)
}

/// Extract embedded text subtitle cues (stream 0) from a local video file using `ffmpeg`.
/// Returns an empty list for image-based subtitles or files without subtitles.
pub fn extract_embedded_subtitle_cues(path: &Path) -> Vec<(f64, f64)> {
    if !path.is_file() {
        return Vec::new();
    }
    let Ok(mut child) = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:s:0?", "-f", "srt", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Vec::new();
    };
    const MAX_BYTES: usize = 4 * 1024 * 1024;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    while buf.len() < MAX_BYTES {
        match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_BYTES - buf.len());
                buf.extend_from_slice(&chunk[..take]);
            }
            Err(_) => break,
        }
    }
    drop(stdout);
    let _ = child.kill();
    let _ = child.wait();
    if buf.is_empty() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    parse_subtitle_cues_str(&text)
}

pub fn parse_subtitle_cues_str(raw: &str) -> Vec<(f64, f64)> {
    let mut cues: Vec<(f64, f64)> = Vec::new();
    for line in raw.lines() {
        let Some((lhs, rhs)) = line.split_once("-->") else {
            continue;
        };
        let (Some(start), Some(end)) = (parse_timestamp_secs(lhs), parse_timestamp_secs(rhs)) else {
            continue;
        };
        if end <= start || !start.is_finite() || !end.is_finite() {
            continue;
        }
        if let Some(last) = cues.last_mut() {
            if start <= last.1 + 0.4 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        cues.push((start, end));
    }
    cues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamp_and_effects_filters_generate_expected_lavfi_chains() {
        let mut bands = [0.; 10];
        bands[0] = 3.5;
        let eq = equalizer_filters_with_preamp(-4.0, bands);
        assert_eq!(eq[0], "volume=-4.0dB");
        assert_eq!(eq[1], "equalizer=f=32:t=q:w=1.4:g=3.5");

        let mut fx = AudioEffectsSettings::default();
        assert!(audio_effects_filters(&fx).is_empty());

        fx.compressor_enabled = true;
        fx.spatializer_enabled = true;
        fx.widener_enabled = true;
        let chains = audio_effects_filters(&fx);
        assert_eq!(chains.len(), 4);
        assert!(chains[0].starts_with("acompressor="));
        assert!(chains[1].starts_with("aecho="));
        assert!(chains[2].starts_with("crossfeed="));
        assert!(chains[3].starts_with("stereowiden="));
    }

    #[test]
    fn video_effects_filters_generate_expected_lavfi_chains() {
        let mut fx = VideoEffectsSettings::default();
        assert!(video_effects_filters(&fx).is_empty());

        fx.crop_top = 12;
        fx.crop_bottom = 8;
        fx.negate_colors = true;
        fx.posterize = true;
        fx.cartoon = true;
        fx.sepia_intensity = 0.6;
        fx.color_extract = true;
        fx.color_extract_rgb = [255, 64, 0];
        fx.film_grain = 14.0;
        let chains = video_effects_filters(&fx);
        assert!(chains.iter().any(|c| c.starts_with("crop=")));
        assert!(chains.iter().any(|c| c == "negate"));
        assert!(chains.iter().any(|c| c.starts_with("lutrgb=")));
        assert!(chains.iter().any(|c| c.starts_with("edgedetect=")));
        assert!(chains.iter().any(|c| c.starts_with("colorchannelmixer=")));
        assert!(chains.iter().any(|c| c.starts_with("noise=")));
    }

    #[test]
    fn parse_subtitle_cues_merges_close_intervals() {
        let srt = "1\n00:00:01,000 --> 00:00:03,000\nHello\n\n2\n00:00:03,200 --> 00:00:05,000\nWorld\n\n3\n00:00:10.500 --> 00:00:12.000 align:start\nLater\n";
        let cues = parse_subtitle_cues_str(srt);
        assert_eq!(cues.len(), 2);
        assert!((cues[0].0 - 1.0).abs() < 1e-6);
        assert!((cues[0].1 - 5.0).abs() < 1e-6);
        assert!((cues[1].0 - 10.5).abs() < 1e-6);
        assert!((cues[1].1 - 12.0).abs() < 1e-6);
    }
}

pub fn boost_chain(tier: u8) -> Option<(f64, String)> {
    match tier {
        100 => None,
        150 => Some((
            3.0,
            "lavfi=[volume=3.0],lavfi=[alimiter=limit=0.891:attack=5:release=50:level=disabled]"
                .to_owned(),
        )),
        200 => Some((
            4.0,
            "lavfi=[volume=4.0],lavfi=[alimiter=limit=0.891:attack=5:release=50:level=disabled]"
                .to_owned(),
        )),
        _ => None,
    }
}

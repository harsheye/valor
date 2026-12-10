
use crate::{
    probe::{find_binary, SourceProbe},
    CastProtocol, CastRouteMode,
};
use parking_lot::Mutex;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
};
use valor_core::settings::CastPreferences;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AvailableEncoders {
    pub nvenc: bool,
    pub qsv: bool,
    pub amf: bool,
    pub mf: bool,
    pub x264: bool,
}

static ENCODER_CACHE: OnceLock<AvailableEncoders> = OnceLock::new();

pub fn probe_available_encoders() -> AvailableEncoders {
    ENCODER_CACHE
        .get_or_init(|| {
            let Some(ffmpeg) = find_binary("ffmpeg") else {
                return AvailableEncoders {
                    nvenc: false,
                    qsv: false,
                    amf: false,
                    mf: false,
                    x264: false,
                };
            };
            let mut cmd = Command::new(ffmpeg);
            cmd.args(["-hide_banner", "-encoders"]);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let txt = cmd
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase())
                .unwrap_or_default();
            AvailableEncoders {
                nvenc: txt.contains("h264_nvenc"),
                qsv: txt.contains("h264_qsv"),
                amf: txt.contains("h264_amf"),
                mf: txt.contains("h264_mf"),
                x264: txt.contains("libx264"),
            }
        })
        .clone()
}

pub fn select_video_encoder(
    prefs: &CastPreferences,
    avail: &AvailableEncoders,
) -> (&'static str, &'static str) {
    if prefs.force_software_encode || prefs.preferred_encoder.eq_ignore_ascii_case("software") {
        if avail.x264 {
            return ("libx264", "Software (x264)");
        }
    }
    match prefs.preferred_encoder.to_ascii_lowercase().as_str() {
        "nvenc" if avail.nvenc => return ("h264_nvenc", "NVIDIA (NVENC)"),
        "qsv" if avail.qsv => return ("h264_qsv", "Intel (QSV)"),
        "amf" if avail.amf => return ("h264_amf", "AMD (AMF)"),
        "mf" if avail.mf => return ("h264_mf", "Windows (Media Foundation)"),
        _ => {}
    }
    if avail.nvenc {
        ("h264_nvenc", "NVIDIA (NVENC)")
    } else if avail.qsv {
        ("h264_qsv", "Intel (QSV)")
    } else if avail.amf {
        ("h264_amf", "AMD (AMF)")
    } else if avail.mf {
        ("h264_mf", "Windows (Media Foundation)")
    } else {
        ("libx264", "Software (x264)")
    }
}

#[derive(Debug, Clone)]
pub struct CastPlan {
    pub mode: CastRouteMode,
    pub ffmpeg_encoder: &'static str,
    pub encoder_label: String,
    pub reason: String,
    pub selected_audio_idx: usize,
    pub selected_subtitle_idx: Option<usize>,
    pub burn_subtitles: bool,
    pub burn_subtitle_background: bool,
    pub external_sub_path: Option<PathBuf>,
    pub scale_height: Option<u32>,
    pub max_bitrate_mbps: u32,
    pub force_sdr: bool,
    pub force_stereo: bool,
    pub normalize_loudness: bool,
}

pub fn plan_cast_route(
    probe: &SourceProbe,
    protocol: CastProtocol,
    selected_audio: usize,
    selected_subtitle: Option<usize>,
    prefs: &CastPreferences,
    avail: &AvailableEncoders,
) -> CastPlan {
    let has_ffmpeg = find_binary("ffmpeg").is_some();
    let v_codec = probe
        .video
        .as_ref()
        .map(|v| v.codec.as_str())
        .unwrap_or("h264");
    let v_height = probe.video.as_ref().map(|v| v.height).unwrap_or(0);
    let is_hdr = probe.video.as_ref().map(|v| v.is_hdr).unwrap_or(false);
    let container = probe.container.as_str();

    let selected_sub_info = selected_subtitle.and_then(|idx| probe.subtitle_tracks.get(idx));
    let sub_is_image = selected_sub_info.is_some_and(|s| s.is_image);
    let external_sub_path = selected_sub_info.and_then(|s| s.external_path.clone());
    let burn_subtitles =
        selected_sub_info.is_some() && (prefs.always_burn_subtitles || sub_is_image);

    let scale_height = if prefs.max_height > 0 && v_height > prefs.max_height {
        Some(prefs.max_height)
    } else {
        None
    };
    let exceeds_bitrate = prefs.max_bitrate_mbps > 0
        && probe.total_bitrate_bps > (prefs.max_bitrate_mbps as u64) * 1_000_000;
    let needs_tonemap = prefs.force_sdr && is_hdr;

    let video_codec_native = match protocol {
        CastProtocol::Dlna | CastProtocol::Roku => matches!(v_codec, "h264" | "hevc" | "vp9"),
        CastProtocol::Chromecast | CastProtocol::AirPlay => matches!(v_codec, "h264" | "hevc"),
        CastProtocol::WebReceiver => matches!(v_codec, "h264"),
    };
    let container_native = match protocol {
        CastProtocol::Dlna | CastProtocol::Roku => {
            matches!(container, "mp4" | "m4v" | "mov" | "mkv")
        }
        CastProtocol::Chromecast | CastProtocol::WebReceiver => {
            matches!(container, "mp4" | "m4v" | "mov" | "webm")
        }
        CastProtocol::AirPlay => matches!(container, "mp4" | "m4v" | "mov"),
    };

    let audio_codec = probe
        .audio_tracks
        .get(selected_audio)
        .map(|a| a.codec.as_str())
        .unwrap_or("aac");
    let audio_native = matches!(audio_codec, "aac" | "mp3" | "ac3" | "eac3");
    let multi_audio_dlna_needs_hls =
        protocol == CastProtocol::Dlna && probe.audio_tracks.len() > 1 && selected_audio > 0;
    let audio_needs_transcode =
        !audio_native || prefs.force_stereo || prefs.normalize_loudness || multi_audio_dlna_needs_hls;

    let needs_video_transcode =
        !video_codec_native || scale_height.is_some() || exceeds_bitrate || needs_tonemap || burn_subtitles;

    let (ffmpeg_encoder, enc_name) = select_video_encoder(prefs, avail);

    if !needs_video_transcode && !audio_needs_transcode && container_native {
        return CastPlan {
            mode: CastRouteMode::DirectPlay,
            ffmpeg_encoder,
            encoder_label: "Direct Play".into(),
            reason: format!("{container} native direct play"),
            selected_audio_idx: selected_audio,
            selected_subtitle_idx: selected_subtitle,
            burn_subtitles: false,
            burn_subtitle_background: false,
            external_sub_path,
            scale_height: None,
            max_bitrate_mbps: prefs.max_bitrate_mbps,
            force_sdr: false,
            force_stereo: false,
            normalize_loudness: false,
        };
    }

    if !has_ffmpeg {
        return CastPlan {
            mode: CastRouteMode::DirectPlay,
            ffmpeg_encoder,
            encoder_label: "Direct Play (FFmpeg not found)".into(),
            reason: "FFmpeg binary unavailable; falling back to direct stream".into(),
            selected_audio_idx: selected_audio,
            selected_subtitle_idx: selected_subtitle,
            burn_subtitles: false,
            burn_subtitle_background: false,
            external_sub_path,
            scale_height: None,
            max_bitrate_mbps: prefs.max_bitrate_mbps,
            force_sdr: false,
            force_stereo: false,
            normalize_loudness: false,
        };
    }

    if !needs_video_transcode && video_codec_native {
        let mut reasons = Vec::new();
        if !container_native {
            reasons.push(format!("{container} -> HLS"));
        }
        if multi_audio_dlna_needs_hls {
            reasons.push("DLNA multi-audio selection".into());
        }
        if !audio_native || prefs.force_stereo || prefs.normalize_loudness {
            reasons.push("audio transcode -> AAC".into());
        }
        return CastPlan {
            mode: CastRouteMode::RemuxAudio,
            ffmpeg_encoder: "copy",
            encoder_label: "Stream Copy + AAC".into(),
            reason: reasons.join(" · "),
            selected_audio_idx: selected_audio,
            selected_subtitle_idx: selected_subtitle,
            burn_subtitles: false,
            burn_subtitle_background: false,
            external_sub_path,
            scale_height: None,
            max_bitrate_mbps: prefs.max_bitrate_mbps,
            force_sdr: false,
            force_stereo: prefs.force_stereo,
            normalize_loudness: prefs.normalize_loudness,
        };
    }

    let mut reasons = Vec::new();
    if !video_codec_native {
        reasons.push(format!("{v_codec} -> H.264"));
    }
    if let Some(h) = scale_height {
        reasons.push(format!("cap <= {h}p"));
    }
    if exceeds_bitrate {
        reasons.push(format!("cap <= {} Mbps", prefs.max_bitrate_mbps));
    }
    if needs_tonemap {
        reasons.push("HDR -> SDR".into());
    }
    if burn_subtitles {
        reasons.push(if sub_is_image {
            "burn image subtitle".into()
        } else {
            "burn subtitle".into()
        });
    }

    CastPlan {
        mode: CastRouteMode::HlsTranscode,
        ffmpeg_encoder,
        encoder_label: enc_name.to_string(),
        reason: reasons.join(" · "),
        selected_audio_idx: selected_audio,
        selected_subtitle_idx: selected_subtitle,
        burn_subtitles,
        burn_subtitle_background: prefs.burned_subtitle_background,
        external_sub_path,
        scale_height,
        max_bitrate_mbps: prefs.max_bitrate_mbps,
        force_sdr: needs_tonemap,
        force_stereo: prefs.force_stereo,
        normalize_loudness: prefs.normalize_loudness,
    }
}

pub fn build_ffmpeg_hls_args(
    input_path: &Path,
    output_dir: &Path,
    start_secs: f64,
    plan: &CastPlan,
) -> Vec<String> {
    let mut args = vec!["-hide_banner".to_string(), "-y".to_string()];
    if start_secs > 1.0 {
        args.push("-ss".into());
        args.push(format!("{start_secs:.3}"));
    }
    if plan.mode == CastRouteMode::HlsTranscode && plan.ffmpeg_encoder != "libx264" {
        args.push("-hwaccel".into());
        args.push("auto".into());
    }
    args.push("-i".into());
    args.push(input_path.to_string_lossy().to_string());

    args.push("-map".into());
    args.push("0:v:0?".into());
    args.push("-map".into());
    args.push(format!("0:a:{}?", plan.selected_audio_idx));

    if plan.mode == CastRouteMode::RemuxAudio {
        args.push("-c:v".into());
        args.push("copy".into());
    } else {
        args.push("-c:v".into());
        args.push(plan.ffmpeg_encoder.to_string());
        if plan.ffmpeg_encoder == "libx264" {
            args.push("-preset".into());
            args.push("veryfast".into());
            args.push("-tune".into());
            args.push("zerolatency".into());
        }
        args.push("-pix_fmt".into());
        args.push("yuv420p".into());
        args.push("-g".into());
        args.push("48".into());
        if plan.max_bitrate_mbps > 0 {
            let mbps = format!("{}M", plan.max_bitrate_mbps);
            let buf = format!("{}M", plan.max_bitrate_mbps * 2);
            args.push("-b:v".into());
            args.push(mbps.clone());
            args.push("-maxrate".into());
            args.push(mbps);
            args.push("-bufsize".into());
            args.push(buf);
        }

        let mut vf_parts: Vec<String> = Vec::new();
        if let Some(h) = plan.scale_height {
            vf_parts.push(format!("scale=-2:'min(ih,{h})'"));
        }
        if plan.force_sdr {
            vf_parts.push(
                "zscale=t=linear:npl=100,format=gbrpf32le,tonemap=tonemap=bt2390:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p".into(),
            );
        }
        if plan.burn_subtitles {
            if let Some(ref ext) = plan.external_sub_path {
                let escaped = escape_ffmpeg_filter_path(ext);
                let style = if plan.burn_subtitle_background {
                    ":force_style='BackColour=&H80000000,BorderStyle=4,Outline=0'"
                } else {
                    ""
                };
                vf_parts.push(format!("subtitles='{escaped}'{style}"));
            } else if let Some(sub_idx) = plan.selected_subtitle_idx {
                let escaped = escape_ffmpeg_filter_path(input_path);
                let style = if plan.burn_subtitle_background {
                    ":force_style='BackColour=&H80000000,BorderStyle=4,Outline=0'"
                } else {
                    ""
                };
                vf_parts.push(format!("subtitles='{escaped}':si={sub_idx}{style}"));
            }
        }
        if !vf_parts.is_empty() {
            args.push("-vf".into());
            args.push(vf_parts.join(","));
        }
    }

    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push("192k".into());
    if plan.force_stereo {
        args.push("-ac".into());
        args.push("2".into());
    }
    if plan.normalize_loudness {
        args.push("-af".into());
        args.push("loudnorm".into());
    }

    let playlist_path = output_dir.join("master.m3u8");
    let seg_pattern = output_dir.join("seg_%05d.ts");
    args.extend([
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        "4".into(),
        "-hls_playlist_type".into(),
        "event".into(),
        "-hls_list_size".into(),
        "0".into(),
        "-hls_flags".into(),
        "independent_segments".into(),
        "-hls_segment_filename".into(),
        seg_pattern.to_string_lossy().to_string(),
        "-progress".into(),
        "pipe:1".into(),
        playlist_path.to_string_lossy().to_string(),
    ]);
    args
}

fn escape_ffmpeg_filter_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

#[derive(Debug, Default, Clone)]
pub struct TranscodeProgress {
    pub percent: f32,
    pub finished: bool,
    pub error: Option<String>,
}

pub struct HlsTranscodeSession {
    pub output_dir: PathBuf,
    pub progress: Arc<Mutex<TranscodeProgress>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
}

impl HlsTranscodeSession {
    pub fn start(
        input_path: &Path,
        session_id: &str,
        start_secs: f64,
        duration_secs: f64,
        plan: &CastPlan,
    ) -> Result<Self, String> {
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg executable not found for transcoding".to_string())?;
        let base_dir = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("valor")
            .join("Valor")
            .join("cast_hls")
            .join(session_id);
        let _ = fs::remove_dir_all(&base_dir);
        fs::create_dir_all(&base_dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;

        let args = build_ffmpeg_hls_args(input_path, &base_dir, start_secs, plan);
        let mut cmd = Command::new(ffmpeg);
        cmd.args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not launch ffmpeg: {e}"))?;
        let stdout = child.stdout.take();
        let progress = Arc::new(Mutex::new(TranscodeProgress::default()));
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let stop = Arc::new(AtomicBool::new(false));

        if let Some(out) = stdout {
            let p_clone = Arc::clone(&progress);
            let stop_clone = Arc::clone(&stop);
            let remaining = (duration_secs - start_secs).max(1.0);
            std::thread::Builder::new()
                .name("valor-cast-transcode".into())
                .spawn(move || {
                    let reader = BufReader::new(out);
                    for line in reader.lines().map_while(Result::ok) {
                        if stop_clone.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Some(us_str) = line.strip_prefix("out_time_us=") {
                            if let Ok(us) = us_str.trim().parse::<f64>() {
                                let pct = ((us / 1_000_000.0) / remaining * 100.0).clamp(0.0, 99.5) as f32;
                                p_clone.lock().percent = pct;
                            }
                        } else if line.trim() == "progress=end" {
                            let mut g = p_clone.lock();
                            g.percent = 100.0;
                            g.finished = true;
                            break;
                        }
                    }
                })
                .ok();
        }

        Ok(Self {
            output_dir: base_dir,
            progress,
            child: child_arc,
            stop,
        })
    }
}

impl Drop for HlsTranscodeSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut c) = self.child.lock().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = fs::remove_dir_all(&self.output_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::VideoStreamInfo;
    use crate::CastTrackInfo;

    #[test]
    fn route_planner_respects_caps_and_burn_in_subs() {
        let probe = SourceProbe {
            path: PathBuf::from("demo.mkv"),
            container: "mkv".into(),
            duration_secs: 600.0,
            size_bytes: 1_000_000_000,
            total_bitrate_bps: 15_000_000,
            video: Some(VideoStreamInfo {
                index: 0,
                codec: "hevc".into(),
                width: 3840,
                height: 2160,
                fps: 24.0,
                bitrate_bps: 14_000_000,
                is_hdr: true,
                color_trc: "smpte2084".into(),
                pix_fmt: "yuv420p10le".into(),
            }),
            audio_tracks: vec![CastTrackInfo {
                index: 0,
                kind: "audio".into(),
                language: "eng".into(),
                title: "Audio".into(),
                codec: "dts".into(),
                is_image: false,
                external_path: None,
            }],
            subtitle_tracks: vec![CastTrackInfo {
                index: 0,
                kind: "sub".into(),
                language: "eng".into(),
                title: "PGS".into(),
                codec: "hdmv_pgs_subtitle".into(),
                is_image: true,
                external_path: None,
            }],
        };
        let avail = AvailableEncoders {
            nvenc: true,
            qsv: false,
            amf: false,
            mf: false,
            x264: true,
        };
        let prefs = CastPreferences {
            max_height: 1080,
            force_sdr: true,
            ..Default::default()
        };
        let plan = plan_cast_route(&probe, CastProtocol::Chromecast, 0, Some(0), &prefs, &avail);
        if find_binary("ffmpeg").is_some() {
            assert_eq!(plan.mode, CastRouteMode::HlsTranscode);
            assert!(plan.burn_subtitles);
            assert_eq!(plan.scale_height, Some(1080));
            assert!(plan.force_sdr);
            assert_eq!(plan.ffmpeg_encoder, "h264_nvenc");
        }
    }
}

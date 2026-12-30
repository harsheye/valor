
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
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, OnceLock,
    },
    time::{Duration, Instant},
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
    /// Apple Silicon / macOS + Intel Macs: VideoToolbox hardware H.264.
    pub videotoolbox: bool,
    /// ffmpeg built with zimg (zscale filter) — enables the good tonemap.
    pub zimg: bool,
    /// HEVC hardware encode available (RTX 5080-class NVENC, QSV, AMF, VT).
    /// Enables the bandwidth ladder's HEVC rung for TVs/apps that accept it.
    pub hevc_nvenc: bool,
    /// NVDEC hardware decode (cuda hwaccel) — frees all CPU cores during transcode.
    pub nvdec: bool,
}

static ENCODER_CACHE: OnceLock<AvailableEncoders> = OnceLock::new();
static CUDA_SCALE_READY: AtomicBool = AtomicBool::new(false);

fn encoder_works(ffmpeg: &Path, encoder: &str, warm_scaler: bool) -> bool {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=size=512x512:rate=24"]);
    if warm_scaler {
        cmd.args(["-vf", "format=nv12,hwupload_cuda,scale_cuda=-2:256:format=nv12"]);
    }
    cmd.args(["-frames:v", "1", "-c:v", encoder, "-f", "null", "-"])
        .stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let Ok(mut child) = cmd.spawn() else { return false };
    // Driver initialization can be delayed on a CPU-saturated host. The
    // result is process-wide, so check for a completed child before timing
    // out even if this worker was descheduled past its deadline.
    let deadline = Instant::now() + Duration::from_secs(if warm_scaler { 25 } else { 10 });
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

fn ffmpeg_list(ffmpeg: &Path, flag: &str) -> String {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", flag]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().ok().filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
}

fn software_requested(prefs: &CastPreferences) -> bool {
    prefs.force_software_encode || ["software", "cpu", "libx264", "x264"].iter()
        .any(|s| s.eq_ignore_ascii_case(&prefs.preferred_encoder))
}

/// A CPU-only request must not wait for hardware initialization.
pub fn encoders_for(prefs: &CastPreferences) -> AvailableEncoders {
    if !software_requested(prefs) { return probe_available_encoders(); }
    static CPU: OnceLock<AvailableEncoders> = OnceLock::new();
    CPU.get_or_init(|| {
        let (x264, zimg) = if let Some(all) = ENCODER_CACHE.get() {
            (all.x264, all.zimg)
        } else if let Some(binary) = find_binary("ffmpeg") {
            (ffmpeg_list(&binary, "-encoders").split_whitespace().any(|e| e == "libx264"),
             ffmpeg_list(&binary, "-filters").contains("zscale"))
        } else { (false, false) };
        AvailableEncoders { x264, zimg, ..Default::default() }
    }).clone()
}

pub fn probe_available_encoders() -> AvailableEncoders {
    ENCODER_CACHE.get_or_init(|| {
        let Some(ffmpeg) = find_binary("ffmpeg") else {
            tracing::warn!("FFmpeg unavailable, only direct playback is available");
            return AvailableEncoders::default();
        };
        let list = |flag: &str| ffmpeg_list(&ffmpeg, flag);
        let encoders = list("-encoders");
        let supports = |name: &str| encoders.contains(name) && encoder_works(&ffmpeg, name, false);
        // Probe independent adapters concurrently, keeping at most one test
        // per vendor in flight. Advertised hardware often has no usable driver.
        let available = std::thread::scope(|scope| {
            let intel = scope.spawn(|| supports("h264_qsv"));
            let amd = scope.spawn(|| supports("h264_amf"));
            let mf = scope.spawn(|| supports("h264_mf"));
            let nvenc = supports("h264_nvenc");
            let filters = list("-filters");
            let nvdec = nvenc && list("-decoders").contains("h264_cuvid");
            let hevc_nvenc = nvenc && supports("hevc_nvenc");
            if nvdec && filters.contains("scale_cuda") && filters.contains("hwupload_cuda") {
                // The first CUDA kernel compilation can take seconds. Keep
                // using CPU scaling until a real resize has succeeded.
                let binary = ffmpeg.clone();
                std::thread::spawn(move || {
                    if encoder_works(&binary, "h264_nvenc", true) {
                        CUDA_SCALE_READY.store(true, Ordering::Release);
                    }
                });
            }
            AvailableEncoders {
                nvenc, hevc_nvenc, nvdec,
                qsv: intel.join().unwrap_or(false),
                amf: amd.join().unwrap_or(false),
                mf: mf.join().unwrap_or(false),
                x264: encoders.split_whitespace().any(|e| e == "libx264"),
                videotoolbox: supports("h264_videotoolbox"),
                zimg: filters.contains("zscale"),
            }
        });
        tracing::info!(?available, "FFmpeg encoder check completed");
        available
    }).clone()
}

pub fn select_video_encoder(
    prefs: &CastPreferences,
    avail: &AvailableEncoders,
) -> (&'static str, &'static str) {
    if software_requested(prefs) {
        return ("libx264", "CPU (x264)");
    }
    match prefs.preferred_encoder.to_ascii_lowercase().as_str() {
        "nvenc" if avail.nvenc => return ("h264_nvenc", "NVIDIA (NVENC)"),
        "qsv" if avail.qsv => return ("h264_qsv", "Intel (QSV)"),
        "amf" if avail.amf => return ("h264_amf", "AMD (AMF)"),
        "mf" if avail.mf => return ("h264_mf", "Windows (Media Foundation)"),
        "videotoolbox" | "vt" if avail.videotoolbox => {
            return ("h264_videotoolbox", "Apple (VideoToolbox)")
        }
        _ => {}
    }
    if avail.nvenc {
        ("h264_nvenc", "NVIDIA (NVENC)")
    } else if avail.qsv {
        ("h264_qsv", "Intel (QSV)")
    } else if avail.amf {
        ("h264_amf", "AMD (AMF)")
    } else if avail.videotoolbox {
        // Apple Silicon / Mac: VideoToolbox is the only hardware encoder.
        ("h264_videotoolbox", "Apple (VideoToolbox)")
    } else if avail.mf && !avail.x264 {
        ("h264_mf", "Windows (Media Foundation)")
    } else {
        ("libx264", "CPU (x264)")
    }
}

#[derive(Debug, Clone)]
pub struct CastPlan {
    pub output: Option<valor_core::settings::CastOutput>,
    pub mode: CastRouteMode,
    pub ffmpeg_encoder: &'static str,
    pub encoder_label: String,
    pub reason: String,
    pub selected_audio_idx: usize,
    pub selected_subtitle_idx: Option<usize>,
    pub source_hdr: bool,
    pub burn_subtitles: bool,
    pub burn_subtitle_background: bool,
    pub external_sub_path: Option<PathBuf>,
    pub scale_height: Option<u32>,
    pub max_bitrate_mbps: u32,
    pub force_sdr: bool,
    pub force_stereo: bool,
    pub normalize_loudness: bool,
    /// Audio can be stream-copied into the HLS segments (no decode/encode).
    /// Only set logs when the selected audio is already AAC-in-MP4-compatible.
    /// Saves a full audio decode+encode pass — the easiest CPU win in HLS mode.
    pub audio_copy: bool,
    /// Full scale decision incl. optional (rare) server-side upscale.
    /// `scale_height` (legacy) mirrors Down/Up target for snapshot/UI.
    pub scale_plan: crate::color::ScalePlan,
    /// Source peak luminance for the tonemap curve (0 = assume 1000 nits).
    pub peak_nits: u32,
    /// Skip the zimg float round-trip when the local ffmpeg lacks zscale.
    pub tonemap_no_zimg: bool,
    /// Source frame rate (0 = unknown → assume 24). GOP is derived as
    /// round(fps × segment_seconds) so keyframes land exactly on segment
    /// boundaries — the old hard-coded `-g 24` at forced 30fps produced
    /// 0.8s GOPs inside 2s segments (+~30% bitrate, broken ABR joins).
    pub source_fps: f64,
    /// NVDEC hardware decode available for this plan (GPU decode path).
    pub nvdec: bool,
    /// HEVC hardware encode available (bandwidth ladder rung for TVs/apps).
    pub hevc_hw: bool,
    /// Limit peak rate and buffer size. Share uses constrained quality
    /// for x264 and separate average and peak rates for hardware.
    pub capped: bool,
    /// Audio track count in the source (0 = unknown). The HLS/ABR builders
    /// map every audio track when this is > 1 so the client track menu is
    /// complete instead of showing only the one pre-selected track.
    pub audio_track_count: usize,
    /// Embedded text subtitle count in the source (image subs excluded).
    /// Single-variant HLS can carry one WebVTT stream per output.
    pub subtitle_track_count: usize,
}


/// Extra knobs for the ffmpeg HLS invocation beyond the route plan.
/// `keep_segments` disables delete_segments (segment cache); the session
/// still owns cleanup unless the caller passes a shared cache dir and
/// keeps the returned session alive only as a guard handle.
#[derive(Debug, Clone)]
pub struct HlsCacheOptions {
    pub keep_segments: bool,
    /// Segment duration in seconds (default 2). GOP length is derived from
    /// this × source fps so every segment starts with a keyframe.
    pub segment_seconds: f64,
    /// fMP4/CMAF segments (.m4s + init.mp4) instead of MPEG-TS. Smaller
    /// overhead, LL-HLS ready; browsers/apps prefer it, older DLNA TVs do not.
    pub fmp4: bool,
    /// Multi-rendition ABR ladder (one decode → 1080/720/480 rungs with
    /// identical GOP timing in one master playlist). Share/browser path.
    pub abr_ladder: bool,
    /// Throttle window: pause ffmpeg once encoded this far ahead of the
    /// playhead (seconds). 0 = encoding-ahead tracking only (no suspend).
    pub throttle_ahead_secs: f64,
}

impl Default for HlsCacheOptions {
    fn default() -> Self {
        Self {
            keep_segments: false,
            segment_seconds: 2.0,
            fmp4: false,
            abr_ladder: false,
            throttle_ahead_secs: 60.0,
        }
    }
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
    let is_hdr = probe.video.as_ref().is_some_and(|v| v.is_hdr);
    let container = probe.container.as_str();
    let audio_track_count = probe.audio_tracks.len();
    let subtitle_track_count = probe
        .subtitle_tracks
        .iter()
        .filter(|t| !t.is_image && t.external_path.is_none())
        .count();

    let selected_sub_info = selected_subtitle.and_then(|idx| probe.subtitle_tracks.get(idx));
    let sub_is_image = selected_sub_info.is_some_and(|s| s.is_image);
    let external_sub_path = selected_sub_info.and_then(|s| s.external_path.clone());
    let burn_subtitles =
        selected_sub_info.is_some() && (prefs.always_burn_subtitles || sub_is_image);

    let caps = crate::color::ScreenCaps::for_protocol(protocol);
    let fast_max_height = match (protocol, prefs.max_height) {
        (_, 0) => 720,
        (CastProtocol::AirPlay, h) => h.min(2160),
        (_, h) => h.min(1080),
    };
    let scale_plan = crate::color::decide_scale(
        v_height,
        fast_max_height,
        caps,
        prefs.upscale_height,
    );
    let scale_height = match scale_plan {
        crate::color::ScalePlan::Native => None,
        other => Some(other.target_height(v_height)),
    };
    let peak_nits = crate::color::source_peak_nits(probe);
    let source_fps = probe.video.as_ref().map(|v| v.fps).unwrap_or(0.0);
    let exceeds_bitrate = prefs.max_bitrate_mbps > 0
        && probe.total_bitrate_bps > (prefs.max_bitrate_mbps as u64) * 1_000_000;
    // Auto policy: HDR-capable screens get native HDR passthrough (TV does
    // its own tonemapping — best picture). SDR-only targets (WebReceiver,
    // Roku, force_sdr) get a proper BT.709 tonemap instead of raw PQ.
    let needs_tonemap = crate::color::needs_tonemap(probe, caps, prefs.force_sdr);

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

    let filtered = prefs.output.is_some_and(|o| !o.audio || !o.video);
    let native = !filtered && !needs_video_transcode && !audio_needs_transcode && container_native;
    if native || (!has_ffmpeg && !filtered) {
        let (label, reason) = if native {
            ("Direct Play", format!("{container} native direct play"))
        } else {
            ("Direct Play (FFmpeg not found)", "FFmpeg binary unavailable; falling back to direct stream".into())
        };
        return CastPlan {
            mode: CastRouteMode::DirectPlay,
            output: prefs.output,
            ffmpeg_encoder,
            encoder_label: label.into(),
            reason,
            selected_audio_idx: selected_audio,
            source_hdr: is_hdr,
            selected_subtitle_idx: selected_subtitle,
            burn_subtitles: false,
            burn_subtitle_background: false,
            external_sub_path,
            scale_height: None,
            max_bitrate_mbps: prefs.max_bitrate_mbps,
            force_sdr: false,
            force_stereo: false,
            normalize_loudness: false,
            audio_copy: true,
            scale_plan: crate::color::ScalePlan::Native,
            peak_nits,
            tonemap_no_zimg: !avail.zimg,
            source_fps,
            nvdec: avail.nvdec,
            hevc_hw: avail.hevc_nvenc,
            capped: prefs.max_bitrate_mbps > 0,
            audio_track_count,
            subtitle_track_count,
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
            output: prefs.output,
            ffmpeg_encoder: "copy",
            encoder_label: "Stream Copy + AAC".into(),
            reason: reasons.join(" · "),
            selected_audio_idx: selected_audio,
            source_hdr: is_hdr,
            selected_subtitle_idx: selected_subtitle,
            burn_subtitles: false,
            burn_subtitle_background: false,
            external_sub_path,
            scale_height: None,
            max_bitrate_mbps: prefs.max_bitrate_mbps,
            force_sdr: false,
            force_stereo: prefs.force_stereo,
            normalize_loudness: prefs.normalize_loudness,
            audio_copy: false,
            scale_plan: crate::color::ScalePlan::Native,
            peak_nits,
            tonemap_no_zimg: !avail.zimg,
            source_fps,
            nvdec: avail.nvdec,
            hevc_hw: avail.hevc_nvenc,
            capped: prefs.max_bitrate_mbps > 0,
            audio_track_count,
            subtitle_track_count,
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
        output: prefs.output,
        ffmpeg_encoder,
        encoder_label: enc_name.to_string(),
        reason: reasons.join(" · "),
        selected_audio_idx: selected_audio,
        source_hdr: is_hdr,
        selected_subtitle_idx: selected_subtitle,
        burn_subtitles,
        burn_subtitle_background: prefs.burned_subtitle_background,
        external_sub_path,
        scale_height,
        max_bitrate_mbps: prefs.max_bitrate_mbps,
        force_sdr: needs_tonemap,
        force_stereo: prefs.force_stereo,
        normalize_loudness: prefs.normalize_loudness,
        // AAC already in an MP4-ish source copies straight into TS segments.
        // Anything else (DTS/AC3/Opus/FLAC…) still needs the AAC encode.
        audio_copy: audio_codec == "aac" && !prefs.force_stereo && !prefs.normalize_loudness,
        scale_plan,
        peak_nits,
        tonemap_no_zimg: !avail.zimg,
        source_fps,
        nvdec: avail.nvdec && CUDA_SCALE_READY.load(Ordering::Acquire)
            && probe.video.as_ref().is_some_and(|v| v.codec == "h264" && v.pix_fmt == "yuv420p"),
        hevc_hw: avail.hevc_nvenc,
        capped: prefs.max_bitrate_mbps > 0,
        audio_track_count,
        subtitle_track_count,
    }
}

pub fn build_ffmpeg_hls_args_with_cache(
    input_path: &Path,
    output_dir: &Path,
    start_secs: f64,
    plan: &CastPlan,
    cache: &HlsCacheOptions,
) -> Vec<String> {
    hls_args(input_path, output_dir, start_secs, plan, cache, false)
}

fn hls_args(
    input_path: &Path,
    output_dir: &Path,
    start_secs: f64,
    plan: &CastPlan,
    cache: &HlsCacheOptions,
    cast_only: bool,
) -> Vec<String> {
    // ABR ladder (Share/browser): one decode -> multiple renditions in a
    // single ffmpeg, identical GOP timing, one master playlist. hls.js
    // then adapts to *measured* throughput instead of a static guess.
    if cache.abr_ladder && plan.mode == CastRouteMode::HlsTranscode
        && !plan.burn_subtitles && plan.subtitle_track_count == 0 {
        return build_ffmpeg_abr_args(input_path, output_dir, start_secs, plan, cache);
    }
    let seg_secs = if cache.segment_seconds > 0.0 { cache.segment_seconds } else { 2.0 };
    // GOP MUST equal fps x segment_seconds so every segment begins with a
    // keyframe. The old -g 24 at forced 30fps made 0.8s GOPs inside 2s
    // segments: +~30% bitrate and un-switchable ABR boundaries.
    let fps_hint = if plan.source_fps > 1.0 { plan.source_fps } else { 24.0 };
    let gop = ((fps_hint.min(60.0) * seg_secs).round() as u32).clamp(12, 240);
    let mut args = vec!["-hide_banner".to_string(), "-y".to_string()];
    if start_secs > 0.0 {
        args.push("-ss".into());
        args.push(format!("{start_secs:.3}"));
    }
    args.extend(["-nostdin".into(), "-fflags".into(), "+genpts".into()]);
    // The share server can retry in software on decoder failure. Keep the
    // entire SDR downscale on the NVIDIA device when no CPU filter is needed.
    let cuda = cache.keep_segments && plan.mode == CastRouteMode::HlsTranscode
        && plan.ffmpeg_encoder == "h264_nvenc" && plan.nvdec && !plan.source_hdr
        && !plan.burn_subtitles && !plan.force_sdr && fps_hint <= 60.0
        && matches!(plan.scale_plan, crate::color::ScalePlan::Down(_));
    if plan.ffmpeg_encoder == "libx264" {
        args.extend(crate::cpu::CpuBudget::local().input_args(false));
    } else if cuda {
        args.extend(["-threads:v".into(), "2".into(), "-hwaccel".into(), "cuda".into(), "-hwaccel_output_format".into(), "cuda".into()]);
    } else if plan.mode == CastRouteMode::HlsTranscode && plan.ffmpeg_encoder != "libx264" {
        args.extend(["-hwaccel".into(), "auto".into()]);
    }
    args.extend(["-i".into(), input_path.to_string_lossy().into_owned(),
        "-max_muxing_queue_size".into(), "1024".into()]);

    let output = if cast_only { plan.output } else { None };
    let video = output.is_none_or(|o| o.video);
    let audio = output.is_none_or(|o| o.audio);
    if video { args.extend(["-map".into(), "0:v:0?".into()]); }
    else { args.push("-vn".into()); }
    // A physical receiver gets one language. Library shares keep the full menu.
    let audio_maps = if !audio { 0 } else if cast_only { 1 } else { hls_audio_map_count(plan) };
    for ai in 0..audio_maps {
        let ai = if cast_only { plan.selected_audio_idx } else { ai };
        args.push("-map".into());
        args.push(format!("0:a:{}?", ai));
    }
    // FFmpeg rejects the entire playlist if two tracks share one WebVTT output.
    let mux_subtitle = video && !cast_only && !plan.burn_subtitles && plan.subtitle_track_count > 0;
    if mux_subtitle {
        let si = plan.selected_subtitle_idx.unwrap_or(0);
        args.push("-map".into());
        args.push(format!("0:s:{}?", si));
    }

    if video {
        if plan.mode == CastRouteMode::RemuxAudio {
            args.push("-c:v".into());
            args.push("copy".into());
        } else {
            args.push("-c:v".into());
            args.push(plan.ffmpeg_encoder.to_string());
            let cq = 23u32;
            match plan.ffmpeg_encoder {
                "libx264" => {
                    let mut cpu = crate::cpu::CpuBudget::local().output_args(plan.scale_height.unwrap_or(1080), None);
                    if let Some(o) = output {
                        cpu[1] = match o.preset { 1 => "fast", 2 => "slow", _ => "medium" }.into();
                        if let Some(tune) = match o.tuning { 1 => Some("film"), 2 => Some("animation"), _ => None } {
                            args.extend(["-tune".into(), tune.into()]);
                        }
                    }
                    args.extend(cpu);
                    if !plan.capped {
                        args.push("-crf".into());
                        args.push(cq.to_string());
                    }
                }
                "h264_nvenc" => {
                    // p4/hq on modern NVENC (RTX 5080): near-x264-medium quality
                    // at a fraction of the power. Old p1+ll was a webcam preset:
                    // ~15% worse efficiency for latency VOD never sees. B-frames
                    // stay ON (default 3) for the same reason.
                    args.push("-preset".into());
                    args.push("p4".into());
                    args.push("-tune".into());
                    args.push("hq".into());
                    args.push("-rc".into());
                    args.push("vbr".into());
                    if !plan.capped {
                        args.push("-cq".into());
                        args.push(cq.to_string());
                    }
                }
                "h264_qsv" => {
                    args.push("-preset".into());
                    args.push("veryfast".into());
                    if !plan.capped {
                        args.push("-global_quality".into());
                        args.push(cq.to_string());
                    }
                }
                "h264_amf" => {
                    args.push("-quality".into());
                    args.push("balanced".into());
                    if !plan.capped {
                        args.push("-rc".into());
                        args.push("cqp".into());
                        args.push("-qp_i".into());
                        args.push("23".into());
                        args.push("-qp_p".into());
                        args.push("25".into());
                    } else {
                        args.push("-rc".into());
                        args.push("vbr_peak".into());
                    }
                }
                "h264_videotoolbox" => {
                    // Apple Silicon hardware encode: realtime, no B-frames for
                    // low-latency HLS segment joins. `allow_sw` off = fail loud
                    // rather than silently burning CPU in software if VT is busy.
                    args.push("-allow_sw".into());
                    args.push("0".into());
                    args.push("-realtime".into());
                    args.push("1".into());
                    if !plan.capped {
                        // VideoToolbox uses the FFmpeg quality scale (0–100).
                        args.extend(["-q:v".into(), "65".into()]);
                    }
                    args.push("-bf".into());
                    args.push("0".into());
                }
                _ => {}
            }
            // pix_fmt is decided AFTER the filter chain is known (HDR10 keep vs
            // SDR8). See below — pushed here to keep arg order stable.
            args.push("-g".into());
            args.push(gop.to_string());
            args.push("-keyint_min".into());
            args.push(gop.to_string());
            args.push("-sc_threshold".into());
            args.push("0".into());
            if plan.capped {
                let target_height = plan.scale_height.unwrap_or(720);
                let auto_cap_mbps = match target_height {
                    0..=480 => 2,
                    481..=720 => 4,
                    721..=1080 => 8,
                    _ => 12,
                };
                let cap_mbps = if plan.max_bitrate_mbps > 0 { plan.max_bitrate_mbps.min(20) } else { auto_cap_mbps };
                if cast_only {
                    args.extend(["-b:v".into(), format!("{cap_mbps}M"),
                        "-maxrate".into(), format!("{cap_mbps}M"),
                        "-bufsize".into(), format!("{}M", cap_mbps * 2)]);
                } else {
                    args.extend(share_rate_args(plan.ffmpeg_encoder, cap_mbps * 1000, fps_hint, None));
                }
            }

            // Native frame rate preserved (NO fps=30 force): forcing 30fps on a
            // 24fps film duplicated frames (+25% frames to encode) and broke
            // 23.976 cadence. Only cap pathological >60fps sources to 60.
            let mut vf_parts: Vec<String> = Vec::new();
            if fps_hint > 60.0 {
                vf_parts.push("fps=60".to_string());
            }
            if plan.force_sdr && !plan.tonemap_no_zimg {
                vf_parts.push(crate::color::tonemap_scaled(plan.peak_nits, plan.scale_plan));
            } else if let (true, crate::color::ScalePlan::Down(height)) = (cuda, plan.scale_plan) {
                vf_parts.push(format!("scale_cuda=-2:{height}:format=nv12"));
            } else {
                if let Some(f) = plan.scale_plan.ffmpeg_filter() { vf_parts.push(f); }
                if plan.force_sdr { vf_parts.push(crate::color::hdr_to_sdr_filter_no_zimg().to_owned()); }
            }
            // HDR passthrough to a capable screen: keep 10-bit + BT.2020 tags so
            // the TV tonemaps natively. Forcing yuv420p8 here was washing HDR out.
            let keep_hdr10 = plan.source_hdr && !plan.force_sdr
                && matches!(
                    plan.ffmpeg_encoder,
                    "h264_videotoolbox" | "h264_nvenc" | "h264_qsv" | "h264_amf" | "h264_mf"
                );
            if plan.burn_subtitles {
                if let Some(ref ext) = plan.external_sub_path {
                    let escaped = escape_ffmpeg_filter_path(ext);
                    let style = if plan.burn_subtitle_background {
                        ":force_style='BackColour=&H80000000,BorderStyle=4,Outline=0'"
                    } else {
                        ""
                    };
                    vf_parts.push(format!("subtitles='{escaped}':si=0{style}"));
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
            // Pixel format LAST so the filter chain's output format wins:
            // SDR tonemap → yuv420p8 (broadcast-safe); HDR passthrough on a
            // capable encoder → yuv420p10le with BT.2020/PQ tags preserved.
            if keep_hdr10 {
                args.push("-pix_fmt".into());
                args.push("yuv420p10le".into());
                args.push("-color_primaries".into());
                args.push("bt2020".into());
                args.push("-color_trc".into());
                args.push("smpte2084".into());
                args.push("-colorspace".into());
                args.push("bt2020nc".into());
            } else if !cuda {
                args.push("-pix_fmt".into());
                args.push("yuv420p".into());
                if plan.force_sdr {
                    args.push("-color_primaries".into());
                    args.push("bt709".into());
                    args.push("-color_trc".into());
                    args.push("bt709".into());
                    args.push("-colorspace".into());
                    args.push("bt709".into());
                }
            }
        }
    }

    // Audio: copy when already AAC (zero decode/encode cost), else AAC encode.
    // loudnorm/stereo-downmix flags only make sense on the encode path.
    // Note: RemuxAudio plans always have audio_copy=false (see planner), so
    // that route keeps its video-copy + AAC-audio contract unchanged.
    if !audio {
        args.push("-an".into());
    } else if plan.audio_copy && audio_maps <= 1 {
        args.push("-c:a".into());
        args.push("copy".into());
    } else {
        args.push("-c:a".into());
        args.push("aac".into());
        args.push("-b:a".into());
        // 128k is the floor for music-heavy content; 96k starved it.
        args.push("128k".into());
        if plan.force_stereo {
            args.push("-ac".into());
            args.push("2".into());
        }
        if plan.normalize_loudness {
            args.push("-af".into());
            args.push("loudnorm".into());
        }
    }
    if mux_subtitle {
        args.push("-c:s".into());
        args.push("webvtt".into());
    }

    let playlist_path = output_dir.join("master.m3u8");
    // fMP4/CMAF: init.mp4 + seg_%05d.m4s. The var-stream-map master is
    // generated by the ABR builder; the single-rung path writes one
    // media playlist directly as master.m3u8 (unchanged contract).
    // Short silent AAC segments can be too small for MPEG-TS autodetection.
    // Supply the codec and timing information in a separate initialization file.
    let fragmented = cache.fmp4 || (cast_only && !video);
    let seg_pattern = if fragmented {
        output_dir.join("seg_%05d.m4s")
    } else {
        output_dir.join("seg_%05d.ts")
    };
    let hls_time_str = {
        let v = seg_secs;
        if (v - v.round()).abs() < f64::EPSILON {
            format!("{}", v as u64)
        } else {
            format!("{v:.2}")
        }
    };
    let mut hls_flags = String::from("independent_segments+temp_file");
    if !cache.keep_segments {
        hls_flags.push_str("+delete_segments");
    }
    args.extend([
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        hls_time_str,
        "-hls_playlist_type".into(),
        "event".into(),
        "-hls_list_size".into(),
        "0".into(),
        "-hls_flags".into(),
        hls_flags,
        "-hls_segment_filename".into(),
        seg_pattern.to_string_lossy().to_string(),
        "-progress".into(),
        // pipe:2 = stderr is discarded (Stdio::null); use pipe:1 stdout.
        // Progress callbacks are throttled in the reader thread below, so
        // this only costs a line-parse, not a UI wakeup per frame.
        "pipe:1".into(),
    ]);
    if fragmented {
        args.push("-hls_segment_type".into());
        args.push("fmp4".into());
        args.push("-hls_fmp4_init_filename".into());
        args.push("init.mp4".into());
    }
    args.push(hls_path(&playlist_path));
    args
}

pub fn build_ffmpeg_hls_args(
    input_path: &Path,
    output_dir: &Path,
    start_secs: f64,
    plan: &CastPlan,
) -> Vec<String> {
    build_ffmpeg_hls_args_with_cache(input_path, output_dir, start_secs, plan, &HlsCacheOptions::default())
}

/// Preserve headroom for motion without spending the peak rate on easy scenes.
/// x264 uses CRF with a VBV ceiling, never a simultaneous average bitrate.
/// Hardware uses a lower average target with the same two-second VBV window.
pub fn share_rate_args(encoder: &str, peak_kbps: u32, fps: f64, variant: Option<usize>) -> Vec<String> {
    let suffix = variant.map_or(String::new(), |i| format!(":v:{i}"));
    let mut args = if encoder == "libx264" {
        vec![format!("-crf{suffix}"), "20".into()]
    } else {
        let percent = if fps > 30.0 || peak_kbps <= 1000 { 90 } else { 80 };
        let average = u64::from(peak_kbps) * percent / 100;
        vec![format!("-b:v{}", variant.map_or(String::new(), |i| format!(":{i}"))), format!("{average}k")]
    };
    args.extend([
        format!("-maxrate{suffix}"), format!("{peak_kbps}k"),
        format!("-bufsize{suffix}"), format!("{}k", peak_kbps.saturating_mul(2)),
    ]);
    args
}

/// One rung of the ABR ladder.
#[derive(Debug, Clone, Copy)]
pub struct AbrRung {
    pub name: &'static str,
    pub height: u32,
    pub video_kbps: u32,
    pub hevc: bool,
}

/// Ladder for the top height: every standard rung ≤ top, plus (when HEVC
/// hardware is present) a bandwidth-saving HEVC twin of the top two rungs.
/// Browsers ignore the HEVC variants (no CODECS match in MSE); TVs/apps
/// pick them and save ~35% bytes at equal quality.
pub fn abr_ladder_for(top_height: u32, hevc_hw: bool) -> Vec<AbrRung> {
    let mut rungs: Vec<AbrRung> = Vec::new();
    for &(name, h, kbps) in &[
        ("v1080", 1080u32, 8000u32),
        ("v720", 720, 4000),
        ("v480", 480, 1500),
        ("v360", 360, 800),
    ] {
        if h <= top_height {
            rungs.push(AbrRung { name, height: h, video_kbps: kbps, hevc: false });
        }
    }
    if rungs.is_empty() {
        rungs.push(AbrRung { name: "v360", height: 360, video_kbps: 800, hevc: false });
    }
    if hevc_hw {
        let twins: Vec<AbrRung> = rungs
            .iter()
            .filter(|r| r.height >= 720)
            .map(|r| AbrRung {
                name: if r.height >= 1080 { "h1080" } else { "h720" },
                height: r.height,
                video_kbps: (r.video_kbps as f64 * 0.62) as u32,
                hevc: true,
            })
            .collect();
        rungs.extend(twins);
    }
    rungs
}

/// Multi-rendition ABR encode: ONE decode, split to every rung, identical
/// GOP timing (shared -g/-keyint_min/-sc_threshold), capped-VBR per rung
/// (ABR needs a known bandwidth per rendition — CQ would defeat switching),
/// fMP4 segments, ffmpeg writes master.m3u8 via -var_stream_map.
/// Audio tracks are encoded once and shared by every variant.
fn build_ffmpeg_abr_args(
    input_path: &Path,
    output_dir: &Path,
    start_secs: f64,
    plan: &CastPlan,
    cache: &HlsCacheOptions,
) -> Vec<String> {
    let seg_secs = if cache.segment_seconds > 0.0 { cache.segment_seconds } else { 2.0 };
    let fps_hint = if plan.source_fps > 1.0 { plan.source_fps } else { 24.0 };
    let gop = ((fps_hint.min(60.0) * seg_secs).round() as u32).clamp(12, 240);
    let top = plan.scale_height.unwrap_or(1080).min(1080);
    let mut rungs = abr_ladder_for(top, plan.hevc_hw && plan.ffmpeg_encoder == "h264_nvenc");
    let cpu = crate::cpu::CpuBudget::local();
    let mut args = vec!["-hide_banner".to_string(), "-nostdin".into(), "-y".into()];
    if plan.ffmpeg_encoder == "libx264" {
        // Encode the requested top quality and a low-bandwidth escape rung.
        if rungs.len() > 2 { rungs.drain(1..rungs.len()-1); }
        args.extend(cpu.input_args(true));
    }
    if start_secs > 0.0 {
        args.extend(["-ss".into(), format!("{start_secs:.3}")]);
    }
    // Decode once and keep all ladder branches in device memory when
    // no tone mapping or CPU frame-rate filter is required.
    let cuda = plan.ffmpeg_encoder == "h264_nvenc" && plan.nvdec && !plan.source_hdr
        && !plan.force_sdr && fps_hint <= 60.0;
    if cuda {
        args.extend(["-threads:v".into(), "2".into(), "-hwaccel".into(), "cuda".into(), "-hwaccel_output_format".into(),
            "cuda".into(), "-extra_hw_frames".into(), "6".into()]);
    }
    args.extend(["-i".into(), input_path.to_string_lossy().into_owned(),
        "-max_muxing_queue_size".into(), "1024".into()]);
    let mut filters = Vec::new();
    if plan.force_sdr {
        filters.push(if plan.tonemap_no_zimg {
            crate::color::hdr_to_sdr_filter_no_zimg().to_owned()
        } else {
            crate::color::tonemap_scaled(plan.peak_nits, plan.scale_plan)
        });
    }
    if fps_hint > 60.0 { filters.push("fps=60".into()); }
    filters.push(format!("split={}", rungs.len()));
    let mut graph = format!("[0:v:0]{}", filters.join(","));
    for i in 0..rungs.len() {
        graph.push_str(&format!("[s{i}]"));
    }
    for (i, rung) in rungs.iter().enumerate() {
        if cuda {
            graph.push_str(&format!(";[s{i}]scale_cuda=-2:{}:format=nv12:passthrough=0[v{i}]", rung.height));
        } else {
            graph.push_str(&format!(";[s{i}]scale=-2:{}:flags=fast_bilinear,format=yuv420p[v{i}]", rung.height));
        }
    }
    args.extend(["-filter_complex".into(), graph]);
    let mut variants = Vec::new();
    for (i, rung) in rungs.iter().enumerate() {
        let enc = if rung.hevc { "hevc_nvenc" } else { plan.ffmpeg_encoder };
        args.extend(["-map".into(), format!("[v{i}]"), format!("-c:v:{i}"), enc.into()]);
        match enc {
            "h264_nvenc" | "hevc_nvenc" => args.extend([
                format!("-preset:v:{i}"), "p4".into(), format!("-rc:v:{i}"), "vbr".into()]),
            "libx264" => args.extend(cpu.output_args(rung.height, Some(i))),
            _ => {}
        }
        let kbps = if plan.max_bitrate_mbps > 0 {
            rung.video_kbps.min(plan.max_bitrate_mbps.saturating_mul(1000))
        } else { rung.video_kbps };
        args.extend(share_rate_args(enc, kbps, fps_hint, Some(i)));
        args.extend([
            format!("-g:{i}"), gop.to_string(),
            format!("-keyint_min:v:{i}"), gop.to_string(),
            format!("-sc_threshold:v:{i}"), "0".into(),
        ]);
        let audio = if plan.audio_track_count > 0 { ",agroup:audio" } else { "" };
        variants.push(format!("v:{i},name:{}{audio}", rung.name));
    }
    for i in 0..plan.audio_track_count {
        args.extend(["-map".into(), format!("0:a:{i}")]);
        let default = if i == plan.selected_audio_idx { "yes" } else { "no" };
        variants.push(format!("a:{i},agroup:audio,default:{default},name:a{i}"));
    }
    if plan.audio_track_count > 0 {
        if plan.audio_copy && plan.audio_track_count == 1 {
            args.extend(["-c:a".into(), "copy".into()]);
        } else {
            args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into()]);
            if plan.force_stereo { args.extend(["-ac".into(), "2".into()]); }
            if plan.normalize_loudness { args.extend(["-af".into(), "loudnorm".into()]); }
        }
    }
    // Use distinct media playlists and init files. Flat paths keep relative
    // references valid on Windows and in all HTTP clients.
    args.extend([
        "-f".into(), "hls".into(), "-hls_time".into(), seg_secs.to_string(),
        "-hls_playlist_type".into(), "event".into(), "-hls_list_size".into(), "0".into(),
        "-hls_flags".into(), "independent_segments+temp_file".into(),
        "-hls_segment_type".into(), "fmp4".into(),
        "-hls_fmp4_init_filename".into(), "init_%v.mp4".into(),
        "-hls_segment_filename".into(), hls_path(&output_dir.join("seg_%v_%05d.m4s")),
        "-master_pl_name".into(), "master.m3u8".into(),
        "-var_stream_map".into(), variants.join(" "),
        "-progress".into(), "pipe:1".into(),
        hls_path(&output_dir.join("%v.m3u8")),
    ]);
    args
}

// FFmpeg derives the fMP4 init directory from URL-style separators.
fn hls_path(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() }
}

fn escape_ffmpeg_filter_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
}

/// How many audio tracks an HLS plan tries to carry: every source track
/// for share/player clients (their menus switch live), and the single
/// selected track for cast targets that only ever play one.
fn hls_audio_map_count(plan: &CastPlan) -> usize {
    if plan.audio_track_count > 1 {
        plan.audio_track_count
    } else {
        plan.selected_audio_idx + 1
    }
}

#[derive(Debug, Default, Clone)]
pub struct TranscodeProgress {
    pub percent: f32,
    pub finished: bool,
    pub error: Option<String>,
    /// Media time (absolute, incl. begin offset) of the last fully encoded
    /// frame reported by ffmpeg. This is the throttle frontier: when it
    /// runs > throttle_ahead_secs past the client's playhead, the session
    /// suspends ffmpeg instead of burning CPU/GPU on unneeded segments.
    pub encoded_upto_secs: f64,
    /// True while the session has ffmpeg suspended by the throttler.
    pub throttled: bool,
}

/// Pause (SIGSTOP / NtSuspendProcess) or resume a child process.
/// Returns false on platforms/failures where throttling is unavailable —
/// callers must treat that as "keep encoding" (correctness over efficiency).
#[cfg(windows)]
fn suspend_child(child: &Child, suspend: bool) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(process: HANDLE) -> i32;
        fn NtResumeProcess(process: HANDLE) -> i32;
    }
    // SAFETY: the locked Child owns the live FFmpeg process handle for
    // the entire call. No PID lookup or handle to another app is used.
    let handle = child.as_raw_handle() as HANDLE;
    let status = unsafe {
        if suspend { NtSuspendProcess(handle) } else { NtResumeProcess(handle) }
    };
    status >= 0
}

#[cfg(unix)]
fn suspend_child(child: &Child, suspend: bool) -> bool {
    let pid = child.id() as libc::pid_t;
    if pid <= 0 {
        return false;
    }
    let sig = if suspend { libc::SIGSTOP } else { libc::SIGCONT };
    unsafe { libc::kill(pid, sig) == 0 }
}

#[cfg(not(any(windows, unix)))]
fn suspend_child(_child: &Child, _suspend: bool) -> bool {
    false
}

pub struct HlsTranscodeSession {
    pub output_dir: PathBuf,
    pub begin_secs: f64,
    pub keep_on_drop: bool,
    pub progress: Arc<Mutex<TranscodeProgress>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
    /// Absolute media time the client is currently playing (throttle input).
    /// 0/negative = unknown → encoder runs free (startup, pre-roll, dead
    /// air). Written by cast manager / share session bookkeeping.
    playhead_secs: Arc<AtomicU64>,
    /// Throttle window cached at spawn (0 = tracking only).
    throttle_ahead_secs: f64,
    /// True when ffmpeg is currently suspended by `apply_throttle`.
    suspended: Arc<AtomicBool>,
    /// Notified whenever a segment/playlist file appears so HTTP handlers
    /// can wait on a Condvar instead of busy-polling the filesystem.
    ready: Arc<(std::sync::Mutex<u64>, Condvar)>,
}

impl HlsTranscodeSession {
    /// Open a verified, immutable recording without launching a process.
    pub fn completed(dir: PathBuf, duration: f64) -> Arc<Self> {
        Arc::new(Self {
            output_dir: dir, begin_secs: 0.0, keep_on_drop: true,
            progress: Arc::new(Mutex::new(TranscodeProgress {
                finished: true, percent: 100.0, encoded_upto_secs: duration, ..Default::default()
            })),
            child: Default::default(), stop: Default::default(), playhead_secs: Default::default(),
            throttle_ahead_secs: 0.0, suspended: Default::default(),
            ready: Default::default(),
        })
    }

    pub fn start(
        input_path: &Path,
        session_id: &str,
        start_secs: f64,
        duration_secs: f64,
        plan: &CastPlan,
    ) -> Result<Self, String> {
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg executable not found for transcoding".to_string())?;
        let base_dir = crate::manager::valor_data_root()
            .join("cast_hls")
            .join(session_id);
        let _ = fs::remove_dir_all(&base_dir);
        fs::create_dir_all(&base_dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;
        let args = build_ffmpeg_hls_args(input_path, &base_dir, start_secs, plan);
        Self::spawn_with_args(ffmpeg, base_dir, args, start_secs, duration_secs, false, 60.0)
    }

    /// Start in a caller-owned directory (Valor Share segment cache).
    /// Segments are kept on drop; the caller prunes the cache dir.
    pub fn start_in_dir(
        input_path: &Path,
        dir: &Path,
        start_secs: f64,
        duration_secs: f64,
        plan: &CastPlan,
    ) -> Result<Self, String> {
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg executable not found for transcoding".to_string())?;
        fs::create_dir_all(dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;
        let cache = HlsCacheOptions { keep_segments: true, ..Default::default() };
        let args = build_ffmpeg_hls_args_with_cache(input_path, dir, start_secs, plan, &cache);
        Self::spawn_with_args(ffmpeg, dir.to_path_buf(), args, start_secs, duration_secs, true, cache.throttle_ahead_secs)
    }

    /// Start an ABR-ladder session (Share/browser): fMP4 segments, one
    /// decode feeding capped-VBR rungs, ffmpeg writes the master playlist.
    pub fn start_abr_in_dir(
        input_path: &Path,
        dir: &Path,
        start_secs: f64,
        duration_secs: f64,
        plan: &CastPlan,
    ) -> Result<Self, String> {
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg executable not found for transcoding".to_string())?;
        fs::create_dir_all(dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;
        let cache = HlsCacheOptions {
            keep_segments: true,
            segment_seconds: 2.0,
            fmp4: true,
            abr_ladder: true,
            throttle_ahead_secs: 60.0,
        };
        let args = build_ffmpeg_hls_args_with_cache(input_path, dir, start_secs, plan, &cache);
        Self::spawn_with_args(ffmpeg, dir.to_path_buf(), args, start_secs, duration_secs, true, cache.throttle_ahead_secs)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_with_cache(
        input_path: &Path,
        session_id: &str,
        start_secs: f64,
        duration_secs: f64,
        plan: &CastPlan,
        cache: &HlsCacheOptions,
    ) -> Result<Arc<Self>, String> {
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg executable not found for transcoding".to_string())?;
        let base_dir = crate::manager::valor_data_root()
            .join("cast_hls")
            .join(session_id);
        let _ = fs::remove_dir_all(&base_dir);
        fs::create_dir_all(&base_dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;
        // Cast subtitles use the dedicated subtitle URL or the burn-in filter.
        // FFmpeg's single-variant WebVTT muxer rejects multiple subtitle tracks.
        let mut cast = plan.clone();
        cast.subtitle_track_count = 0;
        let args = hls_args(input_path, &base_dir, start_secs, &cast, cache, true);
        let throttle = cache.throttle_ahead_secs;
        Self::spawn_with_args(ffmpeg, base_dir, args, start_secs, duration_secs, false, throttle)
            .map(Arc::new)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_in_dir_arc(
        input_path: &Path,
        dir: &Path,
        start_secs: f64,
        duration_secs: f64,
        plan: &CastPlan,
        cache: &HlsCacheOptions,
    ) -> Result<Arc<Self>, String> {
        let ffmpeg = find_binary("ffmpeg")
            .ok_or_else(|| "FFmpeg executable not found for transcoding".to_string())?;
        fs::create_dir_all(dir).map_err(|e| format!("Failed creating HLS dir: {e}"))?;
        let args = build_ffmpeg_hls_args_with_cache(input_path, dir, start_secs, plan, cache);
        let throttle = cache.throttle_ahead_secs;
        Self::spawn_with_args(ffmpeg, dir.to_path_buf(), args, start_secs, duration_secs, true, throttle)
            .map(Arc::new)
    }

    fn spawn_with_args(
        ffmpeg: PathBuf,
        base_dir: PathBuf,
        args: Vec<String>,
        start_secs: f64,
        duration_secs: f64,
        keep_on_drop: bool,
        throttle_ahead_secs: f64,
    ) -> Result<Self, String> {
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-stats_period", "0.25"]).args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let mut child = cmd.spawn().map_err(|e| format!("Could not launch ffmpeg: {e}"))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let progress = Arc::new(Mutex::new(TranscodeProgress::default()));
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let stop = Arc::new(AtomicBool::new(false));
        let playhead = Arc::new(AtomicU64::new(0));
        let suspended = Arc::new(AtomicBool::new(false));
        let ready: Arc<(std::sync::Mutex<u64>, Condvar)> = Arc::new((std::sync::Mutex::new(0), Condvar::new()));
        let throttle_ahead = throttle_ahead_secs;

        // Drain stderr into progress.error (bounded tail) instead of
        // Stdio::null: a failed transcode must surface, not hang silently.
        if let Some(err_pipe) = stderr {
            let p_clone = Arc::clone(&progress);
            std::thread::Builder::new()
                .name("valor-cast-transcode-err".into())
                .spawn(move || {
                    let reader = BufReader::with_capacity(8 * 1024, err_pipe);
                    let mut tail = String::new();
                    for line in reader.lines().map_while(Result::ok) {
                        tail.push_str(&line);
                        tail.push('\n');
                        if tail.len() > 4096 {
                            let mut start = tail.len() - 4096;
                            while !tail.is_char_boundary(start) { start += 1; }
                            tail.drain(..start);
                        }
                    }
                    let trimmed = tail.trim().to_string();
                    if !trimmed.is_empty() {
                        let mut g = p_clone.lock();
                        if !g.finished {
                            g.error = Some(
                                trimmed.lines().rev().take(3).collect::<Vec<_>>().join(" | "),
                            );
                        }
                    }
                })
                .ok();
        }

        // Arc<bool> shorthand fix-up done above via Arc::new(AtomicBool).
        if let Some(out) = stdout {
            let p_clone = Arc::clone(&progress);
            let stop_clone = Arc::clone(&stop);
            let ready_clone = Arc::clone(&ready);
            let remaining = (duration_secs - start_secs).max(1.0);
            let begin = start_secs.max(0.0);
            std::thread::Builder::new()
                .name("valor-cast-transcode".into())
                .spawn(move || {
                    let reader = BufReader::with_capacity(8 * 1024, out);
                    // FFmpeg already rate limits progress to one packet per 250 ms.
                    // Avoid filtering out a packet arriving just before the boundary.
                    for line in reader.lines().map_while(Result::ok) {
                        if stop_clone.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Some(us_str) = line.strip_prefix("out_time_us=") {

                            if let Ok(us) = us_str.trim().parse::<f64>() {
                                let media_secs = us / 1_000_000.0;
                                let pct = (media_secs / remaining * 100.0).clamp(0.0, 99.5) as f32;
                                let mut g = p_clone.lock();
                                if (g.percent - pct).abs() >= 0.5 {
                                    g.percent = pct;
                                }
                                // Throttle frontier (absolute media time).
                                let upto = begin + media_secs;
                                if upto > g.encoded_upto_secs {
                                    g.encoded_upto_secs = upto;
                                }
                            }
                            if let Ok(mut n) = ready_clone.0.lock() {
                                *n = n.wrapping_add(1);
                                ready_clone.1.notify_all();
                            }
                        } else if line.trim() == "progress=end" {
                            let mut g = p_clone.lock();
                            g.percent = 100.0;
                            g.finished = true;
                            g.encoded_upto_secs = begin + remaining;
                            drop(g);
                            let mut n = ready_clone.0.lock().unwrap_or_else(|e| e.into_inner());
                            *n = n.wrapping_add(1);
                            ready_clone.1.notify_all();
                            break;
                        }
                    }
                })
                .ok();
        }

        Ok(Self {
            output_dir: base_dir,
            begin_secs: start_secs.max(0.0),
            keep_on_drop,
            progress,
            child: child_arc,
            stop,
            playhead_secs: playhead,
            throttle_ahead_secs: throttle_ahead,
            suspended,
            ready,
        })
    }

    pub fn is_alive(&self) -> bool {
        if let Some(c) = self.child.lock().as_mut() {
            matches!(c.try_wait(), Ok(None))
        } else {
            false
        }
    }

    pub fn error_text(&self) -> Option<String> {
        self.progress.lock().error.clone()
    }

    /// Tell the throttler where the client is playing (absolute media secs).
    /// Callers: cast manager tick (device/receiver position) and Share
    /// session bookkeeping (last served segment end ≈ playhead anchor).
    pub fn set_playhead_secs(&self, secs: f64) {
        if secs.is_finite() && secs > 0.0 {
            self.playhead_secs.store(secs.to_bits(), Ordering::Relaxed);
        }
    }

    pub fn playhead_secs(&self) -> f64 {
        f64::from_bits(self.playhead_secs.load(Ordering::Relaxed))
    }

    /// Jellyfin/Plex-style throttling: suspend ffmpeg while it has encoded
    /// more than `throttle_ahead_secs` past the playhead; resume when the
    /// margin shrinks below half the window (hysteresis avoids flapping).
    /// No-op (keeps encoding) when: playhead unknown (0), encode finished,
    /// process dead, or OS suspend unsupported.
    pub fn apply_throttle(&self) {
        let ahead = self.throttle_ahead_secs;
        if ahead <= 0.0 {
            return;
        }
        let playhead = self.playhead_secs();
        if playhead <= 0.0 {
            return;
        }
        let (upto, finished) = {
            let g = self.progress.lock();
            (g.encoded_upto_secs, g.finished)
        };
        if finished || upto <= 0.0 {
            return;
        }
        let margin = upto - playhead;
        let is_suspended = self.suspended.load(Ordering::Relaxed);
        let want_suspended = if is_suspended {
            margin > ahead * 0.5
        } else {
            margin > ahead
        };
        if want_suspended == is_suspended {
            return;
        }
        let mut guard = self.child.lock();
        // Segment delivery and the timer can both request a transition.
        if self.suspended.load(Ordering::Relaxed) == want_suspended { return; }
        let Some(child) = guard.as_mut() else { return };
        match child.try_wait() {
            Ok(None) => {}
            _ => return,
        }
        if suspend_child(child, want_suspended) {
            self.suspended.store(want_suspended, Ordering::Relaxed);
            let mut g = self.progress.lock();
            g.throttled = want_suspended;
        }
    }

    pub fn is_throttled(&self) -> bool {
        self.suspended.load(Ordering::Relaxed)
    }

    /// Absolute media time encoded so far (throttle frontier).
    pub fn encoded_upto_secs(&self) -> f64 {
        self.progress.lock().encoded_upto_secs
    }

    /// Wait until a new segment/playlist notification fires (or timeout).
    /// Replaces filesystem busy-poll loops in the HTTP servers: returns
    /// true when notified, false on timeout/stop. Callers still re-stat
    /// the target file afterwards (notifications are hints, not truth).
    pub fn wait_for_next_segment(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.ready;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let seen = *guard;
        if self.stop.load(Ordering::Relaxed) {
            return false;
        }
        match cvar.wait_timeout(guard, timeout) {
            Ok((g2, _timeout_res)) => *g2 != seen || self.stop.load(Ordering::Relaxed),
            Err(_) => false,
        }
    }

    pub fn notify_segment_ready(&self) {
        let mut n = self.ready.0.lock().unwrap_or_else(|e| e.into_inner());
        *n = n.wrapping_add(1);
        drop(n);
        self.ready.1.notify_all();
    }
}

impl Drop for HlsTranscodeSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wake any Condvar waiters so HTTP handler threads don't linger.
        self.ready.1.notify_all();
        if let Some(mut c) = self.child.lock().take() {
            // Resume first: killing a suspended process is fine on Windows
            // but SIGCONT-then-kill is the portable order on Unix.
            if self.suspended.load(Ordering::Relaxed) {
                let _ = suspend_child(&c, false);
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        if !self.keep_on_drop {
            let _ = fs::remove_dir_all(&self.output_dir);
        }
    }
}

/// Cache key segment dir for Valor Share transcoding: one dir per
/// (fingerprint, height, encoder, accel) so replay/seek-back reuse
/// already-encoded segments instead of re-running ffmpeg.
pub fn segment_cache_dir(root: &Path, fingerprint: &str, height: u32, encoder: &str, accel: bool) -> PathBuf {
    let safe_fp: String = fingerprint
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let safe_enc: String = encoder
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    root.join(format!("{safe_fp}_{height}p_{safe_enc}_{}", if accel { "a" } else { "s" }))
}

/// Account for nested rendition folders without following symlinks.
fn cache_size(dir: &Path) -> (u64, std::time::SystemTime) {
    let (mut total, mut newest) = (0, std::time::UNIX_EPOCH);
    let Ok(entries) = fs::read_dir(dir) else { return (total, newest) };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_symlink() { continue; }
        if meta.is_dir() {
            let (bytes, time) = cache_size(&entry.path());
            total += bytes;
            newest = newest.max(time);
        } else {
            total += meta.len();
            newest = newest.max(meta.modified().unwrap_or(std::time::UNIX_EPOCH));
        }
    }
    (total, newest)
}

pub fn prune_segment_cache(root: &Path, max_bytes: u64) {
    prune_inactive_segments(root, max_bytes, &[]);
}

/// Live streams take precedence over the soft disk limit.
pub fn prune_inactive_segments(root: &Path, max_bytes: u64, live: &[PathBuf]) {
    prune_segments_unless(root, max_bytes, |path| live.iter().any(|p| p.starts_with(path)));
}

/// Check ownership immediately before eviction, including sessions started
/// while walking the cache. No filesystem traversal holds the session lock.
pub fn prune_segments_unless(root: &Path, max_bytes: u64, is_live: impl Fn(&Path) -> bool) {
    let Ok(entries) = fs::read_dir(root) else { return };
    let mut total = 0;
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) { continue; }
        let path = entry.path();
        let (bytes, newest) = cache_size(&path);
        total += bytes;
        dirs.push((newest, path, bytes));
    }
    if total <= max_bytes { return; }
    dirs.sort_unstable();
    let low_water = max_bytes - max_bytes / 5;
    for (_, path, bytes) in dirs {
        if total <= low_water { break; }
        if !is_live(&path) && fs::remove_dir_all(path).is_ok() {
            total = total.saturating_sub(bytes);
        }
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
                color_primaries: "bt2020".into(),
                color_range: "tv".into(),
                dolby_vision_profile: 0,
                peak_nits: 4000,
            }),
            audio_channels: vec![], dv_compatibility_id: None, hdr10_plus: false,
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
            videotoolbox: false,
            zimg: true,
            hevc_nvenc: true,
            nvdec: true,
        };
        let prefs = CastPreferences {
            max_height: 720,
            force_sdr: true,
            ..Default::default()
        };
        let plan = plan_cast_route(&probe, CastProtocol::Chromecast, 0, Some(0), &prefs, &avail);
        if find_binary("ffmpeg").is_some() {
            assert_eq!(plan.mode, CastRouteMode::HlsTranscode);
            assert!(plan.burn_subtitles);
            assert_eq!(plan.scale_height, Some(720));
            assert!(plan.force_sdr);
            assert_eq!(plan.ffmpeg_encoder, "h264_nvenc");
        }
    }

    fn arg_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.windows(2).find(|w| w[0] == flag).map(|w| w[1].as_str())
    }

    #[test]
    fn vlc_cast_track_selection_and_encoding() {
        use valor_core::settings::{Settings, CastOutput};
        let mut settings = Settings::default();
        settings.skin_id = "vlc".into();
        settings.vlc_cast.discover = false;
        settings.vlc_cast.quality = 1;
        settings.cast.max_height = 2160;
        let prefs = settings.cast_preferences();
        assert_eq!((prefs.max_height, prefs.max_bitrate_mbps), (1080, 8));
        assert!(!settings.discover_cast());
        settings.vlc_cast.quality = 2;
        settings.cast.max_bitrate_mbps = 2;
        let prefs = settings.cast_preferences();
        assert_eq!((prefs.max_height, prefs.max_bitrate_mbps), (720, 2));
        settings.skin_id = "netflix".into();
        assert!(settings.discover_cast());
        assert_eq!(settings.cast_preferences(), settings.cast);

        let mut plan = nvenc_1080p_plan();
        plan.ffmpeg_encoder = "libx264";
        plan.scale_plan = crate::color::ScalePlan::Native;
        let build = |plan: &CastPlan| hls_args(Path::new("input.mp4"), Path::new("out"), 0., plan,
            &HlsCacheOptions::default(), true);
        plan.output = Some(CastOutput { audio: false, preset: 1, tuning: 2, ..Default::default() });
        let video = build(&plan);
        assert_eq!(arg_after(&video, "-preset"), Some("fast"));
        assert_eq!(arg_after(&video, "-tune"), Some("animation"));
        assert!(video.iter().any(|v| v == "-an"));
        assert!(!video.iter().any(|v| v.starts_with("0:a:")));
        plan.output = Some(CastOutput { video: false, ..Default::default() });
        let audio = build(&plan);
        assert!(audio.iter().any(|v| v == "-vn"));
        assert!(!audio.iter().any(|v| v.starts_with("0:v:") || v == "-c:v"));
    }

    #[test]
    fn vlc_cast_ffmpeg_streams() {
        use std::process::Command;
        let ffmpeg = find_binary("ffmpeg").expect("requires ffmpeg");
        let ffprobe = find_binary("ffprobe").expect("requires ffprobe");
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.mp4");
        let fixture = Command::new(&ffmpeg).args(["-nostdin", "-loglevel", "error", "-f", "lavfi",
            "-i", "color=size=160x90:rate=24", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo",
            "-t", "1", "-c:v", "libx264", "-c:a", "aac"]).arg(&input).output().unwrap();
        assert!(fixture.status.success(), "{}", String::from_utf8_lossy(&fixture.stderr));
        for video in [false, true] {
            let out = dir.path().join(if video { "video" } else { "audio" });
            std::fs::create_dir(&out).unwrap();
            let mut plan = nvenc_1080p_plan();
            plan.ffmpeg_encoder = "libx264";
            plan.output = Some(valor_core::settings::CastOutput {
                audio: !video, video, tuning: 1, preset: 1, ..Default::default()
            });
            let args = hls_args(&input, &out, 0., &plan, &HlsCacheOptions::default(), true);
            let encoded = Command::new(&ffmpeg).args(args).output().unwrap();
            assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
            assert!(crate::manager::cast_ready(&out.join("master.m3u8")));
            let result = Command::new(&ffprobe).args(["-v", "error", "-show_entries", "stream=codec_type",
                "-of", "json"]).arg(out.join("master.m3u8")).output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            let tracks = json["streams"].as_array().unwrap();
            assert_eq!(tracks.len(), 1);
            assert_eq!(tracks[0]["codec_type"], if video { "video" } else { "audio" });
        }
    }

    fn nvenc_1080p_plan() -> CastPlan {
        CastPlan {
            output: None,
            mode: CastRouteMode::HlsTranscode,
            ffmpeg_encoder: "h264_nvenc",
            encoder_label: "NVIDIA (NVENC)".into(),
            reason: String::new(),
            selected_audio_idx: 0,
            source_hdr: false,
            selected_subtitle_idx: None,
            burn_subtitles: false,
            burn_subtitle_background: false,
            external_sub_path: None,
            scale_height: Some(1080),
            max_bitrate_mbps: 0,
            force_sdr: false,
            force_stereo: false,
            normalize_loudness: false,
            audio_copy: true,
            scale_plan: crate::color::ScalePlan::Native,
            peak_nits: 0,
            tonemap_no_zimg: true,
            source_fps: 24.0,
            nvdec: true,
            hevc_hw: true,
            capped: false,
            audio_track_count: 1,
            subtitle_track_count: 0,
        }
    }

    #[test]
    fn single_variant_hls_maps_one_webvtt_track_and_keeps_both_audio_tracks() {
        let mut plan = nvenc_1080p_plan();
        plan.audio_track_count = 2;
        plan.subtitle_track_count = 2;
        for (selection, expected) in [(None, "0:s:0?"), (Some(1), "0:s:1?")] {
            plan.selected_subtitle_idx = selection;
            let args = build_ffmpeg_hls_args(Path::new("in.mkv"), Path::new("out"), 0.0, &plan);
            let maps: Vec<_> = args.windows(2).filter(|w| w[0] == "-map").map(|w| w[1].as_str()).collect();
            assert_eq!(maps, ["0:v:0?", "0:a:0?", "0:a:1?", expected]);
            assert_eq!(arg_after(&args, "-c:s"), Some("webvtt"));
        }
    }

    #[test]
    fn gop_aligns_to_segment_and_no_forced_fps30() {
        // 24fps film, 2s segments -> -g 48 (one keyframe per segment),
        // never the old -g 24 @ forced-30fps (=0.8s GOPs, +30% bytes).
        let mut plan = nvenc_1080p_plan();
        let args = build_ffmpeg_hls_args(Path::new("in.mkv"), Path::new("out"), 0.0, &plan);
        assert_eq!(arg_after(&args, "-g"), Some("48"));
        assert_eq!(arg_after(&args, "-keyint_min"), Some("48"));
        assert_eq!(arg_after(&args, "-sc_threshold"), Some("0"));
        assert_eq!(arg_after(&args, "-hls_time"), Some("2"));
        assert!(!args.iter().any(|a| a.contains("fps=30")), "native fps must be preserved");
        // Quality mode: CQ present, CBR caps absent.
        assert!(args.iter().any(|a| a == "-cq"));
        assert!(!args.iter().any(|a| a == "-b:v" || a == "-maxrate"));
        // NVENC VOD preset, not the webcam ll/p1 pair.
        assert_eq!(arg_after(&args, "-preset"), Some("p4"));
        assert_eq!(arg_after(&args, "-tune"), Some("hq"));

        let mut down = plan.clone();
        down.scale_plan = crate::color::ScalePlan::Down(720);
        let cached = HlsCacheOptions { keep_segments: true, abr_ladder: false, ..Default::default() };
        let build = |p: &CastPlan| build_ffmpeg_hls_args_with_cache(Path::new("in.mp4"), Path::new("out"), 0.0, p, &cached);
        let gpu = build(&down);
        assert_eq!(arg_after(&gpu, "-hwaccel_output_format"), Some("cuda"));
        assert_eq!(arg_after(&gpu, "-vf"), Some("scale_cuda=-2:720:format=nv12"));
        assert!(!gpu.iter().any(|a| a == "-pix_fmt"));
        down.force_sdr = true;
        assert!(!build(&down).iter().any(|a| a == "-hwaccel_output_format"));

        // 25fps PAL -> -g 50.
        plan.source_fps = 25.0;
        let args = build_ffmpeg_hls_args(Path::new("in.mkv"), Path::new("out"), 0.0, &plan);
        assert_eq!(arg_after(&args, "-g"), Some("50"));

        // Share separates the hardware average bitrate from its ceiling.
        plan.capped = true;
        plan.max_bitrate_mbps = 6;
        let args = build_ffmpeg_hls_args(Path::new("in.mkv"), Path::new("out"), 0.0, &plan);
        assert_eq!(arg_after(&args, "-b:v"), Some("4800k"));
        assert_eq!(arg_after(&args, "-maxrate"), Some("6000k"));
        assert!(!args.iter().any(|a| a == "-cq"), "CQ must not stack on capped VBR");

        // Software fallback must not retain GPU flags or auto-size x264.
        plan.ffmpeg_encoder = "libx264";
        let capped = build_ffmpeg_hls_args(Path::new("in.mkv"), Path::new("out"), 0.0, &plan);
        assert_eq!(arg_after(&capped, "-crf"), Some("20"));
        assert_eq!(arg_after(&capped, "-maxrate"), Some("6000k"));
        assert!(!capped.iter().any(|a| a == "-b:v"));
        plan.capped = false;
        let args = build_ffmpeg_hls_args(Path::new("in.mkv"), Path::new("out"), 0.0, &plan);
        let expected = crate::cpu::CpuBudget::local().output_args(1080, None);
        assert_eq!(arg_after(&args, "-preset"), Some(expected[1].as_str()));
        assert!(!args.iter().any(|s| s == "-hwaccel" || s.contains("scale_cuda")));
        assert!(args.windows(2).any(|w| w[0] == "-threads:v" && w[1] == expected[3]));
        assert!(!args.iter().any(|a| a == "zerolatency"));
    }

    #[test]
    fn cpu_selection_is_explicit_or_automatic_without_a_gpu() {
        let mut prefs = CastPreferences::default();
        let mut caps = AvailableEncoders { x264: true, mf: true, ..Default::default() };
        assert_eq!(select_video_encoder(&prefs, &caps).0, "libx264");
        caps.nvenc = true;
        assert_eq!(select_video_encoder(&prefs, &caps).0, "h264_nvenc");
        prefs.preferred_encoder = "CPU".into();
        assert_eq!(select_video_encoder(&prefs, &caps).0, "libx264");
        prefs.preferred_encoder = "qsv".into();
        prefs.force_software_encode = true;
        assert_eq!(select_video_encoder(&prefs, &caps).0, "libx264");
    }

    #[test]
    fn abr_ladder_covers_top_and_hevc_twins() {
        let rungs = abr_ladder_for(1080, true);
        let heights: Vec<u32> = rungs.iter().filter(|r| !r.hevc).map(|r| r.height).collect();
        assert_eq!(heights, vec![1080, 720, 480, 360]);
        // HEVC twins only for >=720p, cheaper than their H.264 siblings.
        let hevc: Vec<&AbrRung> = rungs.iter().filter(|r| r.hevc).collect();
        assert_eq!(hevc.len(), 2);
        assert!(hevc.iter().all(|r| r.video_kbps < 8000));
        // No HEVC hardware -> H.264 only.
        assert!(abr_ladder_for(1080, false).iter().all(|r| !r.hevc));
        // Low top height clamps the ladder.
        assert!(abr_ladder_for(480, false).iter().all(|r| r.height <= 480));
    }

    #[test]
    fn abr_args_use_shared_gop_and_fmp4() {
        let plan = nvenc_1080p_plan();
        let cache = HlsCacheOptions { abr_ladder: true, fmp4: true, keep_segments: true, ..Default::default() };
        let args = build_ffmpeg_hls_args_with_cache(Path::new("in.mkv"), Path::new("out"), 0.0, &plan, &cache);
        assert_eq!(arg_after(&args, "-g:0"), Some("48"));
        assert_eq!(arg_after(&args, "-hls_segment_type"), Some("fmp4"));
        assert!(args.iter().any(|a| a == "-var_stream_map"));
        assert!(args.iter().any(|a| a.contains("seg_%v_%05d.m4s")));
        assert!(args.last().unwrap().ends_with("%v.m3u8"));
        assert!(args.iter().all(|a| !a.contains("{}")));
        assert_eq!(arg_after(&args, "-b:v:0"), Some("6400k"));
        assert_eq!(arg_after(&args, "-maxrate:v:0"), Some("8000k"));
        assert_eq!(arg_after(&args, "-g:5"), Some("48"));
        assert!(arg_after(&args, "-var_stream_map").unwrap().contains("v:1,name:v720,agroup:audio"));
    }
}

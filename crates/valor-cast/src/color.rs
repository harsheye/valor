//! Shared colour / scaling decisions for cast, Valor Share streaming and
//! (via the same enums) local playback guidance.
//!
//! Why a shared module: previously cast ("bt2390, linear, npl=100"),
//! share ("hable"), and the local player (mpv bt.2446a) each tonemapped
//! differently, and none of them knew whether the *target screen* could
//! do HDR. Result: HDR TVs got needlessly washed-out SDR transcodes, and
//! SDR web receivers got raw PQ data that rendered almost black.
//!
//! Policy implemented here:
//!  * Target declares `hdr_capable` (DLNA/HEVC TV = yes-ish, WebReceiver /
//!    browser = no unless it advertises HLS-HDR, AirPlay to Apple TV = yes).
//!  * HDR native + capable target  -> passthrough (DirectPlay / copy, keep
//!    BT.2020 + 10-bit tagging so the TV does its own tonemapping — best).
//!  * HDR native + SDR-only target -> tonemap to BT.709 SDR8 using Hable.
//!  * SDR target accepts VP9/AV1 etc via the usual transcode path.
//!  * Scaling: downscale with a cheap filter; upscale ONLY when the target
//!    panel is larger AND the gain is >1.25× (receiver-side scaling on a TV
//!    is almost always better than server-side upscale — it saves bandwidth
//!    and CPU). Upscale uses lanczos on the encode path when explicitly
//!    requested by prefs; share-stream never upscales.

use crate::probe::SourceProbe;
use crate::CastProtocol;

/// What the receiving screen can actually display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenCaps {
    /// Panel accepts HDR10/PQ over this protocol (HEVC main10 tolerated).
    pub hdr_capable: bool,
    /// Max recommended output height (0 = unknown / native).
    pub max_height: u32,
    /// Browser/WebReceiver: no HEVC-10bit guarantee, always SDR/H.264.
    pub needs_sdr_h264: bool,
}

impl ScreenCaps {
    pub fn for_protocol(protocol: CastProtocol) -> Self {
        match protocol {
            CastProtocol::Dlna => Self { hdr_capable: true, max_height: 0, needs_sdr_h264: false },
            CastProtocol::Chromecast => Self { hdr_capable: true, max_height: 0, needs_sdr_h264: false },
            CastProtocol::Roku => Self { hdr_capable: false, max_height: 1080, needs_sdr_h264: false },
            CastProtocol::AirPlay => Self { hdr_capable: true, max_height: 0, needs_sdr_h264: false },
            CastProtocol::WebReceiver => Self { hdr_capable: false, max_height: 1080, needs_sdr_h264: true },
        }
    }

    /// Web browsers / share-stream clients: treat as SDR unless proven HDR.
    pub fn sdr_browser() -> Self {
        Self { hdr_capable: false, max_height: 1080, needs_sdr_h264: true }
    }
}

/// Resolution decision for one transcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalePlan {
    /// Keep native resolution (direct copy / no scale filter).
    Native,
    /// Downscale to this height (even, aspect preserved by `scale=-2:h`).
    Down(u32),
    /// Upscale to this height (explicit user request only).
    Up(u32),
}

impl ScalePlan {
    pub fn target_height(self, src_height: u32) -> u32 {
        match self {
            ScalePlan::Native => src_height,
            ScalePlan::Down(h) | ScalePlan::Up(h) => h,
        }
    }

    pub fn is_none(self) -> bool {
        matches!(self, ScalePlan::Native)
    }

    /// ffmpeg `scale` filter fragment (without the tonemap chain).
    pub fn ffmpeg_filter(self) -> Option<String> {
        match self {
            ScalePlan::Native => None,
            // Downscale: fast_bilinear is 3-4× cheaper than bicubic and
            // clean for ≥2× reductions. For mild downscales the aliasing
            // difference is invisible on a cast target.
            ScalePlan::Down(h) => Some(format!("scale=-2:{h}:flags=fast_bilinear")),
            // Upscale: lanczos when we must (explicit request). Still on CPU
            // frames only — callers must not combine with hwdownload paths.
            ScalePlan::Up(h) => Some(format!("scale=-2:{h}:flags=lanczos")),
        }
    }
}

/// Decide scaling given source height, user cap, screen cap, and whether
/// upscaling is allowed at all. Upscale is capped at 2× to avoid wasting
/// bitrate turning 480p into 4K mush.
pub fn decide_scale(
    src_height: u32,
    user_max_height: u32,
    caps: ScreenCaps,
    allow_upscale_to: u32,
) -> ScalePlan {
    if src_height == 0 {
        return ScalePlan::Native;
    }
    let mut cap = u32::MAX;
    if user_max_height > 0 {
        cap = cap.min(user_max_height);
    }
    if caps.max_height > 0 {
        cap = cap.min(caps.max_height);
    }
    if src_height > cap {
        return ScalePlan::Down(cap);
    }
    if allow_upscale_to > src_height && allow_upscale_to <= src_height.saturating_mul(2) {
        return ScalePlan::Up(allow_upscale_to);
    }
    ScalePlan::Native
}

/// HDR -> SDR tonemap filter chain (CPU frames, zimg).
/// `peak_nits` 0 = unknown → assume a 1000-nit HDR10 master (most common).
/// Output is always BT.709 limited-range yuv420p8, tagged correctly, so
/// dumb receivers don't crush blacks (the old chain missed range tagging).
pub fn hdr_to_sdr_filter(peak_nits: u32) -> String {
    tonemap_scaled(peak_nits, ScalePlan::Native)
}

/// Fuse downsizing and conversion into zscale so that the expensive float
/// tone mapper processes the requested size, even for a 4K input.
pub fn tonemap_scaled(peak_nits: u32, scale: ScalePlan) -> String {
    let peak = if (100..=10000).contains(&peak_nits) { peak_nits as f64 / 100.0 } else { 10.0 };
    let resize = match scale {
        ScalePlan::Native => String::new(),
        ScalePlan::Down(h) => format!("w=-2:h={h}:filter=bilinear:"),
        ScalePlan::Up(h) => format!("w=-2:h={h}:filter=lanczos:"),
    };
    format!("zscale={resize}t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0:peak={peak},zscale=t=bt709:m=bt709:r=tv,format=yuv420p")
}

/// Approximate fallback for FFmpeg builds without zimg.
pub fn hdr_to_sdr_filter_no_zimg() -> &'static str {
    "format=gbrpf32le,tonemap=tonemap=hable:desat=0,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709"
}

/// Decide whether this stream must be tonemapped to SDR.
pub fn needs_tonemap(probe: &SourceProbe, caps: ScreenCaps, force_sdr: bool) -> bool {
    let is_hdr = probe.video.as_ref().is_some_and(|v| v.is_hdr);
    if !is_hdr {
        return false;
    }
    if force_sdr {
        return true;
    }
    !caps.hdr_capable || caps.needs_sdr_h264
}

/// Source peak nits for tonemap tuning (0 = unknown).
pub fn source_peak_nits(probe: &SourceProbe) -> u32 {
    probe.video.as_ref().map(|v| v.peak_nits).unwrap_or(0)
}

/// True when the source is 10-bit (needs care: forcing yuv420p8 without
/// tonemapping crushes HDR; with tonemapping 8-bit SDR out is correct).
pub fn source_is_10bit(probe: &SourceProbe) -> bool {
    probe.video.as_ref().is_some_and(|v| {
        v.is_hdr
            || v.pix_fmt.contains("10le")
            || v.pix_fmt.contains("10be")
            || v.pix_fmt.contains("p010")
            || v.pix_fmt.contains("p10")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::VideoStreamInfo;
    use std::path::PathBuf;

    fn hdr_probe(peak: u32) -> SourceProbe {
        SourceProbe {
            path: PathBuf::from("m.mkv"),
            container: "mkv".into(),
            duration_secs: 100.0,
            size_bytes: 0,
            total_bitrate_bps: 0,
            video: Some(VideoStreamInfo {
                index: 0,
                codec: "hevc".into(),
                width: 3840,
                height: 2160,
                fps: 24.0,
                bitrate_bps: 0,
                is_hdr: true,
                color_trc: "smpte2084".into(),
                pix_fmt: "yuv420p10le".into(),
                color_primaries: "bt2020".into(),
                color_range: "tv".into(),
                dolby_vision_profile: 0,
                peak_nits: peak,
            }),
            audio_channels: vec![], dv_compatibility_id: None, hdr10_plus: false,
            audio_tracks: vec![],
            subtitle_tracks: vec![],
        }
    }

    #[test]
    fn hdr_tv_gets_passthrough_sdr_browser_gets_tonemap() {
        let p = hdr_probe(1000);
        assert!(!needs_tonemap(&p, ScreenCaps::for_protocol(CastProtocol::Dlna), false));
        assert!(needs_tonemap(&p, ScreenCaps::sdr_browser(), false));
        assert!(needs_tonemap(&p, ScreenCaps::for_protocol(CastProtocol::Dlna), true));
    }

    #[test]
    fn scaling_never_upscales_unless_asked_and_capped() {
        let caps = ScreenCaps::for_protocol(CastProtocol::Dlna);
        assert_eq!(decide_scale(2160, 1080, caps, 0), ScalePlan::Down(1080));
        assert_eq!(decide_scale(720, 1080, caps, 0), ScalePlan::Native);
        assert_eq!(decide_scale(720, 1080, caps, 1080), ScalePlan::Up(1080));
        // 480 -> 2160 would be 4.5x: refused, stay native (receiver scales)
        assert_eq!(decide_scale(480, 0, caps, 2160), ScalePlan::Native);
    }
}


use crate::probe::SourceProbe;
use crate::CastProtocol;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenCaps {
    pub hdr_capable: bool,
    pub max_height: u32,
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

    pub fn sdr_browser() -> Self {
        Self { hdr_capable: false, max_height: 1080, needs_sdr_h264: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalePlan {
    Native,
    Down(u32),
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

    pub fn ffmpeg_filter(self) -> Option<String> {
        match self {
            ScalePlan::Native => None,
            ScalePlan::Down(h) => Some(format!("scale=-2:{h}:flags=fast_bilinear")),
            ScalePlan::Up(h) => Some(format!("scale=-2:{h}:flags=lanczos")),
        }
    }
}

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

pub fn hdr_to_sdr_filter(peak_nits: u32) -> String {
    tonemap_scaled(peak_nits, ScalePlan::Native)
}

pub fn tonemap_scaled(peak_nits: u32, scale: ScalePlan) -> String {
    let peak = if (100..=10000).contains(&peak_nits) { peak_nits as f64 / 100.0 } else { 10.0 };
    let resize = match scale {
        ScalePlan::Native => String::new(),
        ScalePlan::Down(h) => format!("w=-2:h={h}:filter=bilinear:"),
        ScalePlan::Up(h) => format!("w=-2:h={h}:filter=lanczos:"),
    };
    format!("zscale={resize}t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0:peak={peak},zscale=t=bt709:m=bt709:r=tv,format=yuv420p")
}

pub fn hdr_to_sdr_filter_no_zimg() -> &'static str {
    "format=gbrpf32le,tonemap=tonemap=hable:desat=0,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709"
}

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

pub fn source_peak_nits(probe: &SourceProbe) -> u32 {
    probe.video.as_ref().map(|v| v.peak_nits).unwrap_or(0)
}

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
        assert_eq!(decide_scale(480, 0, caps, 2160), ScalePlan::Native);
    }
}

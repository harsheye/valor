
use crate::CastTrackInfo;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock},
    time::UNIX_EPOCH,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VideoStreamInfo {
    pub index: usize,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub bitrate_bps: u64,
    pub is_hdr: bool,
    pub color_trc: String,
    pub pix_fmt: String,
    /// BT.2020 primaries = wide-gamut HDR-style source even when trc is odd.
    #[serde(default)]
    pub color_primaries: String,
    /// Full vs limited range matters for correct black levels after conversion.
    #[serde(default)]
    pub color_range: String,
    /// Dolby Vision profile (0 = none / not signalled).
    #[serde(default)]
    pub dolby_vision_profile: u32,
    /// Peak mastering-display luminance in nits (0 = unknown).
    #[serde(default)]
    pub peak_nits: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceProbe {
    pub path: PathBuf,
    pub container: String,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub total_bitrate_bps: u64,
    pub video: Option<VideoStreamInfo>,
    /// Channel counts in audio stream order. Zero means unknown.
    #[serde(default)]
    pub audio_channels: Vec<u32>,
    #[serde(default)]
    pub dv_compatibility_id: Option<u32>,
    #[serde(default)]
    pub hdr10_plus: bool,
    pub audio_tracks: Vec<CastTrackInfo>,
    pub subtitle_tracks: Vec<CastTrackInfo>,
}

type ProbeCache = HashMap<(PathBuf, u64, u128), Arc<OnceLock<SourceProbe>>>;
static PROBE_CACHE: OnceLock<Mutex<ProbeCache>> = OnceLock::new();

static BINARY_CACHE: OnceLock<Mutex<HashMap<String, Option<PathBuf>>>> = OnceLock::new();

pub fn find_binary(name: &str) -> Option<PathBuf> {
    // Filesystem + PATH scan on every call was surprisingly hot: plan_cast_route,
    // every subtitle fetch, every transcode start all re-stat'ed PATH dirs.
    // Cache the resolved path for the process lifetime (binaries don't move
    // mid-session in any way that matters here).
    let cache = BINARY_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().get(name) {
        return hit.clone();
    }
    let resolved = find_binary_uncached(name);
    cache.lock().insert(name.to_string(), resolved.clone());
    resolved
}

fn find_binary_uncached(name: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let cand = dir.join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
            let nested = dir.join("tools").join(&exe_name);
            if nested.is_file() {
                return Some(nested);
            }
        }
    }

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    #[cfg(windows)]
    {
        for extra in [
            r"C:\Program Files\Free Download Manager",
            r"C:\ffmpeg\bin",
            r"C:\Program Files\ffmpeg\bin",
        ] {
            let cand = Path::new(extra).join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    // macOS: Homebrew (Apple Silicon /opt/homebrew, Intel /usr/local) and
    // the app-bundle Contents/MacOS + Resources/tools locations. Without
    // this, a bundled .app on Apple Silicon finds no ffmpeg at all.
    #[cfg(target_os = "macos")]
    {
        for extra in [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/opt/homebrew/opt/ffmpeg/bin",
        ] {
            let cand = Path::new(extra).join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
        if let Ok(cur) = std::env::current_exe() {
            // .../Valor.app/Contents/MacOS/valor -> .../Resources/tools/<bin>
            if let Some(contents) = cur.parent().and_then(|p| p.parent()) {
                for cand in [
                    contents.join("Resources").join("tools").join(&exe_name),
                    contents.join("MacOS").join(&exe_name),
                    contents.join("Frameworks").join(&exe_name),
                ] {
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for extra in ["/usr/bin", "/usr/local/bin", "/snap/bin"] {
            let cand = Path::new(extra).join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn probe_media(path: &Path, fallback_duration: f64, fallback_tracks: &[CastTrackInfo]) -> SourceProbe {
    let meta = std::fs::metadata(path).ok();
    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    let cache = PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (path.to_path_buf(), size_bytes, mtime);
    // A detail request and playback commonly arrive together. Share one
    // ffprobe run for this version of the file, without blocking other files.
    let cell = {
        let mut guard = cache.lock();
        if guard.len() >= 256 && !guard.contains_key(&key) {
            if let Some(old) = guard.iter().find(|(_, v)| v.get().is_some()).map(|(k, _)| k.clone()) {
                guard.remove(&old);
            }
        }
        guard.entry(key).or_default().clone()
    };
    cell.get_or_init(|| {
        // Serialize probes on one mount without holding the global metadata cache lock.
        static LANES: OnceLock<[Mutex<()>;32]>=OnceLock::new();
        let mut components=path.components();
        let source=components.find(|p|p.as_os_str()=="mounts" || p.as_os_str()=="Volumes")
            .and_then(|_|components.next()).map(|c|c.as_os_str());
        let _permit=source.map(|name|{
            use std::hash::{Hash,Hasher};
            let mut h=std::collections::hash_map::DefaultHasher::new();
            name.hash(&mut h);
            LANES.get_or_init(Default::default)[h.finish() as usize%32].lock()
        });
        probe_uncached(path, size_bytes, fallback_duration, fallback_tracks)
    }).clone()
}

fn probe_uncached(path: &Path, size_bytes: u64, fallback_duration: f64, fallback_tracks: &[CastTrackInfo]) -> SourceProbe {
    let mut probe = if let Some(ffprobe) = find_binary("ffprobe") {
        run_ffprobe(&ffprobe, path, size_bytes)
    } else {
        None
    }
    .unwrap_or_else(|| fallback_probe(path, size_bytes, fallback_duration, fallback_tracks));

    let mut ext_idx = probe.subtitle_tracks.len();
    for ext_sub in find_sidecar_subtitles(path) {
        let lang = ext_sub
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit('.').next())
            .filter(|s| s.len() <= 5)
            .unwrap_or("und")
            .to_string();
        let codec = ext_sub
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("srt")
            .to_ascii_lowercase();
        let title = ext_sub
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "External".into());
        probe.subtitle_tracks.push(CastTrackInfo {
            index: ext_idx,
            kind: "sub".into(),
            language: lang,
            title,
            codec,
            is_image: false,
            external_path: Some(ext_sub),
        });
        ext_idx += 1;
    }

    probe
}

fn run_ffprobe(ffprobe: &Path, path: &Path, size_bytes: u64) -> Option<SourceProbe> {
    let mut cmd = Command::new(ffprobe);
    cmd.args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams"]);
    cmd.arg(path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_ffprobe_json(path, size_bytes, &String::from_utf8_lossy(&output.stdout))
}

pub(crate) fn parse_ffprobe_json(path: &Path, size_bytes: u64, json_str: &str) -> Option<SourceProbe> {
    let root: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let fmt = root.get("format");
    let duration_secs = fmt
        .and_then(|f| f.get("duration"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let total_bitrate_bps = fmt
        .and_then(|f| f.get("bit_rate"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let container = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();

    let mut video: Option<VideoStreamInfo> = None;
    let mut audio_channels = Vec::new();
    let mut dv_compatibility_id = None;
    let mut hdr10_plus = false;
    let mut audio_tracks = Vec::new();
    let mut subtitle_tracks = Vec::new();
    let mut audio_ord = 0usize;
    let mut sub_ord = 0usize;

    if let Some(streams) = root.get("streams").and_then(|s| s.as_array()) {
        for stream in streams {
            let ctype = stream
                .get("codec_type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let codec = stream
                .get("codec_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let stream_idx = stream.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let tags = stream.get("tags");
            let lang = tags
                .and_then(|t| t.get("language"))
                .and_then(|v| v.as_str())
                .unwrap_or("und")
                .to_string();
            let title = tags
                .and_then(|t| t.get("title"))
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("{} Track {}", ctype.to_uppercase(), stream_idx));

            match ctype {
                "video" if video.is_none() => {
                    let width = stream.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let height = stream.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let bitrate_bps = stream
                        .get("bit_rate")
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(total_bitrate_bps);
                    let color_trc = stream
                        .get("color_transfer")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let color_primaries = stream
                        .get("color_primaries")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let color_range = stream
                        .get("color_range")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let pix_fmt = stream
                        .get("pix_fmt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    // HDR if: PQ/HLG transfer, BT.2020 primaries at 10-bit,
                    // or Dolby Vision side data. Catches files whose trc tag
                    // is missing but which are clearly HDR10 masters.
                    let is_10bit = pix_fmt.contains("10le")
                        || pix_fmt.contains("10be")
                        || pix_fmt.contains("p010")
                        || pix_fmt.contains("p10");
                    let mut dolby_vision_profile = 0;
                    let mut has_dovi = false;
                    for side in stream["side_data_list"].as_array().into_iter().flatten() {
                        let kind = side["side_data_type"].as_str().unwrap_or("").to_ascii_lowercase();
                        hdr10_plus |= kind.contains("hdr10+") || kind.contains("2094-40");
                        if kind.contains("dovi") || kind.contains("dolby vision") || side.get("dv_profile").is_some() {
                            has_dovi = true;
                            let field = |key: &str| side[key].as_u64().and_then(|v| u32::try_from(v).ok())
                                .or_else(||side[key].as_str()?.parse().ok());
                            dolby_vision_profile = field("dv_profile").unwrap_or(0);
                            dv_compatibility_id = field("dv_bl_signal_compatibility_id");
                        }
                    }
                    let is_hdr = matches!(color_trc.as_str(), "smpte2084" | "arib-std-b67")
                        || has_dovi
                        || (color_primaries == "bt2020" && is_10bit);
                    let peak_nits = parse_mastering_peak_nits(stream);
                    let fps = stream
                        .get("avg_frame_rate")
                        .and_then(|v| v.as_str())
                        .and_then(parse_rate)
                        .unwrap_or(24.0);
                    video = Some(VideoStreamInfo {
                        index: stream_idx,
                        codec,
                        width,
                        height,
                        fps,
                        bitrate_bps,
                        is_hdr,
                        color_trc,
                        pix_fmt,
                        color_primaries,
                        color_range,
                        dolby_vision_profile,
                        peak_nits,
                    });
                }
                "audio" => {
                    audio_channels.push(stream["channels"].as_u64().unwrap_or(0) as u32);
                    audio_tracks.push(CastTrackInfo {
                        index: audio_ord,
                        kind: "audio".into(),
                        language: lang,
                        title,
                        codec,
                        is_image: false,
                        external_path: None,
                    });
                    audio_ord += 1;
                }
                "subtitle" => {
                    let is_image = matches!(
                        codec.as_str(),
                        "hdmv_pgs_subtitle" | "pgssub" | "dvd_subtitle" | "dvb_subtitle" | "xsub"
                    );
                    subtitle_tracks.push(CastTrackInfo {
                        index: sub_ord,
                        kind: "sub".into(),
                        language: lang,
                        title,
                        codec,
                        is_image,
                        external_path: None,
                    });
                    sub_ord += 1;
                }
                _ => {}
            }
        }
    }

    Some(SourceProbe {
        path: path.to_path_buf(),
        container,
        duration_secs,
        size_bytes,
        total_bitrate_bps,
        video,
        audio_channels,
        dv_compatibility_id,
        hdr10_plus,
        audio_tracks,
        subtitle_tracks,
    })
}

fn parse_rate(rate: &str) -> Option<f64> {
    let (num, den) = rate.split_once('/')?;
    let n: f64 = num.parse().ok()?;
    let d: f64 = den.parse().ok()?;
    if d > 0.0 { Some(n / d) } else { None }
}

/// Best-effort mastering-display peak from ffprobe side_data (max_luminance
/// is in 0.0001 cd/m² units per SMPTE ST 2086). Returns 0 when unknown —
/// callers must not treat 0 as "0 nits".
fn parse_mastering_peak_nits(stream: &serde_json::Value) -> u32 {
    let Some(arr) = stream.get("side_data_list").and_then(|v| v.as_array()) else {
        return 0;
    };
    for sd in arr {
        let t = sd
            .get("side_data_type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !t.contains("mastering") && !t.contains("content_light") {
            continue;
        }
        // ffprobe exposes max_luminance as a string like "10000000" (×1e-4 nit)
        // or as max_content_light_level in nit-like units; try both.
        for key in ["max_luminance", "max_content_light_level", "max_cll"] {
            if let Some(v) = sd.get(key) {
                let raw = v
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| v.as_f64())
                    .unwrap_or(0.0);
                if raw > 10_000.0 {
                    // stored ×10⁴ → nits
                    return (raw / 10_000.0).round() as u32;
                }
                if raw >= 50.0 {
                    return raw.round() as u32;
                }
            }
        }
    }
    0
}

fn fallback_probe(
    path: &Path,
    size_bytes: u64,
    fallback_duration: f64,
    fallback_tracks: &[CastTrackInfo],
) -> SourceProbe {
    let container = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let audio_tracks = fallback_tracks
        .iter()
        .filter(|t| t.kind == "audio")
        .cloned()
        .collect();
    let subtitle_tracks = fallback_tracks
        .iter()
        .filter(|t| t.kind == "sub")
        .cloned()
        .collect();
    SourceProbe {
        path: path.to_path_buf(),
        container,
        duration_secs: fallback_duration,
        size_bytes,
        total_bitrate_bps: if fallback_duration > 0.0 {
            ((size_bytes as f64 * 8.0) / fallback_duration) as u64
        } else {
            0
        },
        video: None,
        audio_channels: vec![], dv_compatibility_id: None, hdr10_plus: false,
        audio_tracks,
        subtitle_tracks,
    }
}

pub fn find_sidecar_subtitles(media_path: &Path) -> Vec<PathBuf> {
    let Some(parent) = media_path.parent() else {
        return Vec::new();
    };
    let Some(stem) = media_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let stem_low = stem.to_ascii_lowercase();
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !matches!(ext.to_ascii_lowercase().as_str(), "srt" | "vtt" | "ass" | "ssa") {
                continue;
            }
            let fname = p
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if fname == stem_low || fname.starts_with(&format!("{stem_low}.")) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dovi_and_surround_without_guessing_profile_five() {
        for profile in [0, 5, 7, 8] {
            let input = serde_json::json!({"streams":[
                {"codec_type":"video","codec_name":"hevc","side_data_list":[
                    {"side_data_type":"DOVI configuration record","dv_profile":profile,"dv_bl_signal_compatibility_id":1}]},
                {"codec_type":"audio","codec_name":"truehd","channels":8}]});
            let probe = parse_ffprobe_json(Path::new("test.mkv"), 1, &input.to_string()).unwrap();
            assert_eq!(probe.video.unwrap().dolby_vision_profile, profile);
            assert_eq!(probe.audio_channels, [8]);
            assert_eq!(probe.dv_compatibility_id, Some(1));
        }
    }
    #[test]
    fn parses_ffprobe_streams() {
        let json = r#"{
            "format": { "duration": "125.5", "bit_rate": "6000000" },
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "hevc", "width": 3840, "height": 2160, "color_transfer": "smpte2084", "pix_fmt": "yuv420p10le", "avg_frame_rate": "24000/1001" },
                { "index": 1, "codec_type": "audio", "codec_name": "dts", "tags": { "language": "eng", "title": "English DTS" } },
                { "index": 2, "codec_type": "subtitle", "codec_name": "hdmv_pgs_subtitle", "tags": { "language": "eng", "title": "PGS" } }
            ]
        }"#;
        let p = parse_ffprobe_json(Path::new("movie.mkv"), 1024, json).unwrap();
        let v = p.video.unwrap();
        assert_eq!(v.codec, "hevc");
        assert!(v.is_hdr);
        assert_eq!(p.audio_tracks.len(), 1);
        assert_eq!(p.subtitle_tracks[0].is_image, true);
    }
}


use crate::CastTrackInfo;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceProbe {
    pub path: PathBuf,
    pub container: String,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub total_bitrate_bps: u64,
    pub video: Option<VideoStreamInfo>,
    pub audio_tracks: Vec<CastTrackInfo>,
    pub subtitle_tracks: Vec<CastTrackInfo>,
}

static PROBE_CACHE: OnceLock<Mutex<HashMap<(PathBuf, u64, u64), SourceProbe>>> = OnceLock::new();

pub fn find_binary(name: &str) -> Option<PathBuf> {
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
    None
}

pub fn probe_media(path: &Path, fallback_duration: f64, fallback_tracks: &[CastTrackInfo]) -> SourceProbe {
    let meta = std::fs::metadata(path).ok();
    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let cache = PROBE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (path.to_path_buf(), size_bytes, mtime);
    if let Some(cached) = cache.lock().get(&key).cloned() {
        return cached;
    }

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

    cache.lock().insert(key, probe.clone());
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
                    let pix_fmt = stream
                        .get("pix_fmt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let is_hdr = matches!(color_trc.as_str(), "smpte2084" | "arib-std-b67");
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
                    });
                }
                "audio" => {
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

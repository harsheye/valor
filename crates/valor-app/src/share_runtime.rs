use super::*;
use std::time::Instant;

/// Only active encoding time counts. Suspend/resume and initialization
/// should not turn a fast adapter into a slow one.
#[derive(Default)]
pub(super) struct Pace {
    baseline: Option<(Instant, f64)>,
    pub slow: bool,
    pub rate: f64,
}

impl Pace {
    pub fn sample(&mut self, now: Instant, frontier: f64, paused: bool) {
        if paused || frontier <= 0.0 {
            *self = Self::default();
            return;
        }
        let (at, previous) = *self.baseline.get_or_insert((now, frontier));
        let seconds = now.saturating_duration_since(at).as_secs_f64();
        if seconds < 4.0 {
            return;
        }
        self.baseline = Some((now, frontier));
        if seconds > 10.0 || frontier < previous {
            self.slow = false;
            self.rate = 0.0;
            return;
        }
        self.rate = (frontier - previous) / seconds;
        self.slow = self.rate < if self.slow { 1.12 } else { 0.92 };
    }
}

pub(super) fn select(
    caps: &valor_cast::AvailableEncoders,
    load: impl Fn(&str) -> (usize, bool),
    cpu_free: bool,
) -> Option<&'static str> {
    let devices = [
        ("h264_nvenc", caps.nvenc),
        ("h264_qsv", caps.qsv),
        ("h264_amf", caps.amf),
        ("h264_videotoolbox", caps.videotoolbox),
    ];
    // One ABR session may represent several hardware encoding contexts.
    let (name, (contexts, slow)) = devices
        .into_iter()
        .filter(|(_, ok)| *ok)
        .map(|(name, _)| (name, load(name)))
        .min_by_key(|(_, (n, slow))| (*slow, *n))?;
    if (slow || contexts >= 6) && caps.x264 && cpu_free {
        Some("libx264")
    } else {
        Some(name)
    }
}

pub(super) fn schedule(
    plan: &mut valor_cast::CastPlan,
    caps: &valor_cast::AvailableEncoders,
    map: &HashMap<String, ShareHlsSession>,
    cpu_free: bool,
) {
    if plan.mode != valor_cast::CastRouteMode::HlsTranscode {
        return;
    }
    let load = |name: &str| {
        let mut contexts = 0;
        let mut slow = false;
        for s in map.values().filter(|s| s.encoder == name) {
            let progress = s.handle.progress.lock();
            if progress.finished {
                continue;
            }
            contexts += s.contexts;
            slow |= s.pace.slow && !progress.throttled;
        }
        (contexts, slow)
    };
    if let Some(name) = select(caps, load, cpu_free) {
        plan.ffmpeg_encoder = name;
        if name != "h264_nvenc" {
            plan.nvdec = false;
            plan.hevc_hw = false;
        }
    }
}

// File names contain a digest of the source version and encoding policy.
// They never grant HTTP access. Reopening requires the normal authorization
// check and a fresh random session URL. Only complete zero-based TS output
// with an intact playlist is eligible for cross-process reuse.
pub(super) fn key(path: &Path, fp: &str, profile: &str) -> Option<String> {
    let meta = path.metadata().ok()?;
    let stamp = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let data = format!("v2/{path:?}/{fp}/{}/{stamp}/{profile}", meta.len());
    Some(hex::encode(
        ring::digest::digest(&ring::digest::SHA256, data.as_bytes()).as_ref(),
    ))
}

#[derive(Default)]
pub(super) struct Archives {
    dirs: std::sync::OnceLock<Mutex<HashMap<String, PathBuf>>>,
}

impl Archives {
    pub fn find(&self, root: &Path, key: &str) -> Option<PathBuf> {
        let dirs = self.dirs.get_or_init(|| {
            let mut map = HashMap::new();
            if let Ok(entries) = std::fs::read_dir(root) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let Some((hash, id)) = name.to_str().and_then(|n| n.split_once('_')) else {
                        continue;
                    };
                    if hash.len() == 64
                        && id.len() == 32
                        && entry.file_type().is_ok_and(|t| t.is_dir())
                    {
                        let path = entry.path();
                        if path.join("master.m3u8").is_file() {
                            map.insert(hash.to_owned(), path);
                        }
                    }
                }
            }
            Mutex::new(map)
        });
        dirs.lock().remove(key)
    }

    pub fn remember(&self, session: &ShareHlsSession) {
        if !session.handle.progress.lock().finished {
            return;
        }
        if let Some((hash, _)) = session
            .dir
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.split_once('_'))
        {
            if let Some(dirs) = self.dirs.get() {
                let mut map = dirs.lock();
                if map.len() < 4096 {
                    map.insert(hash.to_owned(), session.dir.clone());
                }
            }
        }
    }
}

pub(super) fn valid(dir: &Path, duration: f64) -> bool {
    if !duration.is_finite() || duration <= 0.0 {
        return false;
    }
    let path = dir.join("master.m3u8");
    if !path.metadata().is_ok_and(|m| m.len() < 8 * 1024 * 1024) {
        return false;
    }
    let Ok(playlist) = std::fs::read_to_string(path) else {
        return false;
    };
    if !playlist.starts_with("#EXTM3U") || !playlist.trim_end().ends_with("#EXT-X-ENDLIST") {
        return false;
    }
    let mut seconds = 0.0;
    let mut segments = 0;
    let mut pending = false;
    for line in playlist.lines() {
        if let Some(ext) = line.strip_prefix("#EXTINF:") {
            let Some(length) = ext.split(',').next().and_then(|t| t.parse::<f64>().ok()) else {
                return false;
            };
            if pending || !length.is_finite() || length <= 0.0 {
                return false;
            }
            seconds += length;
            pending = true;
        } else if !line.starts_with('#') && !line.is_empty() {
            if !pending
                || line != format!("seg_{segments:05}.ts")
                || !dir
                    .join(line)
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > 0 && m.len() % 188 == 0)
            {
                return false;
            }
            segments += 1;
            pending = false;
        } else if line.contains("URI=") {
            return false;
        }
    }
    !pending && segments > 0 && (seconds - duration).abs() < 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_or_changed_media_cannot_hit_the_disk_cache() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let playlist = root.join("master.m3u8");
        let file = root.join("seg_00000.ts");
        let body = "#EXTM3U\n#EXTINF:2,\nseg_00000.ts\n";
        std::fs::write(&playlist, body).unwrap();
        assert!(!valid(root, 2.0));
        std::fs::write(&playlist, format!("{body}#EXT-X-ENDLIST\n")).unwrap();
        assert!(!valid(root, 2.0));
        std::fs::write(&file, [0; 188]).unwrap();
        assert!(valid(root, 2.0));
        assert!(!valid(root, 6.0));
        let previous = key(&file, "test", "original").unwrap();
        assert_ne!(previous, key(&file, "test", "changed").unwrap());
        std::fs::write(&file, [0; 187]).unwrap();
        assert!(!valid(root, 2.0));
        assert_ne!(previous, key(&file, "test", "original").unwrap());
    }

    #[test]
    fn dispatch_avoids_slow_devices_and_preserves_cpu_budget() {
        let caps = valor_cast::AvailableEncoders {
            nvenc: true,
            qsv: true,
            x264: true,
            ..Default::default()
        };
        assert_eq!(
            select(
                &caps,
                |name| (usize::from(name == "h264_nvenc"), false),
                true
            ),
            Some("h264_qsv")
        );
        assert_eq!(select(&caps, |_| (1, true), true), Some("libx264"));
        assert_eq!(select(&caps, |_| (1, true), false), Some("h264_nvenc"));
        let mut pace = Pace::default();
        let start = Instant::now();
        pace.sample(start, 1.0, false);
        pace.sample(start + Duration::from_secs(5), 4.0, false);
        assert!(pace.slow);
        pace.sample(start + Duration::from_secs(10), 9.1, false);
        assert!(pace.slow);
        pace.sample(start + Duration::from_secs(15), 17.0, false);
        assert!(!pace.slow);
        pace.sample(start + Duration::from_secs(20), 17.0, true);
        assert!(!pace.slow);
    }
}

pub(super) fn independent_at(dir: &Path, offset: f64) -> Option<f64> {
    let Ok(text) = std::fs::read_to_string(dir.join("master.m3u8")) else {
        return None;
    };
    if !text.lines().any(|s| s == "#EXT-X-INDEPENDENT-SEGMENTS") {
        return None;
    }
    let mut end = 0.;
    for (idx, line) in text
        .lines()
        .filter_map(|l| l.strip_prefix("#EXTINF:"))
        .enumerate()
    {
        let Some(len) = line
            .split(',')
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.)
        else {
            return None;
        };
        end += len;
        if offset < end {
            let name = format!("seg_{idx:05}.ts");
            return (text.lines().any(|s| s == name)
                && dir
                    .join(name)
                    .metadata()
                    .is_ok_and(|m| m.len() >= 188 && m.len() % 188 == 0))
            .then_some(end);
        }
    }
    None
}

pub(super) fn clear_interrupted(root: &Path, live: impl Fn(&Path) -> bool) {
    let Ok(files) = std::fs::read_dir(root) else {
        return;
    };
    for file in files.flatten() {
        if !file.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = file.path();
        let name = file.file_name();
        let name = name.to_string_lossy();
        let transient = name.starts_with("transient-");
        let archive = name.split_once('_').is_some_and(|(key, id)| {
            key.len() == 64
                && id.len() == 32
                && key.bytes().chain(id.bytes()).all(|b| b.is_ascii_hexdigit())
        });
        if (!transient && !archive) || live(&path) {
            continue;
        }
        if transient
            || !std::fs::read_to_string(path.join("master.m3u8"))
                .is_ok_and(|t| t.trim_end().ends_with("#EXT-X-ENDLIST"))
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

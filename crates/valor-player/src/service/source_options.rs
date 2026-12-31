use libmpv2::Mpv;
use std::path::Path;
use valor_core::settings::PlaybackSource;

pub(super) fn directed_srt(path: &Path, direction: u8) -> std::io::Result<Option<tempfile::NamedTempFile>> {
    use std::io::{Read, Write};
    let mark = match direction {
        1 => '\u{200e}',
        2 => '\u{200f}',
        _ => return Ok(None),
    };
    if !path.is_absolute() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("srt"))
        || path.to_string_lossy().starts_with(r"\\") || path.to_string_lossy().starts_with("//") {
        return Ok(None);
    }
    const LIMIT: u64 = 2 * 1024 * 1024;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > LIMIT { return Err(std::io::ErrorKind::InvalidInput.into()); }
    let mut input = String::new();
    std::fs::File::open(path)?.take(LIMIT + 1).read_to_string(&mut input)?;
    if input.len() as u64 > LIMIT || input.contains('\0') { return Err(std::io::ErrorKind::InvalidData.into()); }
    let mut output = String::with_capacity(input.len());
    let mut cue = false;
    for line in input.split_inclusive('\n') {
        if line.trim().is_empty() {
            cue = false;
        } else if cue {
            output.push(mark);
        } else if line.contains("-->") {
            cue = true;
        }
        output.push_str(line);
    }
    let mut file = tempfile::Builder::new().suffix(".srt").tempfile()?;
    file.write_all(output.as_bytes())?;
    Ok(Some(file))
}

#[test]
fn vlc_srt_direction_preserves_cues_and_original() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.srt");
    let timing = "1\r\n00:00:01,000 --> 00:00:03,000\r\n";
    let original = format!("{timing}Hello\r\nשלום\r\n\r\n");
    std::fs::write(&path, &original).unwrap();
    assert!(directed_srt(&path, 0).unwrap().is_none());
    for (direction, mark) in [(1, '\u{200e}'), (2, '\u{200f}')] {
        let temp = directed_srt(&path, direction).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(temp.path()).unwrap(),
            format!("{timing}{mark}Hello\r\n{mark}שלום\r\n\r\n"));
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    std::fs::write(&path, [255]).unwrap();
    assert!(directed_srt(&path, 1).is_err());
}

pub(super) fn decoder(mpv: &Mpv, options: PlaybackSource) {
    let options = options.validated();
    macro_rules! set {
        ($property:literal, $value:expr) => {
            if let Err(error) = mpv.set_property($property, $value) {
                tracing::warn!(%error, property = $property, "Decoder preference rejected");
            }
        };
    }
    set!("video-sync", if options.clock_sync == 2 { "desync" } else { "audio" });
    set!("autosync", if options.clock_sync == 1 { i64::from(options.clock_average) } else { 0 });
    set!("vd-lavc-threads", i64::from(options.threads));
    set!("vd-lavc-skiploopfilter", ["default", "nonref", "all"][usize::from(options.skip_loop)]);
    set!("framedrop", if options.drop_frames { "vo" } else { "no" });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source { Local, Disc, Network, Live }

impl Source {
    fn classify(path: &Path) -> Self {
        let name = path.to_string_lossy();
        let scheme = name.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("dvd" | "dvdnav" | "bd" | "bluray" | "cdda") => Self::Disc,
            Some("av" | "avdevice" | "v4l2" | "dshow" | "avfoundation") => Self::Live,
            Some(_) => Self::Network,
            None if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("iso")) => Self::Disc,
            None => Self::Local,
        }
    }

    fn scale(self, options: PlaybackSource) -> f64 {
        let index = self as usize;
        let baseline = PlaybackSource::default().read_ahead[index];
        let preset = [1., 0.5, 2.][usize::from(options.buffering)];
        preset * (f64::from(options.read_ahead[index]) / f64::from(baseline))
    }
}

/// Set both properties on every open so a reused player cannot inherit a proxy.
pub(super) fn configure_proxy(mpv: &Mpv, path: &Path, zip: bool, endpoint: &str, token: u64) -> Result<bool, String> {
    let direct = !zip && !endpoint.is_empty() && path.to_str()
        .and_then(|raw| url::Url::parse(raw).ok()).is_some_and(|url| {
            matches!(url.scheme(), "http" | "https") && !url.path().starts_with("/api/valor/")
                && match url.host() {
                    Some(url::Host::Domain(d)) => !d.trim_end_matches('.').eq_ignore_ascii_case("localhost"),
                    Some(url::Host::Ipv4(ip)) => !ip.is_loopback(),
                    Some(url::Host::Ipv6(ip)) => !ip.is_loopback() && !ip.to_ipv4_mapped().is_some_and(|v| v.is_loopback()),
                    None => false,
                }
        });
    if direct && !PlaybackSource::valid_proxy(endpoint) {
        tracing::warn!(token, "Blocked playback with invalid HTTP proxy");
        return Err("Invalid HTTP proxy. Check Network settings.".into());
    }
    mpv.set_property("tls-verify", true)
        .and_then(|_| mpv.set_property("http-proxy", if direct && endpoint.starts_with("http://") { endpoint } else { "" }))
        .map_err(|error| {
            tracing::error!(token, %error, "Could not configure secure stream transport");
            "Could not configure secure stream transport".to_owned()
        })?;
    if direct { tracing::info!(token, "Using HTTP proxy for direct playback"); }
    Ok(direct)
}

/// Called after the normal local or remote cache setup on every load. ZIP
/// playback has a separate marker-aware scheduler, including standby handoff.
pub(super) fn prepare(mpv: &Mpv, options: PlaybackSource, path: &Path, zip: bool, token: u64, folders: &str) -> Result<(), String> {
    let options = options.validated();
    let source = Source::classify(path);
    let rebuild = options.avi_repair == 1 && source == Source::Local && !zip
        && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("avi"));
    if rebuild { tracing::info!(token, "Bypassing stored AVI index for playback"); }
    if let Err(error) = mpv.set_property("index", if rebuild { "recreate" } else { "default" }) {
        tracing::warn!(token, %error, "Could not set AVI index policy");
    }
    let realtime = !zip && path.to_str().and_then(|s| s.split_once("://"))
        .is_some_and(|(scheme, _)| ["rtsp", "rtsps", "rtp"].iter().any(|s| scheme.eq_ignore_ascii_case(s)));
    // Clear the previous stream's override before opening an unrelated source.
    let lavf = options.jitter_ms.filter(|_| realtime)
        .map(|ms| format!("max_delay={}", u32::from(ms) * 1000)).unwrap_or_default();
    if let Err(error) = mpv.set_property("demuxer-lavf-o", lavf.as_str()) {
        tracing::warn!(token, %error, "Could not configure stream jitter delay");
    }
    // Only local inputs may discover sibling Matroska segments.
    let linked = source == Source::Local && !zip && options.linked_mkv
        && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mkv"));
    mpv.set_property("ordered-chapters", linked).map_err(|error| {
        tracing::warn!(token, %error, "Could not configure linked Matroska segments");
        format!("Linked chapters: {error}")
    })?;
    let subtitles = if source != Source::Local || !options.load_subtitles {
        "no"
    } else {
        match options.subtitle_match {
            1 => "all",
            2 | 3 => "fuzzy",
            4 => "exact",
            _ => "no",
        }
    };
    let folders = if subtitles == "no" { String::new() } else {
        PlaybackSource::subtitle_folders(folders).unwrap_or_default().join(if cfg!(windows) { ";" } else { ":" })
    };
    mpv.set_property("sub-file-paths", folders.as_str()).map_err(|error| {
        tracing::warn!(token, %error, "Could not reset subtitle folders");
        format!("Subtitle folders: {error}")
    })?;
    mpv.set_property("sub-auto", subtitles).map_err(|error| {
        tracing::warn!(token, %error, "Could not configure subtitle discovery");
        format!("Subtitle discovery: {error}")
    })?;
    let scale = source.scale(options);
    if zip || scale == 1. { return Ok(()); }
    tracing::debug!(token, ?source, scale, "Adjusting packet read-ahead");
    for property in ["cache-secs", "demuxer-readahead-secs"] {
        let result = mpv.get_property::<f64>(property)
            .and_then(|base| mpv.set_property(property, (base * scale).clamp(0., 600.)));
        if let Err(error) = result {
            tracing::warn!(token, property, %error, "Could not adjust packet read-ahead");
        }
    }
    Ok(())
}

pub(super) fn timeshift(mpv: &Mpv, path: &Path, folder: &str, token: u64) {
    let realtime = path.to_str().and_then(|s| s.split_once("://"))
        .is_some_and(|(scheme, _)| ["rtsp", "rtsps", "rtp"].iter().any(|s| scheme.eq_ignore_ascii_case(s)));
    let dir = Path::new(folder);
    let enabled = realtime && !folder.is_empty() && folder.len() <= 4096 && dir.is_absolute()
        && !folder.starts_with("//") && !folder.starts_with("\\\\")
        && !folder.chars().any(char::is_control) && dir.symlink_metadata().is_ok_and(|m| m.is_dir());
    if realtime && !folder.is_empty() && !enabled {
        tracing::warn!(token, "Invalid time-shift directory, using memory");
    }
    let result = mpv.set_property("cache-on-disk", false)
        .and_then(|_| mpv.set_property("demuxer-cache-dir", if enabled { folder } else { "" }));
    if let Err(error) = result {
        tracing::warn!(token, %error, "Could not reset disk buffering");
    } else if enabled {
        if let Err(error) = mpv.set_property("cache-on-disk", true) {
            tracing::warn!(token, %error, "Time-shift disk buffering unavailable");
        } else {
            tracing::debug!(token, "Live time-shift disk buffering enabled");
        }
    }
}

pub(super) fn limit_timeshift(mpv: &Mpv, size: u8, used: Option<i64>, token: u64) {
    let limit = (256_i64 << size.min(2)) * 1024 * 1024;
    if used.is_some_and(|bytes| (0..limit).contains(&bytes)) { return; }
    if let Err(error) = mpv.set_property("cache-on-disk", false) {
        tracing::warn!(token, %error, "Could not stop disk buffering");
    } else {
        tracing::info!(token, ?used, limit, "Time-shift switched to memory");
    }
}

pub(super) struct SubtitleScan {
    token: u64,
    path: std::path::PathBuf,
    results: crossbeam_channel::Receiver<Vec<std::path::PathBuf>>,
}

impl SubtitleScan {
    pub(super) fn start(token: u64, path: &Path, prefs: PlaybackSource, folders: &str) -> Option<Self> {
        if !prefs.load_subtitles || !matches!(prefs.subtitle_match, 3 | 4)
            || Source::classify(path) != Source::Local || !path.is_absolute() {
            return None;
        }
        let media = path.to_owned();
        let folders = folders.to_owned();
        let (send, results) = crossbeam_channel::bounded(1);
        std::thread::Builder::new().name("valor-subtitles".into()).spawn(move || {
            let files = matching_subtitles(&media, &folders, prefs.subtitle_match == 4, token);
            tracing::debug!(token, count = files.len(), "Matched local subtitles");
            let _ = send.send(files);
        }).map_err(|e| tracing::warn!(token, cause = ?e.kind(), "Subtitle discovery unavailable")).ok()?;
        Some(Self { token, path: path.into(), results })
    }

    pub(super) fn poll(&self, token: u64, current: Option<&Path>, mpv: &Mpv) -> bool {
        if token != self.token || current != Some(self.path.as_path()) { return true; }
        match self.results.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => return false,
            Err(_) => tracing::warn!(token, "Subtitle discovery interrupted"),
            Ok(files) => for file in files {
                if let Some(name) = file.to_str() {
                    if let Err(error) = mpv.command("sub-add", &[name, "auto"]) {
                        tracing::warn!(token, %error, "Could not load matching subtitle");
                    }
                }
            }
        }
        true
    }
}

fn matching_subtitles(media: &Path, folders: &str, exact: bool, token: u64) -> Vec<std::path::PathBuf> {
    let mut matches = Vec::new();
    let Some(stem) = media.file_stem().and_then(|s| s.to_str()) else { return matches };
    let Some(root) = media.parent() else { return matches };
    let stem = stem.to_lowercase();
    let extra = PlaybackSource::subtitle_folders(folders).unwrap_or_default();
    let mut budget = 20_000;
    for dir in std::iter::once(root.to_owned()).chain(extra.into_iter().map(|s| root.join(s))) {
        if dir != root && !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) { continue; }
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) => {
                tracing::warn!(token, cause = ?e.kind(), "Subtitle directory unavailable");
                continue;
            }
        };
        for entry in entries.flatten() {
            if budget == 0 { break; }
            budget -= 1;
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|s| s.to_str()) else { continue };
            if !matches!(ext.to_ascii_lowercase().as_str(), "srt" | "vtt" | "ass" | "ssa" | "sub" | "idx" | "sup" | "smi" | "lrc" | "ttml") { continue; }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let name = name.to_lowercase();
            if (name == stem || (!exact && name.starts_with(&stem))) && path != media
                && entry.file_type().is_ok_and(|t| t.is_file()) {
                matches.push(path);
                if matches.len() == 64 { budget = 0; break; }
            }
        }
    }
    matches.sort();
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{configure_local_buffer, PlayerService};

    #[test]
    fn vlc_proxy_routes_http_and_resets_on_reuse() {
        use std::io::{BufRead, BufReader, Write};
        use std::time::{Duration, Instant};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let proxy = format!("http://{}", listener.local_addr().unwrap());
        let mpv = PlayerService::create_mpv().unwrap();
        let stream = "http://example.invalid/test.mp4";
        assert!(configure_proxy(&mpv, Path::new(stream), false, &proxy, 1).unwrap());
        assert!(mpv.get_property::<bool>("tls-verify").unwrap());
        mpv.command("loadfile", &[stream, "replace"]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    std::thread::sleep(Duration::from_millis(10)),
                Err(e) => panic!("No proxy request: {e}"),
            }
        };
        socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut line = String::new();
        BufReader::new(&socket).read_line(&mut line).unwrap();
        assert!(line.starts_with("GET http://example.invalid/test.mp4 HTTP/"));
        socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        drop(socket);
        mpv.command("stop", &[]).unwrap();
        for (path, zip, endpoint) in [
            ("movie.mkv", false, proxy.as_str()), (stream, true, &proxy),
            ("http://127.0.0.1/file", false, &proxy), ("https://host/api/valor/stream/id", false, &proxy),
            (stream, false, ""),
        ] {
            assert!(!configure_proxy(&mpv, Path::new(path), zip, endpoint, 2).unwrap());
            assert_eq!(mpv.get_property::<String>("http-proxy").unwrap(), "");
        }
        assert!(configure_proxy(&mpv, Path::new(stream), false, "invalid", 3).is_err());
    }

    #[test]
    fn vlc_subtitle_matching_modes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("Subs")).unwrap();
        for name in ["Movie.srt", "Movie.fr.ass", "Subs/movie 2.vtt", "Not Movie.srt", "Movie.exe"] {
            std::fs::write(root.join(name), []).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("Movie.srt"), root.join("Movie.link.srt")).unwrap();
        let media = root.join("Movie.mkv");
        assert_eq!(matching_subtitles(&media, "Subs", true, 1), [root.join("Movie.srt")]);
        assert_eq!(matching_subtitles(&media, "Subs", false, 1).len(), 3);
        assert_eq!(matching_subtitles(&media, "../Subs", false, 1).len(), 2);
        assert!(SubtitleScan::start(1, Path::new("https://example.invalid/Movie.mkv"), Default::default(), "Subs").is_none());
        let scan = SubtitleScan::start(1, &media, Default::default(), "Subs").unwrap();
        assert_eq!(scan.results.recv_timeout(std::time::Duration::from_secs(2)).unwrap().len(), 3);
    }

    #[test]
    fn vlc_clock_and_linked_segments_reset() {
        let mpv = PlayerService::create_mpv().unwrap();
        let mut opts = PlaybackSource { clock_sync: 1, clock_average: 65, ..Default::default() };
        decoder(&mpv, opts);
        assert_eq!(mpv.get_property::<i64>("autosync").unwrap(), 65);
        opts.clock_sync = 2;
        decoder(&mpv, opts);
        assert_eq!(mpv.get_property::<String>("video-sync").unwrap(), "desync");
        assert_eq!(mpv.get_property::<i64>("autosync").unwrap(), 0);
        decoder(&mpv, Default::default());
        assert_eq!(mpv.get_property::<String>("video-sync").unwrap(), "audio");
        for (path, zip, enabled, expected) in [
            ("movie.MKV", false, true, true),
            ("https://example.invalid/movie.mkv", false, true, false),
            ("movie.mkv", true, true, false),
            ("movie.mkv", false, false, false),
        ] {
            opts.linked_mkv = enabled;
            prepare(&mpv, opts, Path::new(path), zip, 1, "").unwrap();
            assert_eq!(mpv.get_property::<bool>("ordered-chapters").unwrap(), expected);
        }
    }

    #[test]
    fn vlc_timeshift_limits_and_reset() {
        let mpv = PlayerService::create_mpv().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_str().unwrap();
        let live = Path::new("rtsp://example.invalid/live");
        let enabled = || mpv.get_property::<bool>("cache-on-disk").unwrap();
        for (size, mib) in [(0, 256_i64), (1, 512), (2, 1024)] {
            timeshift(&mpv, live, folder, 1);
            assert!(enabled());
            assert_eq!(mpv.get_property::<String>("demuxer-cache-dir").unwrap(), folder);
            limit_timeshift(&mpv, size, Some((mib << 20) - 1), 1);
            assert!(enabled());
            limit_timeshift(&mpv, size, Some(mib << 20), 1);
            assert!(!enabled());
        }
        timeshift(&mpv, live, "relative", 1);
        assert!(!enabled());
        timeshift(&mpv, live, folder, 1);
        limit_timeshift(&mpv, 1, None, 1);
        assert!(!enabled());
        timeshift(&mpv, live, folder, 1);
        timeshift(&mpv, Path::new("movie.mp4"), folder, 2);
        assert!(!enabled());
        assert_eq!(mpv.get_property::<String>("demuxer-cache-dir").unwrap(), "");
    }

    #[test]
    fn vlc_avi_index_is_scoped_to_local_files() {
        let mpv = PlayerService::create_mpv().unwrap();
        for (name, mode, expected) in [
            ("broken.AVI", 0, "default"), ("broken.AVI", 1, "recreate"),
            ("movie.mkv", 1, "default"), ("film.avi", 1, "recreate"),
            ("film.avi", 2, "default"), ("https://example.invalid/f.avi", 1, "default"),
        ] {
            let opts = PlaybackSource { avi_repair: mode, ..Default::default() };
            prepare(&mpv, opts, Path::new(name), false, 1, "").unwrap();
            assert_eq!(mpv.get_property::<String>("index").unwrap(), expected);
        }
    }

    #[test]
    fn vlc_jitter_applies_only_to_realtime_streams() {
        let mpv = PlayerService::create_mpv().unwrap();
        for (path, ms, expected) in [
            ("rtsp://example.invalid/live", Some(250), "max_delay=250000"),
            ("RTP://example.invalid/live", Some(0), "max_delay=0"),
            ("rtsps://example.invalid/live", Some(65535), "max_delay=30000000"),
            ("film.mkv", Some(250), ""),
            ("rtsp://example.invalid/live", None, ""),
        ] {
            let opts = PlaybackSource { jitter_ms: ms, ..Default::default() };
            prepare(&mpv, opts, Path::new(path), false, 1, "").unwrap();
            assert_eq!(mpv.get_property::<String>("demuxer-lavf-o").unwrap(), expected);
        }
    }

    #[test]
    fn rust_source_limits_and_subtitle_isolation() {
        let mpv = PlayerService::create_mpv().unwrap();
        let mut opts = PlaybackSource { threads: 4, skip_loop: 1, drop_frames: false,
            buffering: 1, subtitle_match: 4, ..Default::default() };
        decoder(&mpv, opts);
        assert_eq!(mpv.get_property::<i64>("vd-lavc-threads").unwrap(), 4);
        assert_eq!(mpv.get_property::<String>("vd-lavc-skiploopfilter").unwrap(), "nonref");
        assert_eq!(mpv.get_property::<String>("framedrop").unwrap(), "no");
        configure_local_buffer(&mpv);
        prepare(&mpv, opts, Path::new("film.mkv"), false, 1, "Subs; English").unwrap();
        assert!(mpv.get_property::<String>("sub-file-paths").unwrap().contains("English"));
        assert_eq!(mpv.get_property::<String>("sub-auto").unwrap(), "exact");
        assert_eq!(mpv.get_property::<f64>("cache-secs").unwrap(), 6.);
        assert_eq!(mpv.get_property::<i64>("demuxer-max-bytes").unwrap(), 48 * 1048576);
        opts.subtitle_match = 1;
        prepare(&mpv, opts, Path::new("https://example.invalid/video"), true, 2, "Subs").unwrap();
        assert!(mpv.get_property::<String>("sub-file-paths").unwrap().is_empty());
        assert_eq!(mpv.get_property::<String>("sub-auto").unwrap(), "no");
        assert_eq!(mpv.get_property::<f64>("cache-secs").unwrap(), 6.);
        opts.load_subtitles = false;
        prepare(&mpv, opts, Path::new("film.mkv"), false, 3, "").unwrap();
        assert_eq!(mpv.get_property::<String>("sub-auto").unwrap(), "no");
    }

    #[test]
    fn rust_source_separates_read_ahead() {
        let options = PlaybackSource { read_ahead: [15, 30, 75, 60], ..Default::default() };
        for (path, expected) in [("film.mp4", 0.5), ("dvd://1", 1.), ("archive.ISO", 1.),
            ("https://example.invalid", 1.5), ("av://avfoundation", 2.)] {
            assert_eq!(Source::classify(Path::new(path)).scale(options), expected);
        }
    }
}

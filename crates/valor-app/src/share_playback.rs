//! Jellyfin playback negotiation. Keep original bytes when the device accepts
//! them. Caramel handles seekable DV metadata rewriting and fMP4 segment work.
use super::*;
use caramel_streamer::remux::video_transcode::VideoTranscodeTarget;
use caramel_streamer::remux::{
    AudioOutputCodec as Audio, DvDirectPlan, DvDirectReader, DvSanitizeConfig, HlsOptions,
    HlsSession, MIME_HLS_PLAYLIST,
};
use std::time::{Instant, SystemTime};

#[derive(Default)]
pub(super) struct Registry(HashMap<String, Arc<Playback>>);
impl Registry {
    pub(super) fn remove(&mut self, key: &str) {
        self.0.retain(|_, v| v.owner != key)
    }
    pub(super) fn stop(&mut self, owner: &str, id: &str) {
        if self.0.get(id).is_some_and(|v| v.owner == owner) {
            self.0.remove(id);
        }
    }
    fn put(&mut self, key: String, play: Playback) -> bool {
        self.0
            .retain(|_, v| v.used.lock().elapsed() < Duration::from_secs(1800));
        // Never evict a different viewer just because one client polls PlaybackInfo.
        if self.0.len() >= 16 {
            let old = self
                .0
                .iter()
                .filter(|(_, v)| v.owner == play.owner)
                .min_by_key(|(_, v)| *v.used.lock())
                .map(|(k, _)| k.clone());
            if let Some(k) = old {
                self.0.remove(&k);
            } else {
                return false;
            }
        }
        self.0.insert(key, Arc::new(play));
        true
    }
}
enum Engine {
    Dv(Arc<DvDirectPlan>),
    Hls(Box<HlsSession>),
}
pub(super) struct Playback {
    owner: String,
    item: String,
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    used: Mutex<Instant>,
    engine: Engine,
    // Keep the current and next fragment only, sharing work across retries.
    fragments: Mutex<std::collections::VecDeque<(u32, Arc<Vec<u8>>)>>,
    requested: std::sync::atomic::AtomicU32,
}
pub(super) enum Request {
    Info {
        item: String,
        source: Value,
        path: PathBuf,
        owner: String,
        allow: bool,
        max_height: u32,
        plex: bool,
    },
    Serve(Arc<Playback>, String),
}
pub(super) fn lookup(
    snap: &ValorShareSnapshot,
    c: &Catalog,
    key: &str,
    item: &str,
    play: &str,
    part: &str,
) -> Option<Reply> {
    let state = snap.compat.lock();
    let p = state
        .playback
        .0
        .get(play.strip_prefix("dv81-").unwrap_or(play))?;
    if (!snap.settings.allow_transcoding && matches!(p.engine, Engine::Hls(_)))
        || p.owner != key
        || p.item != item
        || c.get(item)?.path.as_ref() != Some(&p.path)
        || p.used.lock().elapsed() >= Duration::from_secs(1800)
    {
        return Some(MISSING);
    }
    *p.used.lock() = Instant::now();
    Some(Reply::Playback(Box::new(Request::Serve(
        p.clone(),
        part.into(),
    ))))
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn any(list: &str, codec: &str) -> bool {
    list.split([',', '|']).map(str::trim).any(|c| {
        c.eq_ignore_ascii_case(codec)
            || matches!(
                (c.to_ascii_lowercase().as_str(), codec),
                ("h265" | "hvc1" | "hev1", "hevc") | ("avc" | "avc1", "h264") | ("matroska", "mkv")
            )
    })
}
fn accepts(list: &str, codec: &str) -> bool {
    list.is_empty() || codec.is_empty() || any(list, codec)
}
fn range_allowed(profile: &Value, range: &str) -> bool {
    array(profile, "CodecProfiles")
        .iter()
        .filter(|p| {
            text(p, "Type").eq_ignore_ascii_case("video") && accepts(text(p, "Codec"), "hevc")
        })
        .flat_map(|p| array(p, "Conditions"))
        .filter(|v| text(v, "Property").eq_ignore_ascii_case("VideoRangeType"))
        .all(|cond| {
            let values = text(cond, "Value");
            match text(cond, "Condition").to_ascii_lowercase().as_str() {
                "notequals" => !any(values, range),
                "equalsany" | "equals" => any(values, range),
                _ => true,
            }
        })
}

fn negotiate(
    body: &Value,
    path: &Path,
    source: &mut Value,
    allow: bool,
    max_height: u32,
) -> Result<Option<Engine>, ()> {
    let profile = &body["DeviceProfile"];
    if !profile.is_object() || source["MediaStreams"][0]["Type"] != "Video" {
        return Ok(None);
    }
    let probe = valor_cast::probe_media(path, 0., &[]);
    let Some(video) = probe.video.as_ref() else {
        return Ok(None);
    };
    let vc = video.codec.as_str();
    let ac = probe
        .audio_tracks
        .first()
        .map(|a| a.codec.as_str())
        .unwrap_or("");
    let channels = probe.audio_channels.first().copied().unwrap_or(0);
    let dv = video.dolby_vision_profile;
    let range = match (dv, probe.dv_compatibility_id) {
        (7, _) => "DOVIWithEL",
        (8, Some(1)) => "DOVIWithHDR10",
        (8, Some(4)) => "DOVIWithHLG",
        (5 | 8, _) => "DOVI",
        _ if probe.hdr10_plus => "HDR10Plus",
        _ if video.color_trc == "arib-std-b67" => "HLG",
        _ if video.is_hdr => "HDR10",
        _ => "SDR",
    };
    let ext = text(source, "Container").to_owned();
    let stream = &mut source["MediaStreams"][0];
    stream["VideoRangeType"] = json!(range);
    stream["VideoRange"] = json!(if video.is_hdr { "HDR" } else { "SDR" });
    stream["Codec"] = json!(vc);
    if dv != 0 {
        stream["DvProfile"] = json!(dv);
        stream["DvBlSignalCompatibilityId"] = json!(probe.dv_compatibility_id)
    }
    if !ac.is_empty() {
        if source["MediaStreams"][1].is_null() {
            source["MediaStreams"]
                .as_array_mut()
                .unwrap()
                .push(json!({"Type":"Audio","Index":1,"IsDefault":true}));
        }
        source["MediaStreams"][1]["Channels"] = json!(channels);
        source["MediaStreams"][1]["Codec"] = json!(ac);
    }
    let direct: Vec<_> = array(profile, "DirectPlayProfiles")
        .iter()
        .filter(|p| text(p, "Type").eq_ignore_ascii_case("video"))
        .collect();
    let fits = |p: &&Value| {
        accepts(text(p, "Container"), &ext)
            && accepts(text(p, "VideoCodec"), vc)
            && accepts(text(p, "AudioCodec"), ac)
    };
    let user_limit = body["MaxAudioChannels"]
        .as_u64()
        .filter(|n| *n > 0)
        .unwrap_or(32) as u32;
    let limited = |property: &str| {
        array(profile, "CodecProfiles")
            .iter()
            .filter(|p| {
                text(p, "Type").eq_ignore_ascii_case("video") && accepts(text(p, "Codec"), vc)
            })
            .flat_map(|p| array(p, "Conditions"))
            .filter(|cond| {
                text(cond, "Property").eq_ignore_ascii_case(property)
                    && text(cond, "Condition").eq_ignore_ascii_case("LessThanEqual")
            })
            .filter_map(|cond| text(cond, "Value").parse::<u32>().ok())
            .min()
    };
    let height_limit =
        limited("Height")
            .unwrap_or(u32::MAX)
            .min(limited("Width").map_or(u32::MAX, |w| {
                (u64::from(w) * u64::from(video.height) / u64::from(video.width.max(1))) as u32
            }));
    let depth = if video.pix_fmt.contains("10") { 10 } else { 8 };
    let resize = video.height > height_limit || depth > limited("VideoBitDepth").unwrap_or(16);
    let original = body["AllowVideoStreamCopy"] != false
        && !resize
        && channels <= user_limit
        && body["EnableDirectPlay"] != false
        && (direct.is_empty() || direct.iter().any(fits));
    let accepts_range = vc != "hevc" || range_allowed(profile, range);
    if original && accepts_range {
        return Ok(None);
    }
    let convert = dv == 7 && !accepts_range && range_allowed(profile, "DOVIWithHDR10");
    if original && convert && ext == "mkv" {
        if let Ok(Some(plan)) = DvDirectPlan::open(path) {
            return Ok(Some(Engine::Dv(Arc::new(plan))));
        }
    }
    if !allow || body["EnableTranscoding"] == false {
        return Err(());
    }
    let hls = array(profile, "TranscodingProfiles")
        .iter()
        .filter(|p| {
            text(p, "Type").eq_ignore_ascii_case("video")
                && text(p, "Protocol").eq_ignore_ascii_case("hls")
                && (accepts(text(p, "Container"), "mp4") || any(text(p, "Container"), "fmp4"))
        })
        .min_by_key(|p| {
            (
                !accepts(text(p, "VideoCodec"), vc),
                !accepts(text(p, "AudioCodec"), ac),
            )
        })
        .ok_or(())?;
    let mut options = HlsOptions::default();
    let codecs = text(hls, "VideoCodec");
    let mut transcode = resize || !accepts(codecs, vc) || body["AllowVideoStreamCopy"] == false;
    if !accepts_range && !transcode {
        let hdr_base = dv == 7 || (dv == 8 && probe.dv_compatibility_id == Some(1));
        if convert {
            options.convert_dv_p7_to_81 = true
        } else if hdr_base
            && range_allowed(profile, "HDR10Plus")
            && !range_allowed(profile, "HDR10")
        {
            options.dv_to_hdr10plus = true
        } else if hdr_base && range_allowed(profile, "HDR10") {
            options.dv_sanitize = Some(DvSanitizeConfig::strip_to_hdr10())
        } else if probe.hdr10_plus && dv == 0 && range_allowed(profile, "DOVIWithHDR10") {
            options.hdr10plus_to_dv81 = true
        } else {
            transcode = true
        }
    }
    if transcode {
        if !accepts(codecs, "h264") || height_limit < 2 || dv == 5 {
            return Err(());
        }
        let mut target = VideoTranscodeTarget::default();
        let max_height = if max_height == 0 {
            height_limit
        } else {
            max_height.min(height_limit)
        };
        if max_height > 0 {
            target.max_height = target.max_height.min(max_height);
            target.hardware_max_height = target.hardware_max_height.map(|n| n.min(max_height));
        }
        options.video_transcode = Some(target);
    }
    let audio = text(hls, "AudioCodec");
    let limit = text(hls, "MaxAudioChannels")
        .parse::<u32>()
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(8)
        .min(user_limit);
    if !ac.is_empty()
        && (!accepts(audio, ac)
            || channels > limit
            || matches!(ac, "truehd" | "dts" | "pcm_s16le" | "pcm_s24le"))
    {
        if limit < 2 && channels > limit {
            return Err(());
        }
        options.night_mode = channels > limit && limit == 2;
        let target = if any(audio, "lpcm") && channels <= limit && ac.starts_with("pcm_") {
            Audio::Lpcm
        } else if any(audio, "flac") && channels <= limit {
            Audio::Flac
        } else if any(audio, "lpcm") && channels <= limit {
            Audio::Lpcm
        } else if accepts(audio, "opus") && matches!(ac, "truehd" | "dts" | "eac3" | "ac3") {
            Audio::Opus
        } else if accepts(audio, "aac") {
            Audio::Aac
        } else {
            return Err(());
        };
        options.audio_output_codec = target;
        options.audio_to_opus = true;
    }
    let hls = HlsSession::open_with_options(path, options)
        .map_err(|err| tracing::warn!("Share HLS setup: {err}"))?;
    if !hls.tracks().iter().any(|t| t.width > 0)
        || (!ac.is_empty() && hls.output_audio_codec().is_none() && !accepts(audio, ac))
        || (!ac.is_empty()
            && !hls
                .tracks()
                .iter()
                .any(|t| t.channels > 0 && u32::from(t.channels) <= limit))
    {
        return Err(());
    }
    Ok(Some(Engine::Hls(Box::new(hls))))
}

static JOBS: AtomicUsize = AtomicUsize::new(0);
static AHEAD: AtomicUsize = AtomicUsize::new(0);

fn fragment(p: &Playback, index: u32, background: bool) -> Result<Arc<Vec<u8>>, &'static str> {
    let Engine::Hls(hls) = &p.engine else {
        return Err("404 Not Found");
    };
    if index as usize >= hls.segments().len() {
        return Err("404 Not Found");
    }
    let mut cache = p.fragments.lock();
    if let Some((_, buf)) = cache.iter().find(|(n, _)| *n == index) {
        return Ok(buf.clone());
    }
    if background && p.requested.load(Ordering::Relaxed).checked_add(1) != Some(index) {
        return Err("409 Conflict");
    }
    let _guard = StreamCounterGuard::try_enter(&JOBS, if background { 2 } else { 3 })
        .ok_or("503 Service Unavailable")?;
    let data = Arc::new(hls.generate_media_segment(index).map_err(|e| {
        tracing::warn!("Share segment: {e}");
        "502 Bad Gateway"
    })?);
    if data.len() <= 8 * 1024 * 1024 {
        while cache.len() >= 2
            || cache.iter().map(|(_, d)| d.len()).sum::<usize>() + data.len() > 8 * 1024 * 1024
        {
            cache.pop_front();
        }
        cache.push_front((index, data.clone()));
    }
    Ok(data)
}
fn prefetch(p: &Arc<Playback>, index: u32) {
    let Engine::Hls(session) = &p.engine else {
        return;
    };
    if session.transcodes_video()
        || index as usize >= session.segments().len()
        || session
            .segment_source_bytes(index)
            .is_some_and(|n| n > 8 * 1024 * 1024)
    {
        return;
    }
    let Some(slot) = StreamCounterGuard::try_enter(&AHEAD, 1) else {
        return;
    };
    let weak = Arc::downgrade(p);
    let _ = std::thread::Builder::new()
        .name("share-fmp4-next".into())
        .spawn(move || {
            let _slot = slot;
            if let Some(p) = weak.upgrade() {
                let _ = fragment(&p, index, true);
            }
        });
}
fn serve(
    socket: &mut TcpStream,
    p: &Arc<Playback>,
    part: &str,
    method: &str,
    h: &Params,
    active: &AtomicUsize,
    bytes: &AtomicU64,
) {
    let missing =
        |s: &mut TcpStream| write_simple(s, "404 Not Found", "text/plain", b"Playback unavailable");
    let Ok(meta) = p.path.metadata() else {
        return missing(socket);
    };
    if meta.len() != p.size || meta.modified().ok() != p.modified {
        return missing(socket);
    }
    let _guard = StreamCounterGuard::enter(active);
    match &p.engine {
        Engine::Dv(plan) => {
            if part != "stream" {
                return missing(socket);
            }
            let Ok(f) = File::open(&p.path) else {
                return missing(socket);
            };
            let reader = DvDirectReader::new(
                std::io::BufReader::with_capacity(64 * 1024, f),
                plan.clone(),
            );
            drop(_guard);
            serve_reader_range(
                socket,
                reader,
                p.size,
                "video/x-matroska",
                method == "HEAD",
                h.get("range").map(String::as_str),
                h.get("if-range").map(String::as_str),
                None,
                "Cache-Control: private, no-store\r\n".into(),
                false,
                active,
                bytes,
                Instant::now(),
            );
        }
        Engine::Hls(hls) => {
            let playlist = match part {
                "master.m3u8" => {
                    Some(hls.build_master_playlist(&format!("media.m3u8?api_key={}", p.owner)))
                }
                "media.m3u8" => Some(
                    hls.build_media_playlist(&format!("init.mp4?api_key={}", p.owner), "")
                        .lines()
                        .map(|line| {
                            if line.starts_with("seg_") {
                                format!(
                                    "{line}{}api_key={}",
                                    if line.contains('?') { "&" } else { "?" },
                                    p.owner
                                )
                            } else {
                                line.into()
                            }
                        })
                        .collect::<Vec<String>>()
                        .join("\n")
                        + "\n",
                ),
                _ => None,
            };
            if let Some(v) = playlist {
                return write_simple(socket, "200 OK", MIME_HLS_PLAYLIST, v.as_bytes());
            }
            let data = if part == "init.mp4" {
                let Ok(init) = hls.generate_init_segment() else {
                    return missing(socket);
                };
                Arc::new(init)
            } else {
                let Some(index) = part
                    .strip_prefix("seg_")
                    .and_then(|v| v.strip_suffix(".m4s"))
                    .and_then(|v| v.parse::<u32>().ok())
                else {
                    return missing(socket);
                };
                p.requested.store(index, Ordering::Relaxed);
                match fragment(p, index, false) {
                    Ok(data) => {
                        if let Some(next) = index.checked_add(1) {
                            prefetch(p, next)
                        }
                        data
                    }
                    Err(status) => {
                        return write_simple(socket, status, "text/plain", b"Segment unavailable")
                    }
                }
            };
            write_simple(socket, "200 OK", "video/mp4", &data);
            bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn send(
    req: Request,
    socket: &mut TcpStream,
    snapshot: &RwLock<ValorShareSnapshot>,
    body: &Value,
    method: &str,
    h: &Params,
    active: &AtomicUsize,
    bytes: &AtomicU64,
) {
    let Request::Info {
        item,
        mut source,
        path,
        owner,
        allow,
        max_height,
        plex,
    } = req
    else {
        if let Request::Serve(p, part) = req {
            serve(socket, &p, &part, method, h, active, bytes)
        }
        return;
    };
    if !matches!(method, "GET" | "POST" | "HEAD") {
        return write_simple(socket, "405 Method Not Allowed", "text/plain", b"");
    }
    let play = generate_random_hex(16);
    let plex_profile;
    let body = if plex {
        // PlexAPI's universal HLS request carries no Jellyfin DeviceProfile.
        // Use a conservative browser target and copy compatible H.264/AAC.
        plex_profile = json!({"EnableDirectPlay":false,"MaxAudioChannels":2,"DeviceProfile":{
            "CodecProfiles":[{"Type":"Video","Conditions":[
                {"Property":"Height","Condition":"LessThanEqual","Value":if max_height>0{max_height.to_string()}else{"2160".to_string()}},
                {"Property":"VideoBitDepth","Condition":"LessThanEqual","Value":"8"}
            ]}],
            "TranscodingProfiles":[{"Type":"Video","Protocol":"hls","Container":"mp4","VideoCodec":"h264","AudioCodec":"aac"}]
        }});
        &plex_profile
    } else {
        body
    };
    let decision = negotiate(body, &path, &mut source, allow, max_height);
    let unsupported = |s: &mut TcpStream| {
        if plex {
            return write_simple(
                s,
                "415 Unsupported Media Type",
                "text/plain",
                b"HLS unavailable",
            );
        }
        write_json_gz(
            s,
            "200 OK",
            &json!({"MediaSources":[],"ErrorCode":"NoCompatibleStream"}),
            false,
        )
    };
    let Ok(engine) = decision else {
        return unsupported(socket);
    };
    let mut plex_master = None;
    if plex && engine.is_none() {
        return unsupported(socket);
    }
    if let Some(engine) = engine {
        let Ok(meta) = path.metadata() else {
            return unsupported(socket);
        };
        match &engine {
            Engine::Dv(_) => {
                let media_id = format!("dv81-{play}");
                source["Id"] = json!(media_id);
                source["DirectStreamUrl"] = json!(format!(
                    "/Videos/{item}/stream.mkv?MediaSourceId={media_id}&api_key={owner}"
                ));
                let video = &mut source["MediaStreams"][0];
                video["VideoRangeType"] = json!("DOVIWithHDR10");
                video["DvProfile"] = json!(8);
                video["DvBlSignalCompatibilityId"] = json!(1);
            }
            Engine::Hls(session) => {
                tracing::debug!(encoder=?session.video_encoder(),audio=?session.output_audio_codec(),dv81=session.converts_dv_p7_to_81(),"Share fMP4 playback");
                if plex {
                    plex_master=Some(session.build_master_playlist(&format!("/video/:/transcode/universal/session/{item}/{play}/media.m3u8?X-Plex-Token={owner}")));
                }
                source["SupportsDirectPlay"] = json!(false);
                source["SupportsDirectStream"] = json!(false);
                source["SupportsTranscoding"] = json!(true);
                source["TranscodingUrl"] = json!(format!(
                    "/Videos/{item}/valor/{play}/master.m3u8?api_key={owner}"
                ));
                source["TranscodingContainer"] = json!("mp4");
                source["TranscodingSubProtocol"] = json!("hls");
                source["TranscodingReasons"] = json!(if session.transcodes_video() {
                    vec!["VideoCodecNotSupported"]
                } else if session.output_audio_codec().is_some() {
                    vec!["AudioCodecNotSupported"]
                } else {
                    vec!["ContainerNotSupported"]
                });
            }
        }
        let snap = snapshot.read();
        let mut state = snap.compat.lock();
        if !state.sessions.contains_key(&owner)
            || !state.playback.put(
                play.clone(),
                Playback {
                    owner,
                    item,
                    path,
                    size: meta.len(),
                    modified: meta.modified().ok(),
                    engine,
                    used: Mutex::new(Instant::now()),
                    fragments: Mutex::default(),
                    requested: Default::default(),
                },
            )
        {
            drop(state);
            drop(snap);
            return unsupported(socket);
        }
    }
    if let Some(master) = plex_master {
        return write_simple(socket, "200 OK", MIME_HLS_PLAYLIST, master.as_bytes());
    }
    write_json_gz(
        socket,
        "200 OK",
        &json!({"MediaSources":[source],"PlaySessionId":play}),
        accepts_gzip(h),
    )
}

#[cfg(test)]
pub(super) fn bench(dir: &Path) {
    for name in ["remux", "surround"] {
        let mut options = HlsOptions::default();
        if name == "surround" {
            options.audio_output_codec = Audio::Flac;
            options.audio_to_opus = true;
        }
        let path = dir.join(format!("{name}.mkv"));
        let mut samples = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let session = HlsSession::open_with_options(&path, options.clone()).unwrap();
            let mut output = session.generate_init_segment().unwrap();
            for seg in session.segments() {
                output.extend(session.generate_media_segment(seg.index).unwrap())
            }
            samples.push(start.elapsed().as_secs_f64() * 1000.);
            std::fs::write(dir.join(format!("{name}-reference.mp4")), output).unwrap();
        }
        samples.sort_by(f64::total_cmp);
        println!("BASELINE Caramel {name} {samples:?} ms");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_dv_rewrite_preserves_unaligned_ranges() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/valor-p7.mkv");
        let expected = include_bytes!("../tests/fixtures/valor-81.mkv");
        let plan = Arc::new(DvDirectPlan::open(&path).unwrap().unwrap());
        assert_eq!(plan.file_size(), expected.len() as u64);
        let mut reader = DvDirectReader::new(File::open(path).unwrap(), plan);
        for start in [2567, 0, 6945, 128, 1101] {
            let mut data = [0; 731];
            reader.seek(SeekFrom::Start(start as u64)).unwrap();
            reader.read_exact(&mut data).unwrap();
            assert_eq!(data, expected[start..start + data.len()]);
        }
    }

    #[test]
    fn profile_excluding_enhancement_layer_keeps_hdr_base() {
        let profile = json!({"CodecProfiles":[{"Type":"Video","Codec":"h265","Conditions":[
            {"Property":"VideoRangeType","Condition":"EqualsAny","Value":"DOVIWithHDR10|HDR10|SDR"}
        ]}]});
        assert!(!range_allowed(&profile, "DOVIWithEL"));
        assert!(range_allowed(&profile, "DOVIWithHDR10"));
        assert!(range_allowed(&profile, "HDR10"));
        assert!(!range_allowed(&profile, "DOVI"));
        assert!(range_allowed(&json!({}), "DOVIWithEL"));
    }
}

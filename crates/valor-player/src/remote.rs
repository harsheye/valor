//! Per-open remote playback state. Diagnostics deliberately omit media identifiers.
use libmpv2::Mpv;
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

pub(crate) const STALL_PAUSE_WAIT_SECS: [f64; 3] = [2.0, 10.0, 15.0];

pub(crate) fn pause_wait_for_stalls(stalls: u8, remaining: f64) -> f64 {
    let base = if crate::range_plan::adaptive() { [5., 10., 15.] } else { STALL_PAUSE_WAIT_SECS };
    let base = base[usize::from(stalls).min(2)];
    if remaining > 0.0 && remaining.is_finite() {
        base.min((remaining - 0.5).max(1.0))
    } else {
        base
    }
}

// Leave room for the last packet and variation in the local bitrate.
fn capacity_wait(target: f64, seconds: f64, bytes: f64, rate: f64) -> f64 {
    let mut wait = target;
    if seconds.is_finite() && seconds > 0. { wait = wait.min(seconds - 0.5); }
    if bytes > 0. && rate > 0. && rate.is_finite() { wait = wait.min(0.9 * bytes / rate); }
    wait.max(0.01)
}

#[derive(Default)]
pub(crate) struct Remote {
    pub switch: Option<Switch>,
    pub fallback: Option<(PathBuf, SwitchMode)>,
    pub restore: Option<(bool, f64)>,
    pub paused_for_resume: bool,
    pub direct_start: bool,
    sample: Option<Instant>,
    pub timeline_sample: Option<Instant>,
    previous_bytes: u64,
    estimated_bytes: f64,
    last_rate_sample: Option<Instant>,
    pub disk: Option<crate::disk_cache::Session>,
    pub direct_config: Option<valor_core::settings::NetworkCache>,
    pub zip_buffer: Option<(valor_core::settings::NetworkCache, u32)>,
    pub zip_disk_ahead: f64,
    stalls: u8,
    stalled: bool,
    buffer: f64,
    starving: bool,
    last_profile: Option<u8>,
    last_wait: Option<f64>,
    trace: Option<(Instant, u64)>,
    pub frame: bool,
    audio: bool,
}
// Hysteresis keeps background transfers from repeatedly restarting at the
// low watermark. A complete tail needs no additional network capacity.
fn playback_pressure(previous: bool, stalled: bool, ahead: f64, remaining: f64) -> bool {
    stalled || ((remaining <= 0. || ahead + 0.25 < remaining)
        && ahead < if previous { 7. } else { 3. })
}

impl Remote {
    pub fn pause_wait(&self, remaining: f64) -> f64 {
        let wait = pause_wait_for_stalls(self.stalls, remaining);
        // Preserve the original quick-start policy in conservative mode.
        if !crate::range_plan::adaptive() && self.stalls == 0 && self.zip_buffer.is_some() {
            return 0.2;
        }
        // A marker can shrink the read window while mpv is already stalled.
        self.zip_buffer.map_or(wait, |(_, seconds)| wait.min(seconds as f64 - 0.5))
    }

    pub fn apply_wait(&mut self, m: &Mpv, remaining: f64, buffered: f64) {
        let average = match (m.get_property::<i64>("file-size"), m.get_property::<f64>("duration")) {
            (Ok(size), Ok(duration)) if size > 0 && duration > 0. => size as f64 / duration,
            _ => 0.,
        };
        let observed = if buffered >= 0.5 {
            forward_bytes(m).unwrap_or_default() as f64 / buffered
        } else { 0. };
        let wait = capacity_wait(self.pause_wait(remaining),
            m.get_property::<f64>("cache-secs").unwrap_or_default(),
            m.get_property::<i64>("demuxer-max-bytes").unwrap_or_default() as f64,
            average.max(observed));
        if self.last_wait != Some(wait) && m.set_property("cache-pause-wait", wait).is_ok() {
            self.last_wait = Some(wait);
        }
    }

    pub fn detach_disk(&mut self) {
        self.direct_config = None;
        if let Some(cache) = self.disk.take() {
            if let Some(stats) = cache.transfer() {
                self.previous_bytes += stats.bytes;
            }
        }
        self.last_rate_sample = None;
    }

    pub fn transfer(&mut self, mpv: &Mpv, now: Instant) -> Option<crate::TransferStats> {
        if let Some(mut stats) = self.disk.as_ref().and_then(|d| d.transfer()) {
            stats.bytes += self.previous_bytes + self.estimated_bytes as u64;
            stats.estimated = self.estimated_bytes > 0.;
            return Some(stats);
        }
        // Native mpv transports expose a rate, not a cumulative byte count.
        let elapsed = self.last_rate_sample.replace(now)
            .map_or(0., |t| now.duration_since(t).as_secs_f64());
        let rate = u64::try_from(mpv.get_property::<i64>("cache-speed").ok()?).ok()?;
        self.estimated_bytes += elapsed * rate as f64;
        Some(crate::TransferStats {
            bytes: self.previous_bytes + self.estimated_bytes as u64,
            bytes_per_second: rate,
            estimated: true,
        })
    }

    pub fn mark(&self, event: &str) {
        if let Some((start, id)) = self.trace {
            eprintln!(
                "remote open={id} event={event} elapsed_ms={}",
                start.elapsed().as_millis()
            );
        }
    }
    pub fn open(&mut self, token: u64) {
        *self = Self::default();
        if std::env::var_os("VALOR_REMOTE_TRACE").is_some() {
            self.trace = Some((Instant::now(), token));
            self.mark("open");
        }
    }
    pub fn seek(&mut self) {
        if let Some(session) = &self.disk { session.reset_speed(); }
        self.last_rate_sample = None;
        self.switch = None;
        self.sample = None;
        self.last_profile = None;
        self.last_wait = None;
        self.zip_disk_ahead = 0.;
        self.buffer = 0.;
        self.stalls = 0;
        self.stalled = false;
        self.mark("seek");
        self.frame = self.trace.is_some();
    }
    pub fn ready(&mut self) {
        self.mark("decoder-ready");
        self.audio = self.trace.is_some();
        self.frame = self.audio;
    }
    pub fn sample_with_disk(&mut self, m: &Mpv, remaining: f64, disk_ahead: f64) -> Option<bool> {
        if self.audio && m.get_property::<f64>("audio-pts").is_ok_and(f64::is_finite) {
            self.mark("audio-pts");
            self.audio = false;
        }
        let elapsed = self.sample.map(|t| t.elapsed());
        if elapsed.is_some_and(|d| d < Duration::from_millis(500))
        {
            return None;
        }
        self.sample = Some(Instant::now());
        let buffered = m.get_property::<f64>("demuxer-cache-duration").ok()
            .filter(|v| v.is_finite() && *v >= 0.);
        let buf = buffered.unwrap_or_default();
        let stalled = m.get_property::<bool>("paused-for-cache").unwrap_or(false);
        let disk_backed = !stalled && buf >= 1.0 && disk_ahead.max(self.zip_disk_ahead) >= 5.0;
        let stalled_disk_ready = stalled && buf >= 2.0 && disk_ahead.max(self.zip_disk_ahead) >= 5.0;
        // A live stream may never expose a cache duration. Missing telemetry
        // alone must not suspend a background save indefinitely.
        self.starving = !disk_backed && (stalled || buffered.is_some_and(|seconds| {
            let speed = m.get_property::<f64>("speed").unwrap_or(1.).clamp(0.1, 4.);
            playback_pressure(self.starving, false, seconds / speed, remaining / speed)
        }));
        // Shorten recovery when contiguous packets are arriving rapidly or when
        // the disk cache already holds >= 5s ahead and >= 2s are decoded.
        let recovering = stalled_disk_ready
            || (stalled && self.stalled && buf >= 2.0
                && elapsed.is_some_and(|d| buf - self.buffer >= 1.5 * d.as_secs_f64()));
        self.buffer = buf;
        let adaptive = crate::range_plan::adaptive();
        if disk_backed && !adaptive {
            self.stalls = 0;
            self.stalled = false;
            if self.last_profile != Some(u8::MAX) {
                self.last_profile = Some(u8::MAX);
                let _ = m.set_property("cache-pause-wait", 0.2_f64);
            }
            return Some(false);
        }
        // A completed pause raises the target for the next recovery.
        if self.stalled && !stalled {
            self.stalls = (self.stalls + 1).min(2);
        } else if !stalled && buf > 15. {
            self.stalls = self.stalls.saturating_sub(1);
        }
        self.stalled = stalled;
        if let Some((start, id)) = self.trace {
            let int = |name: &str| m.get_property::<i64>(name).unwrap_or(-1);
            eprintln!("remote open={id} ms={} buffer_s={buf:.2} forward_bytes={} bytes_s={} stalled={stalled} dropped={} avsync_s={:.3}",start.elapsed().as_millis(),forward_bytes(m).unwrap_or(-1),int("cache-speed"),int("decoder-frame-drop-count"),m.get_property::<f64>("avsync").unwrap_or_default());
        }
        if adaptive {
            self.apply_wait(m, remaining, buf);
            return Some(self.starving);
        }
        let profile = if recovering { 3 } else { self.stalls };
        if self.last_profile != Some(profile) || (stalled && remaining > 0.0 && remaining < 16.0) {
            self.last_profile = Some(profile);
            let wait = self.pause_wait(remaining);
            let _ = m.set_property("cache-pause-wait", if recovering { wait.min(2.) } else { wait });
        }
        Some(self.starving)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwitchMode {
    Manual,
    Automatic,
    Urgent,
}

pub(crate) struct Switch {
    pub mode: SwitchMode,
    pub path: PathBuf,
    pub ready: Receiver<bool>,
    cancel: mpsc::Sender<()>,
}
impl Drop for Switch {
    fn drop(&mut self) {
        let _ = self.cancel.send(());
    }
}
impl Switch {
    pub fn prepare(path: PathBuf, url: String, mode: SwitchMode) -> Self {
        let (tx, ready) = mpsc::channel();
        let (cancel, stop) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(request(&url, stop).unwrap_or(false));
        });
        Self {
            mode,
            path,
            ready,
            cancel,
        }
    }
}
fn request(url: &str, stop: Receiver<()>) -> std::io::Result<bool> {
    if url.contains(['"', '\\', '\r', '\n']) || url.len() > 8192 {
        return Ok(false);
    }
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args([
            "-q",
            "-fsS",
            "--globoff",
            "--proto",
            "=http,https",
            "--max-time",
            "5",
            "--max-filesize",
            "64",
            "--config",
            "-",
        ])
        .stderr(Stdio::null())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let written = writeln!(child.stdin.take().unwrap(), "url = \"{url}&prepare=1\"").is_ok();
    while written && child.try_wait()?.is_none() {
        if stop.recv_timeout(Duration::from_millis(20)).is_ok() {
            break;
        }
    }
    let _ = child.kill();
    let output = child.wait_with_output()?;
    Ok(output.status.success() && output.stdout == b"VALOR-READY")
}

// mpv exposes fw-bytes as a field of a node map. Some versions reject
// slash-separated subproperties even when the full map is available.
pub(crate) fn forward_bytes(m: &Mpv) -> Option<i64> {
    cache_state(m, |node| unsafe {
        let value = field(node, c"fw-bytes")?;
        if value.format != sys::mpv_format_MPV_FORMAT_INT64 { return None; }
        Some(value.u.int64)
    })
}

use libmpv2_sys as sys;

// Only called with nodes owned by cache_state. Never retain pointers after the callback.
unsafe fn field<'a>(node: &'a sys::mpv_node, name: &std::ffi::CStr) -> Option<&'a sys::mpv_node> {
    unsafe {
        if node.format != sys::mpv_format_MPV_FORMAT_NODE_MAP { return None; }
        let map = node.u.list.as_ref()?;
        if map.keys.is_null() || map.values.is_null() { return None; }
        for i in 0..map.num.max(0) as usize {
            let key = *map.keys.add(i);
            if !key.is_null() && std::ffi::CStr::from_ptr(key) == name {
                return Some(&*map.values.add(i));
            }
        }
        None
    }
}

pub(crate) fn buffered_seek(m: &Mpv, position: f64) -> Option<(f64, f64)> {
    packet_ranges(m).into_iter().find_map(|(start, end)| {
        let end = end - 0.1;
        (end > start && position >= start - 1. && position <= end + 1.).then_some((start, end))
    })
}

/// The current, possibly incomplete GOP can play even when it isn't seekable.
/// Read both timestamps from one demuxer snapshot so seeks can't mix ranges.
pub(crate) fn queued_range(m: &Mpv, offset: f64) -> Option<(f64, f64)> {
    cache_state(m, |node| unsafe {
        let timestamp = |key| {
            let value = field(node, key)?;
            if value.format != sys::mpv_format_MPV_FORMAT_DOUBLE { return None; }
            let pts = value.u.double_ + offset;
            pts.is_finite().then_some(pts)
        };
        let start = timestamp(c"reader-pts")?;
        let end = timestamp(c"cache-end")?;
        (end > start).then_some((start, end))
    })
}

pub(crate) fn packet_ranges(m: &Mpv) -> Vec<(f64, f64)> {
    cache_state(m, |node| unsafe {
        let ranges = field(node, c"seekable-ranges")?;
        if ranges.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY { return None; }
        let list = ranges.u.list.as_ref()?;
        if list.values.is_null() { return None; }
        let mut spans = Vec::new();
        for i in 0..list.num.max(0) as usize {
            let range = &*list.values.add(i);
            let seconds = |name| {
                let v = field(range, name)?;
                if v.format != sys::mpv_format_MPV_FORMAT_DOUBLE { return None; }
                Some(v.u.double_)
            };
            let start = seconds(c"start")?.max(0.);
            let end = seconds(c"end")?;
            if start.is_finite() && end.is_finite() && end > start {
                spans.push((start, end));
            }
        }
        Some(spans)
    }).unwrap_or_default()
}

fn cache_state<T>(m: &Mpv, read: impl FnOnce(&sys::mpv_node) -> Option<T>) -> Option<T> {
    use libmpv2_sys as sys;
    let mut node: sys::mpv_node = unsafe { std::mem::zeroed() };
    // SAFETY: mpv initializes the node on success. Read only the union arm
    // indicated by the type tag, and free the entire owned tree once.
    unsafe {
        if sys::mpv_get_property(
            m.ctx.as_ptr(),
            c"demuxer-cache-state".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            (&mut node as *mut sys::mpv_node).cast(),
        ) < 0
        {
            return None;
        }
        let result = read(&node);
        sys::mpv_free_node_contents(&mut node);
        result
    }
}

#[test]
fn adaptive_wait_is_capped_by_the_forward_packet_budget() {
    assert_eq!(capacity_wait(15., 30., 20e6, 4e6), 4.5);
    assert_eq!(capacity_wait(10., 6., 100e6, 4e6), 5.5);
    assert_eq!(capacity_wait(5., 30., 100e6, 4e6), 5.);
    assert_eq!(capacity_wait(10., 30., 100e6, 0.), 10.);
}

#[test]
fn zip_recovery_fits_the_active_read_window() {
    let mut remote = Remote { stalls: 2, ..Default::default() };
    for (seconds, expected) in [(2, 1.5), (9, 8.5), (30, 15.)] {
        remote.zip_buffer = Some((Default::default(), seconds));
        assert_eq!(remote.pause_wait(100.), expected);
    }
}

#[test]
fn remote_stall_recovery_waits_ten_to_fifteen_seconds() {
    assert_eq!(pause_wait_for_stalls(0, 120.0), if crate::range_plan::adaptive() {5.} else {2.});
    assert_eq!(pause_wait_for_stalls(1, 120.0), 10.0);
    assert_eq!(pause_wait_for_stalls(2, 120.0), 15.0);
    assert_eq!(pause_wait_for_stalls(5, 120.0), 15.0);
    assert_eq!(pause_wait_for_stalls(2, 6.0), 5.5);
    assert_eq!(pause_wait_for_stalls(1, 0.0), 10.0);
}

#[test]
#[ignore = "set VALOR_TEST_STREAM to a seekable test video with at least 15 seconds"]
fn remote_decoder_benchmark() {
    use libmpv2::events::Event;

    let m = Mpv::with_initializer(|init| {
        init.set_option("vo", "null")?;
        init.set_option("ao", "null")?;
        init.set_option("cache", "yes")?;
        init.set_option("cache-pause-initial", "yes")?;
        init.set_option("cache-pause-wait", 0.5_f64)?;
        init.set_option("cache-secs", 120_f64)?;
        init.set_option("demuxer-max-bytes", "600MiB")?;
        init.set_option("demuxer-max-back-bytes", "200MiB")?;
        Ok(())
    })
    .unwrap();
    let mut r = Remote::default();
    let url = std::env::var("VALOR_TEST_STREAM").unwrap();
    {
        let mut opens = vec![];
        let mut seeks = vec![];
        for i in 0..30 {
            r.open(i);
            let mut now = Instant::now();
            // Reapply the initial load profile just as the desktop player does.
            m.set_property("cache-secs", 120_f64).unwrap();
            m.set_property("cache-pause-wait", 0.5_f64).unwrap();
            m.set_property("demuxer-readahead-secs", 60_f64).unwrap();
            m.set_property("demuxer-max-bytes", "600MiB").unwrap();
            m.set_property("demuxer-max-back-bytes", "200MiB").unwrap();
            m.command("loadfile", &[&url, "replace"]).unwrap();
            let mut seek = false;
            loop {
                assert!(now.elapsed().as_secs() < 15);
                if seek {
                    r.sample_with_disk(&m, 50., 0.);
                }
                match m.wait_event(0.05) {
                    Some(Ok(Event::FileLoaded)) => {
                        r.ready();
                        r.sample_with_disk(&m, 50., 0.);
                    }
                    Some(Ok(Event::PlaybackRestart)) => {
                        if !seek && i == 0 {
                            eprintln!("forward bytes {:?}", forward_bytes(&m));
                        }
                        let ms = now.elapsed().as_secs_f64() * 1000.;
                        if seek {
                            seeks.push(ms);
                            break;
                        }
                        opens.push(ms);
                        r.seek();
                        seek = true;
                        now = Instant::now();
                        m.command("seek", &[&(i % 10 + 3).to_string(), "absolute+exact"])
                            .unwrap();
                    }
                    Some(Ok(Event::EndFile(4))) => panic!("failed"),
                    _ => {}
                }
            }
        }
        opens.sort_by(f64::total_cmp);
        seeks.sort_by(f64::total_cmp);
        println!(
            "open {:.2}/{:.2} seek {:.2}/{:.2}",
            (opens[14] + opens[15]) / 2.,
            opens[28],
            (seeks[14] + seeks[15]) / 2.,
            seeks[28]
        );
    }
}

#[test]
fn download_pressure_has_separate_pause_and_resume_thresholds() {
    assert!(playback_pressure(false, false, 2., 100.));
    assert!(playback_pressure(true, false, 5., 100.));
    assert!(!playback_pressure(true, false, 7., 100.));
    assert!(!playback_pressure(true, false, 2., 2.));
    assert!(playback_pressure(false, true, 8., 100.));
}

#[test]
fn seek_resets_stall_profile_to_initial_wait() {
    let m = Mpv::with_initializer(|init| {
        init.set_option("vo", "null")?;
        init.set_option("ao", "null")?;
        Ok(())
    })
    .unwrap();
    let mut r = Remote {
        stalls: 2,
        stalled: true,
        ..Remote::default()
    };
    r.seek();
    assert_eq!(r.stalls, 0);
    assert!(!r.stalled);
    assert_eq!(r.pause_wait(120.0), if crate::range_plan::adaptive() {5.} else {2.});
    r.sample_with_disk(&m, 120.0, 0.0);
    assert_eq!(r.stalls, 0);
}

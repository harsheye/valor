//! Per-open remote playback state. Diagnostics deliberately omit media identifiers.
use libmpv2::Mpv;
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Remote {
    pub switch: Option<Switch>,
    pub fallback: Option<PathBuf>,
    pub restore: Option<(bool, f64)>,
    sample: Option<Instant>,
    last_seek: Option<Instant>,
    burst: Option<Instant>,
    stalls: u8,
    stalled: bool,
    buffer: f64,
    last_profile: Option<(u64, u64, u8)>,
    trace: Option<(Instant, u64)>,
    pub frame: bool,
    audio: bool,
}
impl Remote {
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
        self.switch = None;
        self.mark("seek");
        self.frame = self.trace.is_some();
        let now = Instant::now();
        if self
            .last_seek
            .replace(now)
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
        {
            self.burst = Some(now);
        }
    }
    pub fn ready(&mut self) {
        self.mark("decoder-ready");
        self.audio = self.trace.is_some();
        self.frame = self.audio;
    }
    pub fn sample(&mut self, m: &Mpv, remaining: f64) -> Option<bool> {
        if self.audio && m.get_property::<f64>("audio-pts").is_ok_and(f64::is_finite) {
            self.mark("audio-pts");
            self.audio = false;
        }
        if self
            .sample
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return None;
        }
        self.sample = Some(Instant::now());
        let buf = m
            .get_property::<f64>("demuxer-cache-duration")
            .unwrap_or(0.);
        let stalled = m.get_property::<bool>("paused-for-cache").unwrap_or(false);
        let draining = stalled
            || (buf < 4. && self.buffer > buf + 0.25 && (remaining <= 0. || remaining > buf + 0.5));
        self.buffer = buf;
        if stalled && !self.stalled {
            self.stalls = (self.stalls + 1).min(2);
        }
        if !stalled && buf > 15. {
            self.stalls = self.stalls.saturating_sub(1);
        }
        self.stalled = stalled;
        if let Some((start, id)) = self.trace {
            let int = |name: &str| m.get_property::<i64>(name).unwrap_or(-1);
            eprintln!("remote open={id} ms={} buffer_s={buf:.2} forward_bytes={} bytes_s={} stalled={stalled} dropped={} avsync_s={:.3}",start.elapsed().as_millis(),forward_bytes(m).unwrap_or(-1),int("cache-speed"),int("decoder-frame-drop-count"),m.get_property::<f64>("avsync").unwrap_or_default());
        }
        if std::env::var_os("VALOR_FIXED_CACHE").is_none() {
            let burst = self
                .burst
                .is_some_and(|t| t.elapsed() < Duration::from_secs(8));
            let rate = m.get_property::<f64>("video-bitrate").unwrap_or(0.)
                + m.get_property::<f64>("audio-bitrate").unwrap_or(0.);
            let (seconds, mib) = budget(rate, burst, available_mib());
            let key = (seconds, mib, self.stalls);
            if self.last_profile != Some(key) {
                self.last_profile = Some(key);
                let _ = m.set_property("cache-pause-wait", [0.5, 1., 2.][self.stalls as usize]);
                let _ = m.set_property("demuxer-readahead-secs", (seconds / 2) as f64);
                let _ = m.set_property("cache-secs", seconds as f64);
                let _ = m.set_property("demuxer-max-bytes", format!("{mib}MiB").as_str());
                let _ = m.set_property(
                    "demuxer-max-back-bytes",
                    format!("{}MiB", (mib / 4).clamp(4, 48)).as_str(),
                );
            }
        }
        Some(draining)
    }
}

fn budget(rate: f64, burst: bool, available: u64) -> (u64, u64) {
    let seconds = if burst { 12 } else { 60 };
    let cap = (available / 12).clamp(32, 300);
    let rate = if rate > 0. { rate } else { 12_000_000. };
    let want = (rate * seconds as f64 / 8_388_608.).ceil().clamp(16., 300.) as u64;
    (seconds, (want.div_ceil(16) * 16).min(cap))
}
fn available_mib() -> u64 {
    #[cfg(target_os = "macos")]
    {
        static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
        // Keep one host send right for the process. The count is in integer_t units.
        unsafe {
            unsafe extern "C" {
                fn mach_host_self() -> libc::mach_port_t;
            }
            let host = *HOST.get_or_init(|| mach_host_self());
            let mut info: libc::vm_statistics64 = std::mem::zeroed();
            let mut count = libc::HOST_VM_INFO64_COUNT;
            if libc::host_statistics64(
                host,
                libc::HOST_VM_INFO64,
                (&mut info as *mut libc::vm_statistics64).cast(),
                &mut count,
            ) == 0
            {
                let pages = info.free_count as u64 + info.inactive_count as u64;
                return pages * (libc::sysconf(libc::_SC_PAGESIZE).max(1) as u64) >> 20;
            }
        }
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Status {
            len: u32,
            load: u32,
            total: u64,
            available: u64,
            other: [u64; 5],
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
        }
        let mut s = Status {
            len: std::mem::size_of::<Status>() as u32,
            load: 0,
            total: 0,
            available: 0,
            other: [0; 5],
        };
        if unsafe { GlobalMemoryStatusEx(&mut s) } != 0 {
            return s.available >> 20;
        }
    }
    2048
}

pub(crate) struct Switch {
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
    pub fn prepare(path: PathBuf, url: String) -> Self {
        let (tx, ready) = mpsc::channel();
        let (cancel, stop) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(request(&url, stop).unwrap_or(false));
        });
        Self {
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

#[test]
fn cache_limits() {
    assert_eq!(budget(128000., false, 4096), (60, 16));
    assert_eq!(budget(100e6, false, 384), (60, 32));
    assert!(budget(20e6, true, 4096).1 < budget(20e6, false, 4096).1);
    assert_eq!(budget(100e6, false, 8192).1, 300);
}

// mpv exposes fw-bytes as a field of a node map. Some versions reject
// slash-separated subproperties even when the full map is available.
fn forward_bytes(m: &Mpv) -> Option<i64> {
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
        let mut result = None;
        if node.format == sys::mpv_format_MPV_FORMAT_NODE_MAP && !node.u.list.is_null() {
            let map = &*node.u.list;
            if !map.keys.is_null() && !map.values.is_null() {
                for i in 0..map.num.max(0) as usize {
                    let key = *map.keys.add(i);
                    let value = &*map.values.add(i);
                    if !key.is_null()
                        && std::ffi::CStr::from_ptr(key) == c"fw-bytes"
                        && value.format == sys::mpv_format_MPV_FORMAT_INT64
                    {
                        result = Some(value.u.int64);
                        break;
                    }
                }
            }
        }
        sys::mpv_free_node_contents(&mut node);
        result
    }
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
                    r.sample(&m, 50.);
                }
                match m.wait_event(0.05) {
                    Some(Ok(Event::FileLoaded)) => {
                        r.ready();
                        r.sample(&m, 50.);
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

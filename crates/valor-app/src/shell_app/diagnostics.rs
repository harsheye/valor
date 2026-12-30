use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{Mutex, mpsc::{self, SyncSender, Receiver}},
    time::{Duration, Instant},
};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{Layer, layer::Context};
use valor_core::settings::{DiagnosticSettings as Options, Settings};

const LIMIT: u64 = 5 * 1024 * 1024;
static EVENTS: Mutex<Option<SyncSender<Entry>>> = Mutex::new(None);

pub struct SafeEvents;

struct Entry {
    level: Level,
    module: &'static str,
    line: u32,
    token: Option<u64>,
}

impl tracing::field::Visit for Entry {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        if field.name() == "token" { self.token = Some(value); }
    }
    // Never format arbitrary messages, media paths, URLs, credentials or errors.
    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

impl<S: Subscriber> Layer<S> for SafeEvents {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        let Some(module) = meta.module_path() else { return };
        if !module.starts_with("valor_") { return; }
        let Ok(sender) = EVENTS.lock() else { return };
        let Some(tx) = sender.as_ref() else { return };
        let mut entry = Entry {
            level: *meta.level(), module, line: meta.line().unwrap_or(0), token: None,
        };
        event.record(&mut entry);
        let _ = tx.try_send(entry);
    }
}

struct Disk {
    file: File,
    remaining: u64,
    html: bool,
}

impl Disk {
    fn open(opts: &Options) -> io::Result<Self> {
        let html = opts.log_format_idx == 1;
        let path = if opts.log_file.trim().is_empty() {
            Settings::config_path().map_err(|_| io::ErrorKind::NotFound)?
                .with_file_name(if html { "Valor.html" } else { "Valor.log" })
        } else {
            PathBuf::from(opts.log_file.trim())
        };
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !path.is_absolute() || !matches!(ext.to_ascii_lowercase().as_str(), "log" | "txt" | "html") {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).ok_or(io::ErrorKind::InvalidInput)?;
        let mut open = OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        for n in 0..1000 {
            let output = if n == 0 { path.clone() } else { path.with_file_name(format!("{stem}-{n}.{ext}")) };
            match open.open(output) {
                Ok(mut file) => {
                    let header = if html { "<!doctype html><meta charset=utf-8><title>Valor</title>\n" } else { "Valor diagnostics\n" };
                    file.write_all(header.as_bytes())?;
                    return Ok(Self { file, remaining: LIMIT - header.len() as u64, html });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn write(&mut self, line: &str) -> io::Result<()> {
        let text = if self.html {
            let escaped = line.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            format!("<div><code>{escaped}</code></div>\n")
        } else { format!("{line}\n") };
        self.remaining = self.remaining.checked_sub(text.len() as u64).ok_or(io::ErrorKind::FileTooLarge)?;
        self.file.write_all(text.as_bytes())
    }
}

#[cfg(unix)]
fn system(opts: &Options, level: Level, line: &str) {
    let facility = match opts.syslog_facility_idx { 1 => libc::LOG_DAEMON, 2 => libc::LOG_LOCAL0, _ => libc::LOG_USER };
    let priority = match level {
        Level::ERROR => libc::LOG_ERR, Level::WARN => libc::LOG_WARNING,
        Level::INFO => libc::LOG_INFO, _ => libc::LOG_DEBUG,
    };
    if let Ok(text) = std::ffi::CString::new(format!("{}: {line}", opts.identity())) {
        // Fixed format and a live NUL-terminated argument for the duration of the call.
        unsafe { libc::syslog(facility | priority, c"%s".as_ptr(), text.as_ptr()) };
    }
}

fn run(opts: Options, events: Receiver<Entry>, notices: SyncSender<String>) {
    let threshold = [Level::ERROR, Level::WARN, Level::INFO, Level::DEBUG]
        .get(opts.log_details_idx).copied().unwrap_or(Level::ERROR);
    let mut disk = None;
    let mut failed = false;
    let mut warned: Option<Instant> = None;
    #[cfg(not(unix))]
    if opts.write_syslog { let _ = notices.try_send("System logging requires Unix.".into()); }
    for entry in events {
        let line = format!("{} {} {}:{}{}", chrono::Utc::now().to_rfc3339(), entry.level,
            entry.module, entry.line, entry.token.map(|t| format!(" playback={t}")).unwrap_or_default());
        if opts.show_minor_warnings && entry.level == Level::WARN && entry.module.starts_with("valor_player")
            && warned.is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) {
            let _ = notices.try_send(format!("Playback warning at {}:{}", entry.module, entry.line));
            warned = Some(Instant::now());
        }
        #[cfg(unix)]
        if opts.write_syslog && (entry.level <= Level::INFO || opts.syslog_debug) {
            system(&opts, entry.level, &line);
        }
        if !opts.save_log || failed || entry.level > threshold { continue; }
        let result = match disk.get_or_insert_with(|| Disk::open(&opts)) {
            Ok(file) => file.write(&line),
            Err(error) => Err(io::Error::from(error.kind())),
        };
        if let Err(error) = result {
            failed = true;
            let _ = notices.try_send(format!("Diagnostic log stopped ({:?}). Check path, permissions and size.", error.kind()));
        }
    }
}

#[derive(Default)]
pub(super) struct Log {
    active: Options,
    notices: Option<Receiver<String>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Log {
    pub(super) fn update(&mut self, settings: &Settings) -> Option<String> {
        let defaults = Options::default();
        let opts = if settings.skin_id == "vlc" { &settings.vlc_log } else { &defaults };
        if &self.active != opts {
            self.stop();
            self.active = opts.clone();
            if opts.save_log || opts.write_syslog || opts.show_minor_warnings {
                let (send, events) = mpsc::sync_channel(512);
                let (notify, notices) = mpsc::sync_channel(8);
                let config = opts.clone();
                match std::thread::Builder::new().name("valor-diagnostics".into())
                    .spawn(move || run(config, events, notify)) {
                    Ok(worker) => {
                        self.worker = Some(worker);
                        self.notices = Some(notices);
                        *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(send);
                        tracing::info!("Diagnostic settings applied");
                    }
                    Err(error) => {
                        tracing::warn!(cause = ?error.kind(), "Diagnostic worker unavailable");
                        return Some("Could not start diagnostic logging".into());
                    }
                }
            }
        }
        self.notices.as_ref()?.try_recv().ok()
    }

    fn stop(&mut self) {
        if let Some(worker) = self.worker.take() {
            *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.notices = None;
            if worker.is_finished() { let _ = worker.join(); }
        }
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        let worker = self.worker.take();
        if let Some(worker) = worker {
            *EVENTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
            let _ = worker.join();
        }
    }
}

#[test]
fn vlc_diagnostic_file_privacy_and_limits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.html");
    std::fs::write(&path, "existing").unwrap();
    let mut opts = Options { save_log: true, log_format_idx: 1, log_file: path.to_str().unwrap().into(),
        syslog_identity: "bad\nidentity".into(), ..Default::default() };
    assert_eq!(opts.identity(), "Valor");
    let mut disk = Disk::open(&opts).unwrap();
    disk.write("<test>&").unwrap();
    disk.remaining = 1;
    assert!(disk.write("full").is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "existing");
    let html = std::fs::read_to_string(dir.path().join("session-1.html")).unwrap();
    assert!(html.contains("&lt;test&gt;&amp;"));
    opts.log_file = "relative.log".into();
    assert!(Disk::open(&opts).is_err());
}

#[test]
fn vlc_diagnostic_subscriber_filters_and_redacts() {
    use tracing_subscriber::prelude::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.log");
    let mut settings = Settings::default();
    settings.skin_id = "vlc".into();
    settings.vlc_log.save_log = true;
    settings.vlc_log.log_file = path.to_str().unwrap().into();
    let mut log = Log::default();
    tracing::subscriber::with_default(tracing_subscriber::registry().with(SafeEvents), || {
        log.update(&settings);
        tracing::info!(token = 17_u64, "filtered");
        tracing::error!(token = 42_u64, url = "private.example", "sensitive");
    });
    let worker = log.worker.take().unwrap();
    *EVENTS.lock().unwrap() = None;
    worker.join().unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("ERROR") && text.contains("playback=42"));
    for unwanted in ["private.example", "sensitive", "playback=17"] {
        assert!(!text.contains(unwanted));
    }
}

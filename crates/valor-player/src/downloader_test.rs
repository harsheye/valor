//! One cold run in a dedicated child process. Only read from the local
//! playback proxy so helper traffic and cached islands cannot inflate results.
use crate::{
    disk_cache::Session,
    remote_zip::{self, InspectedSource, Source, Stream},
};
use std::{
    io::Read,
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};
use valor_core::settings::{Downloader, NetworkCache};

static ROOT: OnceLock<PathBuf> = OnceLock::new();
#[cfg(not(test))]
pub(crate) fn root() -> Option<PathBuf> {
    ROOT.get().cloned()
}
pub(crate) fn isolated() -> bool {
    ROOT.get().is_some()
}

enum Proxy {
    Direct(Session),
    Zip(Stream),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub enum Reading {
    Sample {
        seconds: f64,
        mbps: f64,
    },
    Complete {
        mbps: f64,
        first: f64,
        peak: Option<usize>,
        retries: Option<u64>,
        playback: Option<f64>,
        small: bool,
    },
    Failed(String),
}

pub fn run(
    input: String,
    policy: Downloader,
    root: PathBuf,
    duration: f64,
    mut emit: impl FnMut(Reading),
) -> Result<String, &'static str> {
    ROOT.set(root).map_err(|_| "Already tested")?;
    let config = NetworkCache {
        disk_mb: 128,
        disk_forward_pct: 75,
        ram_mib: 32,
        retention_minutes: 0,
        downloader: policy,
        lock_downloader: true,
        ..Default::default()
    };
    let opened = Instant::now();
    let (proxy, size) = match remote_zip::inspect_source(input)
        .map_err(|_| "Cannot inspect link. Check access or expiry.")?
    {
        InspectedSource::Direct(d) => {
            let s = Session::start_with_resume(&d.url, config, false)
                .ok_or("Unsupported direct link")?;
            if duration > 0. {
                s.set_duration(duration);
            }
            (Proxy::Direct(s), d.size_bytes)
        }
        InspectedSource::List(list) => {
            let (index, e) = list
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.supported)
                .max_by_key(|(_, e)| e.size)
                .ok_or("No playable ZIP entry")?;
            let size = e.size;
            let Source::Play(stream) = list
                .select_with_cache(index, config)
                .map_err(|_| "Cannot open ZIP entry")?
            else {
                return Err("Cannot open ZIP");
            };
            (Proxy::Zip(stream), Some(size))
        }
    };
    let (url, kind) = match &proxy {
        Proxy::Direct(s) => (&s.url, "Direct"),
        Proxy::Zip(s) => (&s.url, "ZIP"),
    };
    let target = size.unwrap_or(u64::MAX).min(64 << 20);
    if target == 0 {
        return Err("Empty file");
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .into();
    let start = Instant::now();
    let mut response = agent
        .get(url)
        .header("Range", &format!("bytes=0-{}", target - 1))
        .call()
        .map_err(|_| "Link failed or timed out")?;
    if response.status().as_u16() != 206 {
        return Err("Source does not support range playback");
    }
    let mut reader = response.body_mut().as_reader();
    let snapshot = crate::PlayerSnapshot {
        state: crate::PlaybackState::Buffering,
        remote_starving: true,
        duration_secs: duration,
        ..Default::default()
    };
    let mut buf = [0u8; 65536];
    let mut bytes = 0;
    let mut sample = (0., 0u64);
    let mut first = None;

    let mut tick = None;
    while bytes < target && start.elapsed() < Duration::from_secs(20) {
        if tick.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(40)) {
            tick = Some(Instant::now());
            if let Proxy::Zip(s) = &proxy {
                s.update_playback(url, &snapshot, None, false, false, &Default::default());
            }
        }
        let n = reader
            .read(&mut buf)
            .map_err(|_| "Read interrupted or timed out")?;
        if n == 0 {
            return Err("Source ended early");
        }
        bytes += n as u64;
        first.get_or_insert(opened.elapsed());
        let seconds = start.elapsed().as_secs_f64();
        let dt = seconds - sample.0;
        if dt >= 0.25 || (bytes == target && (dt >= 0.05 || sample.1 == 0)) {
            emit(Reading::Sample {
                seconds,
                mbps: (bytes - sample.1) as f64 / 1e6 / dt.max(1e-6),
            });
            sample = (seconds, bytes);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let stats = (0..10).find_map(|_| {
        let stats = match &proxy {
            Proxy::Direct(s) => s.range_stats().map(|(_, _, v)| v),
            Proxy::Zip(s) => s.range_stats(url),
        };
        if stats.is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        stats
    });
    if stats
        .and_then(|s| s.downloader)
        .is_some_and(|actual| actual != policy)
    {
        return Err("Selected downloader was not applied");
    }
    let counts = stats.map_or_else(
        || "connection data unavailable".to_owned(),
        |s| {
            format!(
                "peak {} connections · {} retries",
                s.peak_connections, s.retries
            )
        },
    );
    let first = first.ok_or("No media received")?.as_secs_f64();
    let mb = bytes as f64 / 1e6;
    let small = size.is_some_and(|s| s < 64 << 20);
    emit(Reading::Complete {
        mbps: mb / elapsed,
        first,
        peak: stats.map(|s| s.peak_connections),
        retries: stats.map(|s| s.retries),
        playback: size
            .filter(|_| duration > 0.)
            .map(|n| n as f64 / 1e6 / duration),
        small,
    });
    let note = if small {
        " · small file uses shared scheduling"
    } else {
        ""
    };
    Ok(format!("{kind} · {:.2} MB/s · first data {first:.2}s · {mb:.1} MB in {elapsed:.1}s · {counts}{note}",mb/elapsed))
}

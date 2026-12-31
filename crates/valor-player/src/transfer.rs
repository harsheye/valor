use parking_lot::Mutex;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TransferStats {
    pub bytes: u64,
    pub bytes_per_second: u64,
    pub estimated: bool,
}

/// Point-in-time cache statistics. Only the consecutive bytes at the
/// decoder cursor count toward the ready prefix, never later range islands.
#[derive(Clone, Copy, Debug, Default)]
pub struct RangeStats {
    pub downloader: Option<valor_core::settings::Downloader>,
    pub media_bytes_per_second: u64,
    pub cooldown_secs: u64,
    pub peak_connections: usize,
    pub ready_bytes: u64,
    pub cache_hits: u64,
    pub retries: u64,
}

/// Count upstream payload only. Group concurrent reads in 50 ms buckets so
/// the last second is bounded even during high-throughput prefetch.
#[derive(Default)]
pub(crate) struct Meter(Mutex<Window>, std::sync::atomic::AtomicUsize, std::sync::atomic::AtomicUsize, pub(crate) std::sync::atomic::AtomicBool);

pub(crate) struct Request<'a>(&'a Meter);

impl Drop for Request<'_> {
    fn drop(&mut self) {
        self.0 .1.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Window {
    downloader: Option<valor_core::settings::Downloader>,
    media_bytes_per_second: u64,
    total: u64,
    cache_hits: u64,
    retries: u64,
    deferred: Option<Instant>,
    hedged: bool,
    recent: VecDeque<(Instant, u64)>,
}

impl Meter {
    pub fn seek(&self) {
        let mut w = self.0.lock();
        w.recent.clear();
        w.hedged = false;
    }
    pub fn hedge(&self) -> bool {
        let mut w = self.0.lock();
        if w.hedged || w.deferred.is_some_and(|t| t > Instant::now()) {
            return false;
        }
        w.hedged = true;
        true
    }
    pub fn hit(&self) {
        self.0.lock().cache_hits += 1;
    }
    pub fn retry(&self) {
        self.0.lock().retries += 1;
    }
    pub fn scheduling(&self, downloader: Option<crate::range_plan::Policy>, media_rate: f64) {
        let mut w = self.0.lock();
        w.downloader = downloader;
        w.media_bytes_per_second = media_rate as u64;
    }

    pub fn ranges(&self, ready_bytes: u64) -> RangeStats {
        let w = self.0.lock();
        RangeStats {
            ready_bytes,
            cache_hits: w.cache_hits,
            retries: w.retries,
            peak_connections: self.2.load(std::sync::atomic::Ordering::Relaxed),
            downloader: w.downloader,
            media_bytes_per_second: w.media_bytes_per_second,
            cooldown_secs: w.deferred.map_or(0, |t| t.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64),
        }
    }

    pub fn defer_until(&self, deadline: Instant) {
        let mut w = self.0.lock();
        w.deferred = w.deferred.max(Some(deadline));
    }

    pub fn cooldown(&self, now: Instant) -> Option<Duration> {
        self.0.lock().deferred.filter(|t| *t > now).map(|t| t - now)
    }

    pub fn begin(&self) -> Request<'_> {
        let active = self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.2.fetch_max(active, std::sync::atomic::Ordering::Relaxed);
        Request(self)
    }

    pub fn active(&self) -> usize {
        self.1.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn record(&self, bytes: usize) {
        let mut w = self.0.lock();
        w.add(Instant::now(), bytes as u64);
    }

    pub fn stats(&self) -> TransferStats {
        self.0.lock().sample(Instant::now())
    }
}

impl Window {
    fn prune(&mut self, now: Instant) {
        while self
            .recent
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) >= Duration::from_secs(1))
        {
            self.recent.pop_front();
        }
    }

    fn add(&mut self, now: Instant, bytes: u64) {
        self.total += bytes;
        self.prune(now);
        match self.recent.back_mut() {
            Some((t, n)) if now.duration_since(*t) < Duration::from_millis(50) => *n += bytes,
            _ => self.recent.push_back((now, bytes)),
        }
    }

    fn sample(&mut self, now: Instant) -> TransferStats {
        self.prune(now);
        TransferStats {
            bytes: self.total,
            bytes_per_second: self.recent.iter().map(|(_, n)| n).sum(),
            estimated: false,
        }
    }
}

#[test]
fn transfer_speed_decays_without_losing_usage() {
    let mut w = Window::default();
    let now = Instant::now();
    w.add(now, 800);
    w.add(now + Duration::from_millis(500), 200);
    assert_eq!(
        w.sample(now + Duration::from_millis(800)).bytes_per_second,
        1000
    );
    assert_eq!(w.sample(now + Duration::from_secs(1)).bytes_per_second, 200);
    let idle = w.sample(now + Duration::from_secs(2));
    assert_eq!((idle.bytes, idle.bytes_per_second), (1000, 0));
}

#[test]
fn active_requests_follow_lifetimes() {
    let meter = Meter::default();
    let one = meter.begin();
    {
        let _two = meter.begin();
        assert_eq!(meter.active(), 2);
    }
    assert_eq!(meter.active(), 1);
    drop(one);
    assert_eq!(meter.active(), 0);
}

#[test]
fn overlapping_throttle_responses_keep_the_later_deadline() {
    let meter = Meter::default();
    let now = Instant::now();
    meter.defer_until(now + Duration::from_secs(4));
    meter.defer_until(now + Duration::from_secs(1));
    assert_eq!(meter.cooldown(now), Some(Duration::from_secs(4)));
    assert_eq!(meter.cooldown(now + Duration::from_secs(4)), None);
}

#[test]
fn seek_forgets_speed_but_keeps_totals_and_throttling() {
    let meter = Meter::default();
    meter.record(1234);
    meter.hit();
    meter.retry();
    let now = Instant::now();
    meter.defer_until(now + Duration::from_secs(60));
    meter.seek();
    assert_eq!(meter.stats().bytes_per_second, 0);
    assert_eq!(meter.stats().bytes, 1234);
    assert_eq!(meter.ranges(0).cache_hits, 1);
    assert_eq!(meter.ranges(0).retries, 1);
    assert!(!meter.hedge());
}

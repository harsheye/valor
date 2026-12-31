//! ZIP read-ahead runs independently of loopback socket backpressure.
use super::scheduler::{self, Request, CONNECTIONS};
use super::{Media, Page, PAGE};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub focus: u64,
    pub rate: f64,
    pub until_skip: Option<f64>,
    pub updated: Instant,
}

impl Window {
    fn end(self, capacity: u64, size: u64) -> u64 {
        let mut end = self.focus.saturating_add(capacity).min(size);
        if let Some(seconds) = self.until_skip {
            // Never serve a time estimate as a seek. Leave a margin for VBR
            // and only prefetch whole pages before the marker.
            // A fixed 20-second cutoff starved slow origins near the skip.
            let margin = (seconds * 0.1).clamp(3., 20.);
            let safe = (seconds - margin).max(0.) * self.rate;
            end = end.min(self.focus.saturating_add(safe as u64) / PAGE * PAGE);
        }
        end
    }

    fn stride(self) -> u64 {
        ((60. * self.rate / PAGE as f64).round() as u64)
            .max(1)
            .saturating_mul(PAGE)
    }
}

#[derive(Default)]
pub(super) struct BatchSignal {
    done: Mutex<bool>,
    wake: parking_lot::Condvar,
}

impl BatchSignal {
    pub fn mark_done(&self) {
        let mut done = self.done.lock();
        *done = true;
        self.wake.notify_all();
    }

    pub fn wait(&self) {
        let mut done = self.done.lock();
        while !*done {
            self.wake.wait(&mut done);
        }
    }
}

type PendingPages = BTreeMap<u64, (Page, Arc<Request>, Option<Arc<BatchSignal>>)>;

#[derive(Default)]
pub(super) struct Prefetch {
    pub access: Arc<super::origin::Access>,
    pub epoch: AtomicU64,
    pub owner: std::sync::OnceLock<std::sync::Weak<Media>>,
    pub generation: std::sync::atomic::AtomicU64,
    pub promoted: std::sync::atomic::AtomicBool,
    pub retired: std::sync::atomic::AtomicBool,
    pub landing: Mutex<Option<u64>>,
    pub window: Mutex<Option<Window>>,
    pub streaming: std::sync::atomic::AtomicBool,
    pub reader: AtomicU64,
    pub hold: Mutex<crate::disk_cache::SeekHold>,
    pub seeking: std::sync::atomic::AtomicBool,
    pub low: std::sync::atomic::AtomicBool,
    pub pressure: std::sync::atomic::AtomicBool,
    pub anchor: Mutex<Option<(f64, u64)>>,
    pub offsets: Mutex<Vec<u64>>,
    pub pending: Mutex<PendingPages>,
    state: Mutex<State>,
    pub next: Mutex<Option<Next>>,
}

#[derive(Default)]
pub(super) struct Next {
    pub enabled: bool,
    pub prepare: bool,
    pub handoff: Option<Instant>,
    pub opening: super::Opening,
    pub header: Option<Option<f64>>,
    pub running: Vec<u64>,
    pub disk_jobs: bool,
    pub state: State,
    pub route: String,
    // Each attempt owns a unique reservation. Failed attempts release
    // their slot without retrying on every playback tick.
    pub reservation: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub probe: Arc<Request>,
    pub opening_media: Arc<std::sync::OnceLock<super::Result<Arc<Media>>>>,
    pub media: Option<Arc<Media>>,
}

#[derive(Default)]
pub(super) struct State {
    // Page offsets currently being fetched by background workers.
    running: Vec<u64>,
    // Exact count of active background jobs (single-page or coalesced batch).
    running_workers: usize,
    // Current concurrency target; starts at 1 and only grows when throughput improves.
    workers: usize,
    frontier: crate::range_plan::Frontier,
    selector: crate::range_plan::Selector,
    // Timestamp of the last throughput measurement sample.
    sample: Option<Instant>,
    // Cumulative byte counter at the last sample (used to compute interval throughput).
    last_bytes: u64,
    // Throughput (bytes/sec) achieved before the most recent connection step.
    prev_bps: u64,
    // Consecutive intervals that did not beat the previous baseline by at least 15%.
    stagnant: u8,
    // Cooldown window after hitting flat or declining speed so slow origins aren't flooded.
    probe_cooldown_until: Option<Instant>,
    // Per-page retry backoff timestamps after transient range errors.
    retry: BTreeMap<u64, Instant>,
    // Last quantized playhead focus offset used to detect seeks.
    last_focus: Option<u64>,
    // Last time disk cache offsets were published for the timeline UI.
    published: Option<Instant>,
}

impl State {
    // Wait at least 2 seconds between adjustments so TCP slow-start and TLS handshakes settle.
    const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);
    // Pause probing for 10 seconds once extra connections stop improving speed.
    const PROBE_COOLDOWN: Duration = Duration::from_secs(10);

    fn adjust(&mut self, now: Instant, total_bytes: u64) {
        // Keep one worker available even after a reset.
        self.workers = self.workers.max(1);
        let Some(prev_at) = self.sample else {
            self.sample = Some(now);
            self.last_bytes = total_bytes;
            return;
        };
        let elapsed = now.duration_since(prev_at);
        if elapsed < Self::SAMPLE_INTERVAL {
            return;
        }
        // Compute measured upstream bytes/sec across the completed sampling window.
        let delta_bytes = total_bytes.saturating_sub(self.last_bytes);
        let bps = (delta_bytes as f64 / elapsed.as_secs_f64().max(0.1)) as u64;
        self.sample = Some(now);
        self.last_bytes = total_bytes;

        // If no data arrived during this window, do not pile more connections onto a stalled link.
        if bps == 0 {
            self.workers = self.workers.saturating_sub(1).max(1);
            self.probe_cooldown_until = Some(now + Self::PROBE_COOLDOWN);
            return;
        }
        // Respect any active cooldown before probing another connection.
        if self.probe_cooldown_until.is_some_and(|until| now < until) {
            return;
        }
        // Re-establish a baseline after congestion. A stale high-water mark
        // otherwise prevents a slow connection from ever probing again.
        if self.probe_cooldown_until.take().is_some() {
            self.prev_bps = 0;
            self.stagnant = 0;
        }
        // Record the 1-connection baseline first, then carefully step up by +1 (not x2).
        if self.prev_bps == 0 {
            self.prev_bps = bps;
            if self.workers == 1 {
                self.workers = 2;
            }
            return;
        }
        // Grow by +1 only when measured throughput actually improved by >= 15%.
        if bps >= self.prev_bps.saturating_mul(115) / 100 {
            self.prev_bps = bps;
            self.stagnant = 0;
            self.workers = (self.workers + 1).min(crate::range_plan::MAX_WORKERS).min(CONNECTIONS - 1);
        // Step back down by -1 when adding a connection hurt speed by > 10% (contention/throttling).
        } else if bps.saturating_mul(110) / 100 < self.prev_bps {
            self.prev_bps = bps;
            self.stagnant = self.stagnant.saturating_add(1);
            self.workers = self.workers.saturating_sub(1).max(1);
            self.probe_cooldown_until = Some(now + Self::PROBE_COOLDOWN);
        // Keep current concurrency when speed is flat, and pause probing after two flat windows.
        } else {
            self.stagnant = self.stagnant.saturating_add(1);
            if self.stagnant >= 2 {
                self.workers = self.workers.saturating_sub(1).max(1);
                self.stagnant = 0;
                self.probe_cooldown_until = Some(now + Self::PROBE_COOLDOWN);
            }
        }
    }

    fn prioritize(&mut self, first: u64, end: u64) -> u64 {
        // Only bypass the local page retry timer. fill checks the origin
        // deadline before taking this lock, and the HTTP layer checks again.
        self.retry.remove(&first);
        crate::range_plan::gap_limit(first, end)
    }

    fn failed(&mut self, base: u64, now: Instant) {
        self.workers = self.workers.saturating_sub(1).max(1);
        self.probe_cooldown_until = Some(now + Self::PROBE_COOLDOWN);
        eprintln!("cache_miss source=zip offset={base} cause=prefetch_failed");
        self.retry.insert(base, now + Duration::from_secs(5));
    }

    fn reset(
        &mut self,
        epoch: &AtomicU64,
        pending: &Mutex<PendingPages>,
        cancel_all: bool,
    ) {
        epoch.fetch_add(1, Ordering::AcqRel);
        // The old throughput sample describes a different read window.
        self.frontier = Default::default();
        self.selector.interrupt();
        self.workers = 1;
        self.sample = None;
        self.prev_bps = 0;
        self.stagnant = 0;
        self.probe_cooldown_until = None;
        self.running.clear();
        self.running_workers = 0;
        self.retry.clear();
        self.last_focus = None;
        for (_, request, _) in pending.lock().values() {
            if cancel_all {
                request.cancel();
            } else {
                request.cancel_speculative();
            }
        }
        scheduler::wake();
    }
}

// The first two connections always hold highest priority on the earliest
// missing pages near the playhead. Additional readers stripe every 60 seconds
// beyond the active window so completed stripes release workers to later gaps.
#[cfg(test)]
fn targets(
    start: u64,
    end: u64,
    stride: u64,
    count: usize,
    running: &[u64],
    cached: impl FnMut(u64) -> bool,
) -> Vec<u64> {
    targets_with_mode(start, end, stride, count, running, false, cached)
}

/// Select the next pages to fetch. When `sequential_only` is true (startup,
/// right after a random skip, or whenever the playhead cushion is thin), every
/// slot fills the earliest missing pages contiguously instead of jumping ahead
/// into 60-second stripes that starve the playhead and leave fragmented dots.
fn targets_with_mode(
    start: u64,
    end: u64,
    stride: u64,
    count: usize,
    running: &[u64],
    sequential_only: bool,
    mut cached: impl FnMut(u64) -> bool,
) -> Vec<u64> {
    let mut result = Vec::new();
    // Strictly sequential mode: fill consecutive missing pages straight from `start`
    // so playback right after a skip/seek recovers without a buffering spinner.
    if sequential_only {
        let mut page = start;
        while result.len() < count && page < end {
            if !running.contains(&page) && !result.contains(&page) && !cached(page) {
                result.push(page);
            }
            page = page.saturating_add(PAGE);
        }
        return result;
    }
    // Priority 1 & 2: fill the earliest two missing pages closest to playback.
    let mut priority_running = 0usize;
    let mut page = start;
    while page < end && result.len() < count {
        if cached(page) {
            page = page.saturating_add(PAGE);
            continue;
        }
        if running.contains(&page) {
            priority_running += 1;
        } else if priority_running + result.len() < 2 {
            result.push(page);
        } else {
            break;
        }
        if priority_running + result.len() >= 2 {
            break;
        }
        page = page.saturating_add(PAGE);
    }
    // When only 1-2 connections are active (initial loadup or slow link), fetch strictly
    // sequentially from `start` so the buffer grows contiguously instead of leaving sparse dots.
    if count <= 2 && running.len() < 2 {
        let mut page = start;
        while result.len() < count && page < end {
            if !running.contains(&page) && !result.contains(&page) && !cached(page) {
                result.push(page);
            }
            page = page.saturating_add(PAGE);
        }
        return result;
    }
    let mut stripe = start;
    while stripe < end && result.len() < count {
        let limit = stripe.saturating_add(stride).min(end);
        if !running.iter().any(|&p| p >= stripe && p < limit)
            && !result.iter().any(|&p| p >= stripe && p < limit)
        {
            let mut page = stripe;
            while page < limit && cached(page) {
                page = page.saturating_add(PAGE);
            }
            if page < limit {
                result.push(page);
            }
        }
        stripe = limit;
    }
    // A short disk window may hold less than 60 seconds. Use spare
    // connections on the earliest gaps rather than serializing the tail.
    let mut page = start;
    while result.len() < count && page < end {
        if !running.contains(&page) && !result.contains(&page) && !cached(page) {
            result.push(page);
        }
        page = page.saturating_add(PAGE);
    }
    result
}

impl Media {
    pub(super) fn cancel_reads(&self) {
        self.meter.seek();
        self.prefetch.streaming.store(false, Ordering::Relaxed);
        *self.prefetch.anchor.lock() = None;
        self.prefetch
            .state
            .lock()
            .reset(&self.prefetch.epoch, &self.prefetch.pending, true);
    }

    // Leaving playback releases origin work without destroying the warm
    // proxy. A fresh GET can still reuse the completed pages.
    pub(super) fn release_readers(&self) {
        self.prefetch.reader.fetch_add(1, Ordering::AcqRel);
        self.prefetch.streaming.store(false, Ordering::Relaxed);
        self.prefetch
            .state
            .lock()
            .reset(&self.prefetch.epoch, &self.prefetch.pending, true);
    }

    pub(super) fn retire(&self) {
        self.prefetch.retired.store(true, Ordering::Release);
        self.release_readers();
    }

    pub(super) fn epoch(&self) -> u64 {
        self.prefetch.epoch.load(Ordering::Acquire)
    }

    pub(super) fn disk_focus(&self) -> u64 {
        let active = self.active_pos.load(Ordering::Relaxed);
        let streaming = self.prefetch.streaming.load(Ordering::Relaxed);
        self.prefetch.window.lock().map_or(active, |w| {
            if streaming {
                w.focus.min(active)
            } else {
                w.focus
            }
        })
    }

    // Only yield the downloader when the active forward window is full.
    pub(super) fn fill(self: &Arc<Self>) -> bool {
        let Some(mut window) = *self.prefetch.window.lock() else {
            return false;
        };
        let now = Instant::now();
        if window.updated.elapsed() > Duration::from_secs(2) {
            return false;
        }
        if self.prefetch.access.denied.load(Ordering::Acquire) { return false; }
        if self.meter.cooldown(now).is_some() {
            let mut state = self.prefetch.state.lock();
            state.selector.interrupt();
            state.workers = 1;
            state.probe_cooldown_until = Some(now + State::PROBE_COOLDOWN);
            return false;
        }
        let mut state = self.prefetch.state.lock();
        let focus = if self.prefetch.streaming.load(Ordering::Relaxed) {
            self.active_pos.load(Ordering::Relaxed)
        } else {
            window.focus
        };
        window.focus = focus / PAGE * PAGE;
        // A fast reader can advance many pages per tick. A new streaming
        // GET resets its own generation, so don't cancel a healthy batch.
        if !self.prefetch.streaming.load(Ordering::Relaxed) && state
            .last_focus
            .is_some_and(|last| last.abs_diff(window.focus) > 4 * PAGE)
        {
            state.reset(&self.prefetch.epoch, &self.prefetch.pending, false);
        }
        state.last_focus = Some(window.focus);
        state.retry.retain(|_, until| *until > now);
        let Some(guard) = self.disk.try_lock() else {
            return false;
        };
        let disk = guard.as_ref();
        let config = *self.config.lock();
        let capacity = match disk {
            Some(disk) => disk.forward_bytes(),
            None => {
                self.prefetch.offsets.lock().clear();
                if !self.prefetch.streaming.load(Ordering::Relaxed) { return state.running.is_empty(); }
                let pages = super::ram_budget(config).0 * config.normalized().ram_forward_pct as usize / 100;
                pages.max(1) as u64 * PAGE
            }
        };
        if state
            .published
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
        {
            if let Some(disk) = disk { *self.prefetch.offsets.lock() = disk.offsets(); }
            state.published = Some(now);
        }
        // Keep forward prefetch within ~180s (min 32 MiB) inside the disk budget
        // so aggressive lookahead does not churn the cache and evict pages at playback.
        let horizon = ((180.0 * window.rate) as u64).max(32 << 20);
        let end = window.end(capacity.min(horizon), self.e.size);
        // A disk eviction can leave a valid RAM page. Skip it until it
        // leaves RAM too, otherwise each tick would submit the same hit.
        let ram = self
            .cache
            .lock()
            .iter()
            .map(|(p, _)| *p)
            .collect::<Vec<_>>();
        let cached = |base| disk.is_some_and(|d| d.contains(base));
        let mut first = window.focus;
        while first < end && (cached(first) || ram.contains(&first)) {
            first += PAGE;
        }
        if first >= end {
            // A filled window should not carry slow samples into a later miss.
            state.frontier = Default::default();
            state.selector.interrupt();
            state.workers = 1;
            state.sample = None;
            state.last_bytes = 0;
            state.prev_bps = 0;
            state.stagnant = 0;
            state.probe_cooldown_until = None;
            return state.running.is_empty();
        }
        let end = state.prioritize(first, end);
        let small = self.e.size < 128 * PAGE;
        let urgent_seconds = 10.;
        let urgent = window.rate == 0. || self.prefetch.pressure.load(Ordering::Relaxed)
            || first.saturating_sub(window.focus) < (window.rate * urgent_seconds) as u64;
        let plan = state.frontier.plan(now, window.focus, first, window.rate);
        let bytes = self.meter.stats().bytes;
        let eligible = !small && state.retry.is_empty();
        let previous = state.selector.policy();
        state.selector.configure(config.downloader, config.lock_downloader);
        if self.meter.3.load(Ordering::Acquire) { state.selector.transport_failed(); }
        let policy = state.selector.observe(now, bytes, first, window.rate, eligible);
        self.meter.scheduling((!small || policy == crate::range_plan::Policy::YtDlp).then_some(policy), window.rate);
        if policy != previous {
            state.sample = None;
            state.prev_bps = 0;
            state.stagnant = 0;
            state.workers = 1;
        }
        let conservative = !small && policy == crate::range_plan::Policy::Conservative;
        let workers = if !small && !conservative {
            if state.probe_cooldown_until.is_some_and(|until| now < until) {
                plan.workers.min(state.workers.max(1))
            } else {
                state.workers = plan.workers;
                plan.workers
            }
        } else {
            state.adjust(now, bytes);
            if conservative && urgent { 1 } else { state.workers.min(6) }
        };
        let end = if urgent { plan.recovery_end(first, end) } else { end };
        // A failed head may have lost its slot to speculative work.
        if state.running_workers >= workers && !state.running.contains(&first) {
            let pending = self.prefetch.pending.lock();
            if !pending.contains_key(&first) {
                if let Some((_, request, _)) = pending.range(first..).next_back().map(|(_,v)| v) {
                    request.cancel_speculative();
                }
            }
        }
        let length = plan.length;
        let batch_pages = if small || (conservative && !state.retry.is_empty()) {
            // Adaptive batches stop at each retry boundary below.
            1
        } else if conservative {
            if urgent || disk.is_none() { 1 } else { 8 }
        } else if disk.is_none() {
            (capacity / PAGE / workers as u64).clamp(1, length / PAGE)
        } else { length / PAGE };
        if batch_pages > 1 {
            // Coalesce contiguous missing 512 KiB pages into 4-32 MiB origin range reads
            // so high-RTT origins/Workers sustain browser-class throughput without
            // sacrificing 512 KiB random-seek granularity.
            let count = workers.saturating_sub(state.running_workers);
            if count == 0 {
                return false;
            }

            let mut batches: Vec<Vec<u64>> = Vec::with_capacity(count);
            let mut pending = self.prefetch.pending.lock();
            while batches.len() < count {
                let mut cursor = first;
                while cursor < end
                    && (cached(cursor)
                        || batches.iter().any(|b| b.contains(&cursor))
                        || ram.contains(&cursor)
                        || pending.contains_key(&cursor)
                        || state.running.contains(&cursor)
                        || state.retry.contains_key(&cursor))
                {
                    cursor += PAGE;
                }
                if cursor >= end {

                    break;
                }
                let mut group = Vec::with_capacity(batch_pages as usize);
                while (group.len() as u64) < batch_pages
                    && cursor < end
                    && !cached(cursor)
                    && !batches.iter().any(|b| b.contains(&cursor))
                    && !ram.contains(&cursor)
                    && !pending.contains_key(&cursor)
                    && !state.running.contains(&cursor)
                    && !state.retry.contains_key(&cursor)
                {
                    group.push(cursor);
                    cursor += PAGE;
                }
                if !group.is_empty() {
                    batches.push(group);
                }
            }
            let epoch = self.epoch();
            let mut to_spawn = Vec::with_capacity(batches.len());
            for bases in batches {
                if bases.len() == 1 {
                    to_spawn.push((bases, None));
                } else {
                    let req = Arc::new(Request::new(epoch, false));
                    let mut pages = Vec::with_capacity(bases.len());
                    let mut sigs = Vec::with_capacity(bases.len());
                    for &b in &bases {
                        eprintln!("cache_miss source=zip offset={b} cause=batch_uncached");
                        let page = Page::default();
                        let sig = Arc::new(BatchSignal::default());
                        pending.insert(b, (page.clone(), req.clone(), Some(sig.clone())));
                        pages.push(Arc::downgrade(&page));
                        sigs.push(sig);
                    }
                    to_spawn.push((bases, Some((pages, req, sigs))));
                }
            }
            drop(pending);
            drop(guard);
            for (bases, batch) in to_spawn {
                let media = self.clone();
                let bases_job = bases.clone();
                let batch_job = batch.clone();
                if !scheduler::submit(move || {
                    if let Some((pages, req, sigs)) = batch_job {
                        let result = media.fetch_page_batch(&bases_job, &pages, &req, &sigs, epoch);
                        let mut state = media.prefetch.state.lock();
                        if media.epoch() != epoch {
                            return;
                        }
                        state.running.retain(|p| !bases_job.contains(p));
                        state.running_workers = state.running_workers.saturating_sub(1);
                        if let Err(failed_at) = result {
                            media.meter.retry();
                            state.failed(failed_at, Instant::now());
                        }
                    } else {
                        let base = bases_job[0];
                        let result = media.fetch_page(base, Some(epoch));
                        let mut state = media.prefetch.state.lock();
                        if media.epoch() != epoch {
                            return;
                        }
                        state.running.retain(|&p| p != base);
                        state.running_workers = state.running_workers.saturating_sub(1);
                        if result.is_err() {
                            state.failed(base, Instant::now());
                        }
                    }
                }) {
                    if let Some((pages, _, sigs)) = batch {
                        let mut pending = self.prefetch.pending.lock();
                        for (&b, page) in bases.iter().zip(pages.iter()) {
                            if pending
                                .get(&b)
                                .is_some_and(|(p, _, _)| page.ptr_eq(&Arc::downgrade(p)))
                            {
                                pending.remove(&b);
                            }
                        }
                        for sig in sigs {
                            sig.mark_done();
                        }
                    }
                    break;
                }
                state.running.extend(bases);
                state.running_workers += 1;
            }
            return false;
        }
        let count = workers.saturating_sub(state.running_workers);
        if count == 0 {
            return false;
        }
        let pending = self.prefetch.pending.lock();
        // Always fill contiguously from `first` so parallel workers extend the
        // playable buffer instead of scattering 60s ticks that force cache churn.
        let jobs = targets_with_mode(
            first,
            end,
            window.stride(),
            count,
            &state.running,
            true,
            |p| {
                cached(p)
                    || ram.contains(&p)
                    || pending.contains_key(&p)
                    || state.retry.contains_key(&p)
            },
        );
        drop(pending);
        drop(guard);
        let epoch = self.epoch();
        for base in jobs {
            let media = self.clone();
            if !scheduler::submit(move || {
                let result = media.fetch_page(base, Some(epoch));
                let mut state = media.prefetch.state.lock();
                if media.epoch() != epoch {
                    return;
                }
                state.running.retain(|&p| p != base);
                state.running_workers = state.running_workers.saturating_sub(1);
                if result.is_err() {
                    state.failed(base, Instant::now());
                }
            }) {
                break;
            }
            state.running.push(base);
            state.running_workers += 1;
        }
        false
    }
}

impl Next {
    pub fn cancel(slot: &mut Option<Self>) {
        if let Some(next) = slot.take() {
            if let Some(media) = next.media {
                media.retire();
            }
            next.probe.cancel();
        }
    }

    pub fn matches(&self, media: &Media) -> bool {
        self.media
            .as_deref()
            .is_some_and(|m| std::ptr::eq(m, media))
    }

    // Limit speculation while the current episode is still downloading.
    pub(super) fn advance(&mut self, current: &Arc<Media>) {
        let Some(media) = self.media.clone() else {
            return;
        };
        if !self.enabled || self.opening.pending {
            return;
        }
        let now = Instant::now();
        self.state.retry.retain(|_, until| *until > now);
        let Some(header_duration) = self.header else {
            return;
        };
        let config = *current.config.lock();
        let focus = current.disk_focus();
        let Some(mut disk) = current.disk.try_lock() else {
            return;
        };
        let mut available;
        let mut jobs = Vec::new();
        let pages = self.opening.pages(media.e.size, header_duration);
        let mut cache = current.cache.lock();
        let warm = media.cache.lock();
        let limit = super::ram_budget(config).0;
        let forward =
            (limit * config.normalized().ram_forward_pct as usize / 100).clamp(1, limit - 1);
        let on_disk = disk.is_some();
        self.disk_jobs = on_disk;
        let staged = if let Some(d) = disk.as_mut() {
            let identity = Media::disk_identity(&media.archive, &media.e);
            if !d.stage(
                &identity,
                media.e.size,
                media.archive.tag.as_deref().unwrap_or(""),
            ) {
                return;
            }
            available = (d.spare_forward(focus) / PAGE) as usize;
            d.staged()
        } else {
            available = forward.saturating_sub(warm.len());
            None
        };
        // Page in the opening before handoff even when the disk window is full.
        // Use the same pending map as decoder probes and network workers.
        if self.prepare
            && on_disk
            && warm.len() < forward
            && self.running.is_empty()
            && (cache.len() + warm.len() < limit || cache.iter().any(|(p, _)| *p < focus))
        {
            if let Some(&base) = pages.iter().find(|&&base| {
                !warm.iter().any(|(p, _)| *p == base) && staged.is_some_and(|d| d.contains(base))
            }) {
                jobs.push(base);
            }
        }
        available = available.saturating_sub(self.running.len()).max(jobs.len());
        if available == 0 {
            return;
        }
        let now = Instant::now();
        // Gate next-episode prewarm concurrency on measured throughput as well.
        self.state.adjust(now, media.meter.stats().bytes);
        // Current playback and staged reads share the same link.
        let available_workers = 3usize.saturating_sub(current.meter.active());
        let count = available.min(self.state.workers.min(available_workers).saturating_sub(self.running.len()));
        if count == 0 {
            return;
        }
        for base in pages {
            if jobs.len() == count {
                break;
            }
            if self.state.retry.contains_key(&base)
                || self.running.contains(&base)
                || warm.iter().any(|(p, _)| *p == base)
                || staged.as_ref().is_some_and(|d| d.contains(base))
            {
                continue;
            }
            if !on_disk && cache.len() + warm.len() + self.running.len() + jobs.len() >= limit {
                let Some(index) = cache
                    .iter()
                    .enumerate()
                    .filter(|(_, (p, _))| *p < focus)
                    .min_by_key(|(_, (p, _))| *p)
                    .map(|(i, _)| i)
                else {
                    break;
                };
                cache.remove(index);
            }
            jobs.push(base);
            if jobs.len() == count {
                break;
            }
        }
        drop(warm);
        drop(cache);
        drop(disk);
        for base in jobs {
            let owner = Arc::downgrade(current);
            let media = media.clone();
            let epoch = media.epoch();
            if !scheduler::submit(move || {
                // A scheduled job may not have started when promotion happens.
                if media
                    .prefetch
                    .promoted
                    .load(std::sync::atomic::Ordering::Acquire)
                {
                    return;
                }
                let result = media.fetch_page(base, Some(epoch));
                let Some(owner) = owner.upgrade() else { return };
                let mut slot = owner.prefetch.next.lock();
                let Some(next) = slot.as_mut().filter(|n| n.matches(&media)) else {
                    return;
                };
                if result.is_err() {
                    next.state.failed(base, Instant::now());
                }
                next.running.retain(|&p| p != base);
            }) {
                break;
            }
            self.running.push(base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_gap_ignores_page_backoff_and_bounds_speculation() {
        let mut state = State::default();
        let now = Instant::now();
        state.failed(PAGE, now);
        state.failed(2 * PAGE, now);
        assert_eq!(state.prioritize(PAGE, u64::MAX), PAGE + (64 << 20));
        assert!(!state.retry.contains_key(&PAGE));
        assert!(state.retry.contains_key(&(2 * PAGE)));
        assert_eq!(state.prioritize(PAGE, PAGE * 3), PAGE * 3);
    }

    #[test]
    fn near_skip_keeps_complete_lead_in_pages_without_crossing_marker() {
        let mut window = Window {
            focus: PAGE,
            rate: PAGE as f64 / 4.,
            until_skip: Some(15.),
            updated: Instant::now(),
        };
        assert_eq!(window.end(16 * PAGE, 32 * PAGE), 4 * PAGE);
        window.until_skip = Some(3.);
        assert_eq!(window.end(16 * PAGE, 32 * PAGE), PAGE);
    }

    #[test]
    fn readers_ramp_conservatively_on_throughput_and_back_off_when_stalled() {
        let mut state = State::default();
        let start = Instant::now();
        // Initial loadup must stay at a single connection until a baseline is measured.
        state.adjust(start, 0);
        assert_eq!(state.workers, 1);
        // After 2s with 1 MB/s (~8 Mbps), record baseline and cautiously probe a 2nd connection.
        state.adjust(start + Duration::from_secs(2), 2_000_000);
        assert_eq!(state.workers, 2);
        // If the 2nd connection yields >= 15% more throughput, step up by +1 (to 3, not x2).
        state.adjust(start + Duration::from_secs(4), 4_800_000);
        assert_eq!(state.workers, 3);
        // If throughput drops > 10% (contention on a throttled origin), step back down by -1.
        state.adjust(start + Duration::from_secs(6), 6_400_000);
        assert_eq!(state.workers, 2);
        // During cooldown, do not spawn extra connections even if bytes keep arriving.
        state.adjust(start + Duration::from_secs(8), 10_000_000);
        assert_eq!(state.workers, 2);
        // Failed page backoff must still target only the failing page.
        let now = start + Duration::from_secs(8);
        state.failed(PAGE, now);
        assert!(state.retry[&PAGE] > now);
        assert!(!state.retry.contains_key(&0));
    }

    #[test]
    fn flat_link_releases_extra_worker_and_probes_again_after_cooldown() {
        let mut state = State::default();
        let now = Instant::now();
        for secs in [0, 2, 4, 6] {
            state.adjust(now + Duration::from_secs(secs), secs * 1_000_000);
        }
        assert_eq!(state.workers, 1);
        state.adjust(now + Duration::from_secs(8), 7_000_000);
        assert_eq!(state.workers, 1);
        state.adjust(now + Duration::from_secs(16), 11_000_000);
        assert_eq!(state.workers, 2);
    }

    #[test]
    fn short_window_still_supports_parallel_fetches() {
        let jobs = targets(0, 5 * PAGE, 60 * PAGE, 4, &[0], |p| p == 2 * PAGE);
        assert_eq!(jobs, vec![PAGE, 3 * PAGE, 4 * PAGE]);
    }

    #[test]
    fn fill_missing_pages_and_jump_past_cached_stripes() {
        let jobs = targets(0, 15 * PAGE, 4 * PAGE, 3, &[0], |p| {
            (4 * PAGE..9 * PAGE).contains(&p)
        });
        assert_eq!(jobs, vec![PAGE, 9 * PAGE, 12 * PAGE]);
    }

    #[test]
    fn sequential_cushion_blocks_distant_striping_after_skip() {
        // Right after a random skip (thin buffer ahead), even with 5 workers available,
        // every slot must fill consecutive pages from `start` instead of jumping 60s ahead.
        let jobs = targets_with_mode(4 * PAGE, 32 * PAGE, 4 * PAGE, 5, &[], true, |_| false);
        assert_eq!(jobs, vec![4 * PAGE, 5 * PAGE, 6 * PAGE, 7 * PAGE, 8 * PAGE]);
    }

    #[test]
    fn sequential_low_concurrency_avoids_sparse_striping() {
        // With 2 active slots on initial loadup/slow link, pick consecutive pages [0, PAGE]
        // instead of jumping ahead to a 60s stripe and leaving gaps on the seekbar.
        let jobs = targets(0, 12 * PAGE, 4 * PAGE, 2, &[], |_| false);
        assert_eq!(jobs, vec![0, PAGE]);
    }

    #[test]
    fn first_two_connections_prioritize_earliest_gaps_and_stride_is_60s() {
        let window = Window {
            focus: 0,
            rate: PAGE as f64 / 30.,
            until_skip: None,
            updated: Instant::now(),
        };
        assert_eq!(window.stride(), 2 * PAGE);
        let jobs = targets(0, 12 * PAGE, 4 * PAGE, 3, &[], |_| false);
        assert_eq!(jobs, vec![0, PAGE, 4 * PAGE]);
    }
}

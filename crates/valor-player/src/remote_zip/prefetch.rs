//! ZIP read-ahead runs independently of loopback socket backpressure.
use super::{Media, Page, PAGE};
use parking_lot::{Condvar, Mutex};
use std::{
    collections::BTreeMap,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

pub(super) const CONNECTIONS: usize = 16;
static ACTIVE: Mutex<usize> = Mutex::new(0);
static AVAILABLE: Condvar = Condvar::new();

// Count actual origin requests, including overlapping seeks and old episodes.
pub(super) struct Permit;
impl Permit {
    pub fn acquire() -> Self {
        let mut count = ACTIVE.lock();
        while *count >= CONNECTIONS {
            AVAILABLE.wait(&mut count);
        }
        *count += 1;
        Self
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        *ACTIVE.lock() -= 1;
        AVAILABLE.notify_one();
    }
}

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
            let safe = (seconds - 20.).max(0.) * self.rate;
            end = end.min(self.focus.saturating_add(safe as u64) / PAGE * PAGE);
        }
        end
    }

    fn stride(self) -> u64 {
        ((120. * self.rate / PAGE as f64).round() as u64)
            .max(1)
            .saturating_mul(PAGE)
    }
}

#[derive(Default)]
pub(super) struct Prefetch {
    pub window: Mutex<Option<Window>>,
    pub offsets: Mutex<Vec<u64>>,
    pub pending: Mutex<BTreeMap<u64, Page>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    running: Vec<u64>,
    workers: usize,
    sample: Option<Instant>,
    cooldown: Option<Instant>,
    last_focus: Option<u64>,
    published: Option<Instant>,
}

impl State {
    fn adjust(&mut self, now: Instant, slow: bool) {
        self.workers = self.workers.max(1);
        if now.duration_since(*self.sample.get_or_insert(now)) >= Duration::from_secs(1) {
            self.sample = Some(now);
            // Reserve one connection for demand. Fast origins return to one.
            self.workers = if slow {
                (self.workers * 2).min(CONNECTIONS - 1)
            } else {
                self.workers.saturating_sub(1).max(1)
            };
        }
    }

    fn failed(&mut self, now: Instant) {
        self.workers = 1;
        self.sample = None;
        self.cooldown = Some(now + Duration::from_secs(5));
    }
}

// Each additional reader starts roughly two minutes beyond the previous one.
// Walk the first missing page of each stripe. Completed stripes release their
// workers to subsequent gaps even if an earlier request is still outstanding.
fn targets(
    start: u64,
    end: u64,
    stride: u64,
    count: usize,
    running: &[u64],
    mut cached: impl FnMut(u64) -> bool,
) -> Vec<u64> {
    let mut result = Vec::new();
    let mut stripe = start;
    while stripe < end && result.len() < count {
        let limit = stripe.saturating_add(stride).min(end);
        if !running.iter().any(|&p| p >= stripe && p < limit) {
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
    result
}

impl Media {
    pub(super) fn disk_focus(&self) -> u64 {
        self.prefetch.window.lock().map_or_else(
            || self.active_pos.load(std::sync::atomic::Ordering::Relaxed),
            |w| w.focus,
        )
    }

    pub(super) fn fill(self: &Arc<Self>) {
        let Some(window) = *self.prefetch.window.lock() else {
            return;
        };
        let now = Instant::now();
        if window.updated.elapsed() > Duration::from_secs(2) {
            return;
        }
        let mut state = self.prefetch.state.lock();
        if state.cooldown.is_some_and(|until| now < until) {
            return;
        }
        let Some(guard) = self.disk.try_lock() else {
            return;
        };
        let Some(disk) = guard.as_ref() else {
            self.prefetch.offsets.lock().clear();
            return;
        };
        if state
            .published
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
        {
            *self.prefetch.offsets.lock() = disk.offsets();
            state.published = Some(now);
        }
        let end = window.end(disk.forward_bytes(), self.e.size);
        if state
            .last_focus
            .replace(window.focus)
            .is_some_and(|last| last.abs_diff(window.focus) > 2 * PAGE)
        {
            state.workers = 1;
            state.sample = None;
        }
        let mut first = window.focus;
        while first < end && disk.contains(first) {
            first += PAGE;
        }
        if first >= end {
            state.workers = 1;
            state.sample = None;
            return;
        }
        let speed = self.meter.stats().bytes_per_second as f64;
        let slow = speed < window.rate * 2. || ((first - window.focus) as f64) < window.rate * 15.;
        state.adjust(now, slow);
        let count = state.workers.saturating_sub(state.running.len());
        if count == 0 {
            return;
        }
        let pending = self.prefetch.pending.lock();
        let jobs = targets(first, end, window.stride(), count, &state.running, |p| {
            disk.contains(p) || pending.contains_key(&p)
        });
        drop(pending);
        drop(guard);
        for base in jobs {
            state.running.push(base);
            let media = self.clone();
            thread::spawn(move || {
                let ok = media.fetch_page(base, true).is_ok()
                    && media.disk.lock().as_ref().is_some_and(|d| d.contains(base));
                let mut state = media.prefetch.state.lock();
                state.running.retain(|&p| p != base);
                if !ok {
                    state.failed(Instant::now());
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_readers_reserve_playback_and_back_off_after_errors() {
        let mut state = State::default();
        let start = Instant::now();
        for (i, expected) in [1, 2, 4, 8, 15, 15].into_iter().enumerate() {
            state.adjust(start + Duration::from_secs(i as u64), true);
            assert_eq!(state.workers, expected);
        }
        let now = start + Duration::from_secs(6);
        state.adjust(now, false);
        assert_eq!(state.workers, 14);
        state.failed(now);
        assert_eq!(state.workers, 1);
        assert!(state.cooldown.unwrap() > now);
    }

    #[test]
    fn fill_missing_pages_and_jump_past_cached_stripes() {
        let jobs = targets(0, 15 * PAGE, 4 * PAGE, 3, &[0], |p| {
            (4 * PAGE..9 * PAGE).contains(&p)
        });
        assert_eq!(jobs, vec![9 * PAGE, 12 * PAGE]);
    }
}

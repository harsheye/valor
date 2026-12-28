//! One admission queue across all archives. No cache or playlist lock may
//! be acquired while holding the admission mutex.
use super::{Media, Result};
use parking_lot::{Condvar, Mutex};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    OnceLock,
};

pub(super) const CONNECTIONS: usize = 16;
pub(super) const CANCELLED: &str = "Superseded ZIP read";

#[derive(Default)]
pub(super) struct Request {
    demand: AtomicBool,
    epoch: u64,
    pub(super) stopped: tokio_util::sync::CancellationToken,
}

impl Request {
    pub fn new(epoch: u64, demand: bool) -> Self {
        Self {
            epoch,
            stopped: Default::default(),
            demand: AtomicBool::new(demand),
        }
    }

    // A decoder joining an existing page upgrades the original request.
    pub fn promote(&self) {
        if !self.demand.swap(true, Ordering::AcqRel) {
            ORIGIN.wake();
        }
    }

    pub fn cancel(&self) {
        self.stopped.cancel();
        ORIGIN.wake();
    }

    pub fn cancel_speculative(&self) {
        if !self.demand.load(Ordering::Acquire) {
            self.cancel();
        }
    }

    pub fn cancelled(&self, media: Option<&Media>) -> bool {
        self.stopped.is_cancelled()
            || media.is_some_and(|m| {
                m.prefetch.retired.load(Ordering::Acquire)
                    || (!self.demand.load(Ordering::Acquire)
                        && self.epoch != m.prefetch.epoch.load(Ordering::Acquire))
            })
    }

    pub fn acquire(&self, media: Option<&Media>) -> Result<Permit<'static>> {
        ORIGIN.acquire(self, media)
    }
}

#[derive(Default)]
struct Counts {
    active: usize,
    speculative: usize,
    waiting: usize,
}

#[derive(Default)]
struct Gate {
    counts: Mutex<Counts>,
    changed: Condvar,
}

static ORIGIN: Gate = Gate {
    counts: Mutex::new(Counts {
        active: 0,
        speculative: 0,
        waiting: 0,
    }),
    changed: Condvar::new(),
};

pub(super) struct Permit<'a> {
    gate: &'a Gate,
    speculative: bool,
}

impl Counts {
    fn admits(&self, demand: bool) -> bool {
        self.active < CONNECTIONS
            && (demand || (self.waiting == 0 && self.speculative < CONNECTIONS - 1))
    }
}

pub(super) fn spare() -> Option<Permit<'static>> {
    let mut counts = ORIGIN.counts.lock();
    if !counts.admits(false) {
        return None;
    }
    counts.active += 1;
    counts.speculative += 1;
    Some(Permit {
        gate: &ORIGIN,
        speculative: true,
    })
}

impl Gate {
    fn wake(&self) {
        let _guard = self.counts.lock();
        self.changed.notify_all();
    }

    fn acquire(&self, request: &Request, media: Option<&Media>) -> Result<Permit<'_>> {
        let mut counts = self.counts.lock();
        loop {
            if request.cancelled(media) {
                return Err(CANCELLED);
            }
            let demand = request.demand.load(Ordering::Acquire);
            if counts.admits(demand) {
                counts.active += 1;
                counts.speculative += usize::from(!demand);
                return Ok(Permit {
                    gate: self,
                    speculative: !demand,
                });
            }
            if demand {
                counts.waiting += 1;
            }
            // Multi-link probes can be cancelled by a sibling outside
            // this gate, so their token may change without a notification.
            self.changed
                .wait_for(&mut counts, std::time::Duration::from_millis(100));
            if demand {
                counts.waiting -= 1;
                if counts.waiting == 0 {
                    self.changed.notify_all();
                }
            }
        }
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut counts = self.gate.counts.lock();
        counts.active -= 1;
        counts.speculative -= usize::from(self.speculative);
        self.gate.changed.notify_all();
    }
}

pub(super) fn wake() {
    ORIGIN.wake();
}

type Job = Box<dyn FnOnce() + Send>;

// Submission must never block the listener, which can own cache locks.
// A full queue leaves the page eligible on the next scheduling tick.
pub(super) fn submit(job: impl FnOnce() + Send + 'static) -> bool {
    static POOL: OnceLock<crossbeam_channel::Sender<Job>> = OnceLock::new();
    let pool = POOL.get_or_init(|| {
        let (tx, rx) = crossbeam_channel::bounded::<Job>(2 * CONNECTIONS);
        for i in 0..CONNECTIONS {
            let rx = rx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("zip-prefetch-{i}"))
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        job();
                    }
                });
        }
        tx
    });
    pool.try_send(Box::new(job)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_reservation_and_demand_priority() {
        let gate = Gate::default();
        let background = Request::default();
        let mut held: Vec<_> = (0..CONNECTIONS - 1)
            .map(|_| gate.acquire(&background, None).unwrap())
            .collect();
        assert!(!gate.counts.lock().admits(false));
        let playback = Request::new(0, true);
        let last = gate.acquire(&playback, None).unwrap();
        assert!(!gate.counts.lock().admits(true));
        held.pop();
        assert!(
            gate.counts.lock().admits(false),
            "use full capacity with playback active"
        );
        {
            let mut counts = gate.counts.lock();
            counts.waiting = 1;
            assert!(!counts.admits(false));
            assert!(counts.admits(true));
            counts.waiting = 0;
        }
        drop(last);
        drop(held);
        assert_eq!(gate.counts.lock().active, 0);
    }

    #[test]
    fn joining_decoder_can_use_reserved_permit() {
        let gate = Gate::default();
        let background = Request::default();
        let _held: Vec<_> = (0..CONNECTIONS - 1)
            .map(|_| gate.acquire(&background, None).unwrap())
            .collect();
        let shared = Request::default();
        assert!(!gate.counts.lock().admits(false));
        shared.promote();
        let _permit = gate.acquire(&shared, None).unwrap();
        assert_eq!(gate.counts.lock().active, CONNECTIONS);
    }
}

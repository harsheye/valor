//! Compare delivery policies within a single source. Never manufacture traffic
//! to estimate available bandwidth, or treat a cache hit as network capacity.
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(4);
const HOLD: Duration = Duration::from_secs(60);

pub(crate) use valor_core::settings::Downloader as Policy;

trait Alternate {
    fn other(self) -> Self;
}

impl Alternate for Policy {
    fn other(self) -> Self {
        match self {
            Self::Adaptive => Self::Conservative,
            Self::Conservative | Self::YtDlp => Self::Adaptive,
        }
    }
}

#[derive(Default)]
pub(crate) struct Selector {
    chosen: Policy,
    try_third: bool,
    unavailable: bool,
    preference: (Policy, bool),
    sample: Option<(Instant, u64, u64)>,
    capacity: Option<(Instant, f64)>,
    slow_sum: f64,
    slow_count: u8,
    trial: Option<Trial>,
    hold_until: Option<Instant>,
}

struct Trial {
    baseline: f64,
    sum: f64,
    count: u8,
}

impl Selector {
    pub fn configure(&mut self, preferred: Policy, locked: bool) {
        if self.preference != (preferred, locked) {
            *self = Self {
                chosen: preferred,
                preference: (preferred, locked),
                ..Default::default()
            };
        }
    }

    pub fn transport_failed(&mut self) {
        if !self.preference.1 {
            self.unavailable = true;
            if self.policy() == Policy::YtDlp {
                self.interrupt();
                self.chosen = Policy::Adaptive;
            }
        }
    }

    fn candidate(&self) -> Policy {
        if self.try_third && !self.unavailable {
            match self.chosen {
                Policy::YtDlp => Policy::Conservative,
                _ => Policy::YtDlp,
            }
        } else { self.chosen.other() }
    }

    /// A seek or enforced wait invalidates the comparison, not the confirmed policy.
    pub fn interrupt(&mut self) {
        self.sample = None;
        self.slow_count = 0;
        self.slow_sum = 0.;
        self.trial = None;
    }

    pub fn policy(&self) -> Policy {
        if self.trial.is_some() {
            self.candidate()
        } else {
            self.chosen
        }
    }

    pub fn observe(
        &mut self,
        now: Instant,
        bytes: u64,
        gap: u64,
        rate: f64,
        eligible: bool,
    ) -> Policy {
        if self.preference.1 || !eligible || !rate.is_finite() || rate <= 0. {
            self.interrupt();
            return self.policy();
        }
        let (at, prev_bytes, prev_gap) = *self.sample.get_or_insert((now, bytes, gap));
        let elapsed = now.saturating_duration_since(at);
        if elapsed >= 2 * WINDOW || gap < prev_gap || bytes < prev_bytes {
            self.interrupt();
            self.sample = Some((now, bytes, gap));
        } else if elapsed >= WINDOW {
            self.sample = Some((now, bytes, gap));
            // Count useful progress, bounded by actual payload. Later ranges
            // past a hole and jumps over already-cached pages cannot inflate it.
            let speed = (bytes - prev_bytes).min(gap - prev_gap) as f64 / elapsed.as_secs_f64();
            self.record(now, speed, rate);
        }
        self.policy()
    }

    fn record(&mut self, now: Instant, speed: f64, rate: f64) {
        if let Some(trial) = self.trial.as_mut() {
            trial.sum += speed;
            trial.count += 1;
            if trial.count == 3 {
                let improved = trial.sum / 3. >= trial.baseline * 1.25;
                if improved {
                    self.chosen = self.candidate();
                    self.try_third = false;
                } else {
                    self.try_third = !self.try_third;
                }
                self.trial = None;
                self.hold_until = Some(now + HOLD);
                if std::env::var_os("VALOR_REMOTE_TRACE").is_some() {
                    eprintln!(
                        "range policy settled {:?}, improved={improved}",
                        self.chosen
                    );
                }
            }
            return;
        }

        // A recent four-second sustained rate on this source is evidence of
        // headroom, not a guarantee that the current route is still fast.
        let high = self
            .capacity
            .filter(|(at, _)| now.duration_since(*at) <= Duration::from_secs(120))
            .map_or(0., |(_, speed)| speed);
        if speed >= high {
            self.capacity = Some((now, speed));
        }
        if self.hold_until.is_some_and(|until| now < until)
            || high < rate * 2.
            || speed == 0.
            || speed >= high * 0.4
            || speed >= rate * 1.5
        {
            self.slow_count = 0;
            self.slow_sum = 0.;
            return;
        }
        self.slow_count += 1;
        self.slow_sum += speed;
        if self.slow_count == 5 {
            // Keep a cooldown even if a seek interrupts this trial.
            self.hold_until = Some(now + HOLD);
            self.trial = Some(Trial {
                baseline: self.slow_sum / 5.,
                sum: 0.,
                count: 0,
            });
            self.slow_sum = 0.;
            self.slow_count = 0;
            if std::env::var_os("VALOR_REMOTE_TRACE").is_some() {
                eprintln!("range policy trial {:?}", self.policy());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Policy::*, *};

    #[derive(Default)]
    struct Link {
        selector: Selector,
        bytes: u64,
        tick: u32,
    }
    impl Link {
        fn sample(&mut self, start: Instant, speed: u64) -> Policy {
            self.bytes += speed * 4;
            let now = start + self.tick * WINDOW;
            self.tick += 1;
            self.selector
                .observe(now, self.bytes, self.bytes, 100., true)
        }
        fn slow(&mut self, start: Instant) {
            self.sample(start, 0);
            self.sample(start, 400);
            for _ in 0..4 {
                assert_eq!(self.sample(start, 80), Adaptive);
            }
            assert_eq!(self.sample(start, 80), Conservative);
        }
    }
    #[test]
    fn ytdlp_fallback_respects_lock_and_is_per_source() {
        let mut selector = Selector::default();
        selector.configure(YtDlp, false);
        assert_eq!(selector.policy(), YtDlp);
        selector.transport_failed();
        assert_eq!(selector.policy(), Adaptive);
        selector.configure(YtDlp, true);
        selector.transport_failed();
        assert_eq!(selector.policy(), YtDlp);
    }

    #[test]
    fn locked_downloader_resets_trials_and_ignores_slow_samples() {
        let mut selector = Selector::default();
        let now = Instant::now();
        for policy in [Policy::Conservative, Policy::Adaptive, Policy::YtDlp] {
            selector.configure(policy, true);
            for i in 0..20 {
                let speed = if i < 3 { 1000 } else { 10 };
                assert_eq!(selector.observe(now + i * WINDOW, i as u64 * speed,
                    i as u64 * speed, 100., true), policy);
            }
            assert!(selector.sample.is_none());
        }
        selector.configure(Policy::Conservative, false);
        assert_eq!(selector.policy(), Policy::Conservative);
    }

    #[test]
    fn compares_both_directions_and_holds_after_switch() {
        let now = Instant::now();
        let mut link = Link::default();
        link.slow(now);
        for _ in 0..3 {
            assert_eq!(link.sample(now, 180), Conservative);
        }
        for _ in 0..14 {
            assert_eq!(link.sample(now, 70), Conservative);
        }
        for _ in 0..5 {
            link.sample(now, 70);
        }
        assert_eq!(link.selector.policy(), Adaptive);
        for _ in 0..3 {
            link.sample(now, 200);
        }
        assert_eq!(link.selector.chosen, Adaptive);
    }
    #[test]
    fn rollback_when_gain_is_too_small_or_a_seek_intervenes() {
        let now = Instant::now();
        for interrupted in [false, true] {
            let mut link = Link::default();
            link.slow(now);
            if interrupted {
                link.selector.interrupt();
            } else {
                for _ in 0..3 {
                    link.sample(now, 99);
                }
            }
            assert_eq!(link.selector.policy(), Adaptive);
            for _ in 0..10 {
                assert_eq!(link.sample(now, 80), Adaptive);
            }
        }
    }
    #[test]
    fn holdoff_and_discontinuous_reads_restart_evidence() {
        let now = Instant::now();
        let mut link = Link::default();
        link.sample(now, 0);
        link.sample(now, 400);
        for _ in 0..4 {
            link.sample(now, 80);
        }
        link.selector
            .observe(now + 6 * WINDOW, link.bytes, link.bytes, 100., false);
        link.tick = 7;
        for _ in 0..5 {
            assert_eq!(link.sample(now, 80), Adaptive);
        }
        link.tick += 2;
        for _ in 0..5 {
            assert_eq!(link.sample(now, 80), Adaptive);
        }
        link.tick += 35;
        for _ in 0..9 {
            assert_eq!(link.sample(now, 80), Adaptive);
        }
    }

    #[test]
    fn slow_origin_idle_cache_hits_and_out_of_order_reads_do_not_trigger() {
        let now = Instant::now();
        let mut link = Link::default();
        for _ in 0..10 {
            assert_eq!(link.sample(now, 70), Adaptive);
        }
        link.sample(now, 400);
        for _ in 0..10 {
            assert_eq!(link.sample(now, 0), Adaptive);
        }
        for t in 22..30 {
            assert_eq!(
                link.selector.observe(
                    now + t * WINDOW,
                    link.bytes + 10000 * t as u64,
                    link.bytes,
                    100.,
                    true
                ),
                Adaptive
            );
        }
        assert_eq!(
            link.selector.observe(now + 30 * WINDOW, 0, 0, 100., false),
            Adaptive
        );
    }
}

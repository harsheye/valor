use crate::service::auto_next_height;
use std::time::{Duration, Instant};

/// One observation per mpv cache-speed window. An idle full cache carries
/// no bandwidth information. A starving cache is an independent signal.
#[derive(Default)]
pub(crate) struct AutoQuality {
    pub kbps: f64,
    last_transfer: Option<Instant>,
    last_sample: Option<Instant>,
    last_switch: Option<Instant>,
    strong: u8,
    weak: u8,
    previous_buffer: Option<f64>,
    draining: u8,
    slow_until: Option<Instant>,
}

impl AutoQuality {
    pub fn encoder_slow(&mut self, now: Instant) {
        self.slow_until = Some(now + Duration::from_secs(5));
    }

    pub fn due(&self, now: Instant) -> bool {
        self.last_sample
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
    }

    pub fn observe(
        &mut self,
        now: Instant,
        current: u32,
        ceiling: u32,
        rate: u32,
        buffered: Option<f64>,
        stalled: bool,
    ) -> Option<u32> {
        if !self.due(now) {
            return None;
        }
        if self
            .last_sample
            .is_some_and(|t| now.duration_since(t) > Duration::from_secs(4))
        {
            self.strong = 0;
            self.weak = 0;
            self.previous_buffer = None;
            self.draining = 0;
        }
        self.last_sample = Some(now);
        if rate > 0 {
            if self
                .last_transfer
                .is_some_and(|t| now.duration_since(t) > Duration::from_secs(6))
            {
                self.strong = 0;
                self.kbps = 0.0;
            }
            self.last_transfer = Some(now);
            self.kbps = if self.kbps == 0.0 {
                rate as f64
            } else {
                self.kbps * 0.65 + rate as f64 * 0.35
            };
        }
        if current == 0 || ceiling == 0 {
            return None;
        }
        let bw = self.kbps.round() as u32;
        let starving = stalled || buffered.is_some_and(|s| s < 1.0 && rate == 0);
        let low = buffered.is_none_or(|s| s < 5.0);
        let target = auto_next_height(current, bw.min(rate), ceiling);
        let slow = self.slow_until.is_some_and(|until| now < until);
        let falling = buffered
            .zip(self.previous_buffer)
            .is_some_and(|(cur, prev)| cur + 0.35 < prev);
        self.previous_buffer = buffered;
        self.draining = if falling {
            self.draining.saturating_add(1)
        } else {
            0
        };
        let at_risk = buffered.is_some_and(|secs| secs < 7.0)
            && (self.draining >= 3 || (slow && (falling || low)));
        let margin = match current {
            0..=360 => 2_000,
            361..=480 => 5_000,
            _ => 10_000,
        };
        let stable = !slow
            && !stalled
            && !falling
            && rate >= margin
            && bw >= margin
            && buffered.is_none_or(|s| s >= 5.0);
        // HLS transfers arrive in bursts. Only count real samples, while
        // allowing short gaps between segments when playback is healthy.
        if stable {
            self.strong = self.strong.saturating_add(1);
        } else if rate > 0 || low || stalled {
            self.strong = 0;
        }
        self.weak = if at_risk || starving || (rate > 0 && low && target < current) {
            self.weak.saturating_add(1)
        } else {
            0
        };
        let since = self
            .last_switch
            .map_or(Duration::MAX, |t| now.duration_since(t));
        let next = if self.weak >= 2 && since >= Duration::from_secs(2) {
            if (at_risk && !starving) || (starving && target >= current) {
                [720, 480, 360].into_iter().find(|&h| h < current)?
            } else {
                target
            }
        } else if stable && self.strong >= 6 && since >= Duration::from_secs(8) && target > current
        {
            target
        } else {
            return None;
        };
        if next == current {
            return None;
        }
        self.last_switch = Some(now);
        self.strong = 0;
        self.draining = 0;
        self.previous_buffer = None;
        self.slow_until = None;
        self.weak = 0;
        Some(next)
    }
}

/// Short-lived throughput estimates belong to a single server on this network.
/// Store the origin only, never the playback URL or its query parameters.
#[derive(Default)]
pub(crate) struct RecentRates(std::collections::HashMap<String, (Instant, u32)>);

impl RecentRates {
    fn origin(url: &str) -> Option<&str> {
        url.split_once('?')
            .map_or(url, |(base, _)| base)
            .split_once("/api/valor/stream/")
            .map(|(origin, _)| origin)
    }

    pub fn get(&self, url: &str, now: Instant) -> Option<u32> {
        let (at, rate) = self.0.get(Self::origin(url)?)?;
        (now.saturating_duration_since(*at) < Duration::from_secs(300)).then_some(*rate)
    }

    pub fn record(&mut self, url: &str, now: Instant, kbps: u32) {
        let Some(origin) = Self::origin(url) else {
            return;
        };
        if kbps == 0 {
            self.0.remove(origin);
            return;
        }
        if let Some(value) = self.0.get_mut(origin) {
            *value = (now, kbps);
            return;
        }
        if self.0.len() >= 16 {
            if let Some(old) = self
                .0
                .iter()
                .min_by_key(|(_, (at, _))| at)
                .map(|(key, _)| key.clone())
            {
                self.0.remove(&old);
            }
        }
        self.0.insert(origin.to_owned(), (now, kbps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seed_is_short_lived_and_origin_specific() {
        let t = Instant::now();
        let mut rates = RecentRates::default();
        rates.record("http://peer:80/api/valor/stream/a?token=abc", t, 12500);
        let next = "http://peer:80/api/valor/stream/b";
        assert_eq!(rates.get(next, t), Some(12500));
        assert_eq!(rates.get("http://peer:81/api/valor/stream/b", t), None);
        assert_eq!(rates.get(next, t + Duration::from_secs(300)), None);
        rates.record(next, t, 0);
        assert_eq!(rates.get(next, t), None);
    }

    #[test]
    fn upgrades_across_idle_windows_but_not_after_stale_measurements() {
        let start = Instant::now();
        let mut auto = AutoQuality::default();
        let mut sample = |s, rate| {
            auto.observe(
                start + Duration::from_secs(s),
                480,
                720,
                rate,
                Some(9.0),
                false,
            )
        };
        for t in 0..5 {
            assert_eq!(sample(t, 20_000), None);
        }
        for t in 5..12 {
            assert_eq!(sample(t, 0), None);
        }
        for t in 12..22 {
            assert_eq!(sample(t, if t % 2 == 0 { 20_000 } else { 0 }), None);
        }
        assert_eq!(sample(22, 20_000), Some(720));
    }

    #[test]
    fn predicts_buffer_loss_and_respects_server_pressure() {
        let start = Instant::now();
        let mut auto = AutoQuality::default();
        auto.encoder_slow(start);
        assert_eq!(
            auto.observe(start, 720, 1080, 25000, Some(4.0), false),
            None
        );
        assert_eq!(
            auto.observe(
                start + Duration::from_secs(1),
                720,
                1080,
                25000,
                Some(3.5),
                false
            ),
            Some(480)
        );
        let mut auto = AutoQuality::default();
        let moves = (0..5)
            .filter_map(|n| {
                auto.observe(
                    start + Duration::from_secs(n),
                    1080,
                    1080,
                    22000,
                    Some(8.0 - n as f64),
                    false,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(moves, [720]);
    }

    #[test]
    fn recovers_through_multiple_upgrades_and_stalls() {
        let start = Instant::now();
        let mut auto = AutoQuality::default();
        let mut at = |s, height, kbps, buffer| {
            auto.observe(
                start + Duration::from_secs(s),
                height,
                1080,
                kbps,
                Some(buffer),
                false,
            )
        };
        assert_eq!(at(0, 1080, 900, 1.5), None);
        assert_eq!(at(0, 1080, 900, 1.5), None);
        assert_eq!(at(1, 1080, 900, 1.5), Some(360));
        let mut current = 360;
        let mut switches = vec![];
        for s in 2..32 {
            if let Some(next) = at(s, current, 25_000, 10.0) {
                current = next;
                switches.push(next);
            }
        }
        assert_eq!(switches, [480, 720, 1080]);
        assert_eq!(at(32, current, 0, 35.0), None);
        assert_eq!(at(33, current, 0, 35.0), None);
        assert_eq!(at(34, current, 0, 0.1), None);
        assert_eq!(at(35, current, 0, 0.1), Some(360));
    }
}

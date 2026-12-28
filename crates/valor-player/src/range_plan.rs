//! Choose work by progress of the first missing byte, including bytes already
//! consumed by the reader. Out-of-order traffic never advances this clock.
use std::time::{Duration, Instant};
pub(crate) const MAX_WORKERS: usize = 8;
const MIB: u64 = 1 << 20;
pub(crate) const MAX_REQUEST: u64 = 32 * MIB;

pub(crate) fn adaptive() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| match std::env::var("VALOR_ADAPTIVE_RANGES").as_deref() {
        Ok("0") => false,
        Ok("1") => true,
        _ => cfg!(any(debug_assertions, test)),
    })
}

#[derive(Default)]
pub(crate) struct Frontier {
    sample: Option<(Instant, u64)>,
    slow: usize,
    growing: usize,
    workers: usize,
    last_ready: u64,
}

pub(crate) struct Plan {
    pub workers: usize,
    pub length: u64,
}

pub fn gap_limit(first: u64, end: u64) -> u64 {
    end.min(first.saturating_add(64 * MIB))
}

impl Plan {
    // A fast helper must not keep running farther ahead of a blocked
    // landing. Bound all outstanding work to one adjacent recovery wave.
    pub fn recovery_end(&self, first: u64, end: u64) -> u64 {
        let extra = self.workers.saturating_sub(1).min(3) as u64 * self.length.min(8 * MIB);
        end.min(first.saturating_add(MAX_REQUEST + extra))
    }
}

impl Frontier {
    pub fn plan(&mut self, now: Instant, cursor: u64, gap: u64, rate: f64) -> Plan {
        let rate = if rate.is_finite() && rate > 0. {
            rate
        } else {
            2. * MIB as f64
        };
        let ready = gap.saturating_sub(cursor);
        let seconds = ready as f64 / rate;
        let (at, prev) = *self.sample.get_or_insert((now, gap));
        let elapsed = now.saturating_duration_since(at).as_secs_f64();
        if elapsed >= 1. {
            let speed = gap.saturating_sub(prev) as f64 / elapsed;
            // A connection waiting for headers gets one hedge, not a wave of helpers.
            if speed > 0. && speed < rate * 1.5 {
                self.slow = (self.slow + 1).min(3);
            } else if speed >= rate * 1.5 {
                self.slow = self.slow.saturating_sub(1);
            }
            if seconds > 30. {
                if ready > self.last_ready {
                    self.growing += 1;
                    if self.growing >= 2 {
                        self.workers = self.workers.saturating_sub(1).max(1);
                        self.growing = 0;
                    }
                } else {
                    self.growing = 0;
                    self.workers = (self.workers + 1).min(4);
                }
            }
            self.last_ready = ready;
            self.sample = Some((now, gap));
        }
        if seconds <= 30. {
            self.growing = 0;
            self.workers = (1 + self.slow).max(if seconds < 10. { 1 } else { 2 });
        }
        let target = ((5. * rate).ceil() as u64)
            .clamp(4 * MIB, MAX_REQUEST)
            .next_power_of_two();
        #[cfg(test)]
        if let Some(fixed) = trial() {
            return fixed;
        }
        Plan {
            workers: self.workers.max(1),
            length: if seconds < 10. && self.slow == 0 {
                MAX_REQUEST
            } else if seconds < 10. {
                target.min(8 * MIB)
            } else {
                target
            },
        }
    }
}

#[cfg(test)]
pub fn trial() -> Option<Plan> {
    match std::env::var("VALOR_TRIAL").as_deref() {
        Ok("long") => Some(Plan {
            workers: 1,
            length: MAX_REQUEST,
        }),
        Ok("four") => Some(Plan {
            workers: 4,
            length: 4 * MIB,
        }),
        Ok("eight") => Some(Plan {
            workers: 8,
            length: 4 * MIB,
        }),
        _ => None,
    }
}

pub fn retry_after(response: &reqwest::Response) -> Option<Duration> {
    let s = response.headers().get("retry-after")?.to_str().ok()?.trim();
    let delay = s.parse::<u64>().ok().map(Duration::from_secs).or_else(|| {
        Some(
            httpdate::parse_http_date(s)
                .ok()?
                .duration_since(std::time::SystemTime::now())
                .unwrap_or_default(),
        )
    })?;
    Some(if Instant::now().checked_add(delay).is_some() {
        delay
    } else {
        Duration::from_secs(86400)
    })
}

pub struct Started {
    pub response: reqwest::Response,
    pub first: Option<Vec<u8>>,
}

async fn first(req: reqwest::RequestBuilder) -> Result<Started, ()> {
    let mut response = req.send().await.map_err(|_| ())?;
    #[cfg(test)]
    if matches!(response.status().as_u16(), 403 | 429 | 503) {
        eprintln!("origin_status={}", response.status().as_u16());
    }
    // Return errors immediately so a throttle cannot trigger a duplicate.
    let first = if response.status().as_u16() == 206 {
        Some(response.chunk().await.map_err(|_| ())?.ok_or(())?.to_vec())
    } else {
        None
    };
    Ok(Started { response, first })
}

// Both futures live inside the caller's cancellation scope. Only the winner
// reaches the validator and cache writer. Drop the losing response immediately.
pub async fn start<P>(
    req: reqwest::RequestBuilder,
    permit: impl FnOnce() -> Option<P>,
) -> Result<Started, ()> {
    let copy = req.try_clone();
    let original = first(req);
    tokio::pin!(original);
    tokio::select! {
        biased;
        result = &mut original => return result,
        _ = tokio::time::sleep(Duration::from_secs(2)) => {}
    }
    let Some(copy) = copy else {
        return original.await;
    };
    let Some(_permit) = permit() else {
        return original.await;
    };
    let duplicate = first(copy);
    tokio::pin!(duplicate);
    tokio::select! {
        result = &mut original => match result {Ok(r)=>Ok(r),Err(_)=>duplicate.await},
        result = &mut duplicate => match result {Ok(r)=>Ok(r),Err(_)=>original.await},
    }
}

#[test]
fn contiguous_growth_controls_helpers() {
    let mut f = Frontier::default();
    let t = Instant::now();
    let mut run = |seconds, gap| f.plan(t + Duration::from_secs(seconds), 0, gap * MIB, MIB as f64);
    assert_eq!(run(0, 0).workers, 1);
    assert_eq!(run(2, 0).workers, 1);
    assert_eq!(run(3, 1).workers, 2);
    assert_eq!(run(4, 2).workers, 3);
    let slow = run(5, 3);
    assert_eq!(slow.workers, 4);
    assert_eq!(slow.recovery_end(3 * MIB, 100 * MIB), 59 * MIB);
    assert_eq!(slow.recovery_end(3 * MIB, 9 * MIB), 9 * MIB);
    assert_eq!(run(6, 12).workers, 3);
    assert_eq!(run(7, 20).workers, 2);
    assert_eq!(run(8, 33).workers, 2);
    assert_eq!(run(9, 37).workers, 1);
    assert_eq!(run(10, 37).length, 8 * MIB);
}

#[cfg(test)]
pub fn trial_ms() -> u128 {
    static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    CLOCK.get_or_init(Instant::now).elapsed().as_millis()
}

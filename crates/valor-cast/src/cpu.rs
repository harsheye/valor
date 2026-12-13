//! CPU-only H.264 policy for Share, pipe streaming and casting.
//! FFmpeg otherwise sizes the decoder, every filter graph and each x264
//! output independently for the entire host.
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy)]
pub struct CpuBudget {
    logical: usize,
}

impl CpuBudget {
    pub fn local() -> Self {
        static HOST: OnceLock<CpuBudget> = OnceLock::new();
        *HOST.get_or_init(|| {
            let available = std::thread::available_parallelism().map_or(1, usize::from);
            let limit = std::env::var("VALOR_TRANSCODE_THREADS")
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|n| *n > 0);
            Self {
                logical: available.min(limit.unwrap_or(available)),
            }
        })
    }

    pub fn max_jobs(self) -> usize {
        match self.logical {
            0..=5 => 1,
            6..=11 => 2,
            12..=19 => 3,
            _ => 4,
        }
    }

    /// Only browser Auto needs a ladder. Leave room for decoding and audio.
    pub fn can_run_ladder(self, height: u32, fps: f64) -> bool {
        let needed = match height {
            0..=480 => 6,
            481..=720 => 8,
            _ => 12,
        };
        self.logical >= if fps > 30.0 { needed * 2 } else { needed }
    }

    pub fn input_args(self, complex: bool) -> [String; 4] {
        let decoder = (self.logical / 4).clamp(1, 3);
        let filters = (self.logical / 6).clamp(1, 2);
        [
            "-threads:v".into(),
            decoder.to_string(),
            if complex {
                "-filter_complex_threads"
            } else {
                "-filter_threads"
            }
            .into(),
            filters.to_string(),
        ]
    }

    /// A second, lower rendition uses one thread from the same budget.
    pub fn output_args(self, height: u32, variant: Option<usize>) -> [String; 4] {
        let desired = match height {
            0..=480 => 3,
            481..=720 => 4,
            _ => 6,
        };
        let total = self.logical.saturating_sub(1).clamp(1, desired);
        let threads = match variant {
            Some(0) => total.saturating_sub(1).max(1),
            Some(_) => 1,
            None => total,
        };
        let preset = if threads == 1 || (height >= 720 && threads <= 2) {
            "ultrafast"
        } else if threads <= 2 || (height >= 1080 && threads < 5) {
            "superfast"
        } else {
            "veryfast"
        };
        let suffix = variant.map_or(String::new(), |i| format!(":v:{i}"));
        [
            format!("-preset{suffix}"),
            preset.into(),
            format!("-threads{}", if variant.is_some() { &suffix } else { ":v" }),
            threads.to_string(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_hosts_do_not_run_parallel_ladders() {
        for logical in 1..=4 {
            let cpu = CpuBudget { logical };
            assert_eq!(cpu.max_jobs(), 1);
            assert!(!cpu.can_run_ladder(480, 24.0));
            let args = cpu.output_args(1080, None);
            assert_eq!(args[3], logical.saturating_sub(1).max(1).to_string());
            assert_ne!(args[1], "veryfast");
        }
    }

    #[test]
    fn ladder_splits_one_encode_budget() {
        let cpu = CpuBudget { logical: 8 };
        assert!(cpu.can_run_ladder(720, 30.0));
        assert!(!cpu.can_run_ladder(720, 60.0));
        assert!(!cpu.can_run_ladder(1080, 30.0));
        assert_eq!(cpu.output_args(720, Some(0))[3], "3");
        assert_eq!(cpu.output_args(360, Some(1))[3], "1");
        assert_eq!(cpu.input_args(true)[2], "-filter_complex_threads");
    }
}

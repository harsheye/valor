//! Plan the first minute of playable content. Byte positions are estimates,
//! never decoder seek targets. The container header is always required.
use super::PAGE;

#[derive(Clone, Default)]
pub struct Opening {
    pub duration: f64,
    pub skips: Vec<(f64, f64)>,
    pub pending: bool,
}

impl Opening {
    // Only skip a contiguous prefix. A cold open before an intro is playable.
    pub(super) fn start(&self, header: Option<f64>) -> f64 {
        let mut skips = self.skips.clone();
        skips.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut at = 0.;
        for (a, b) in skips {
            if a >= 0. && a <= at && b > a + 1. && b < header.unwrap_or(self.duration) {
                at = at.max(b);
            }
        }
        at
    }

    pub(super) fn pages(&self, size: u64, header_duration: Option<f64>) -> Vec<u64> {
        let mut pages = vec![0];
        let duration = header_duration.unwrap_or(self.duration);
        if self.pending || !duration.is_finite() || duration <= 1. {
            return pages;
        }
        let rate = size as f64 / duration;
        let mut at = 0_f64;
        let mut left = 60_f64;
        let mut skips = self.skips.clone();
        skips.retain(|&(a, b)| a >= 0. && b > a + 1. && b <= duration);
        skips.sort_by(|a, b| a.0.total_cmp(&b.0));
        skips.push((duration, duration));
        for (start, end) in skips {
            if start > at {
                let take = left.min(start - at);
                // Include the shared landing page so the decoder can start
                // at the end of a skip. Do not round the one-minute cap up.
                let first = (at * rate) as u64 / PAGE;
                let last = ((at + take) * rate) as u64 / PAGE;
                for index in first..last {
                    if index > 0 && pages.last() != Some(&(index * PAGE)) {
                        pages.push(index * PAGE);
                    }
                    // Bound work even for a malformed duration / huge ZIP64.
                    if pages.len() >= 2048 {
                        return pages;
                    }
                }
                left -= take;
                if left <= 0. {
                    break;
                }
            }
            at = at.max(end);
        }
        pages
    }
}

fn uint(bytes: &[u8]) -> Option<u64> {
    (1..=8)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0, |n, b| (n << 8) | u64::from(*b)))
}

fn element(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = bytes.first()?.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let size = uint(bytes.get(..len)?)? ^ (1 << (7 * len));
    let data = bytes.get(len..)?;
    Some(data.split_at_checked(usize::try_from(size).ok()?)?)
}

// Use the next file's own duration, even if it has never been played.
// A Matroska SeekHead can mention Info before the real Info element.
pub(super) fn duration(data: &[u8]) -> Option<f64> {
    let valid = |s: &f64| s.is_finite() && *s > 1. && *s < 86400.;
    if data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return data
            .windows(4)
            .enumerate()
            .filter(|(_, id)| *id == [0x15, 0x49, 0xa9, 0x66])
            .take(8)
            .find_map(|(pos, _)| {
                let (mut info, _) = element(&data[pos + 4..])?;
                let mut scale = 1_000_000.;
                let mut ticks = None;
                while !info.is_empty() {
                    let len = info[0].leading_zeros() as usize + 1;
                    let id = uint(info.get(..len)?)?;
                    let (value, rest) = element(&info[len..])?;
                    info = rest;
                    match (id, value.len()) {
                        (0x2ad7b1, _) => scale = uint(value)? as f64,
                        (0x4489, 4) => {
                            ticks = Some(f32::from_be_bytes(value.try_into().ok()?) as f64)
                        }
                        (0x4489, 8) => ticks = Some(f64::from_be_bytes(value.try_into().ok()?)),
                        _ => {}
                    }
                }
                Some(ticks? * scale / 1e9).filter(valid)
            });
    }
    if data.get(4..8)? == b"ftyp" {
        let i = data.windows(4).position(|s| s == b"mvhd")? + 4;
        let (offset, len) = match data.get(i)? {
            0 => (12, 4),
            1 => (20, 8),
            _ => return None,
        };
        let p = i + offset;
        let scale = uint(data.get(p..p + 4)?)? as f64;
        return Some(uint(data.get(p + 4..p + 4 + len)?)? as f64 / scale).filter(valid);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_minute_skips_intro_and_recap() {
        let mut opening = Opening {
            duration: 600.,
            skips: vec![(20., 80.), (0., 10.)],
            pending: true,
        };
        assert_eq!(opening.pages(60 * PAGE, None), [0]);
        opening.pending = false;
        assert_eq!(
            opening.pages(60 * PAGE, None),
            [0, PAGE, 8 * PAGE, 9 * PAGE, 10 * PAGE, 11 * PAGE, 12 * PAGE]
        );
        opening.skips.clear();
        assert_eq!(opening.pages(60 * PAGE, None).len(), 6);
        assert_eq!(opening.pages(60 * PAGE, Some(1200.)).len(), 3);
    }

    #[test]
    fn seek_only_past_contiguous_leading_skips() {
        let mut plan = Opening {
            duration: 600.,
            skips: vec![(6., 15.), (0., 7.), (20., 80.)],
            pending: false,
        };
        assert_eq!(plan.start(None), 15.);
        plan.skips.remove(1);
        assert_eq!(plan.start(None), 0.);
    }

    #[test]
    fn reads_matroska_duration_from_first_page() {
        let mut header = vec![
            0x1a, 0x45, 0xdf, 0xa3, 0x15, 0x49, 0xa9, 0x66, 0x8b, 0x44, 0x89, 0x88,
        ];
        header.extend_from_slice(&1_234_000_f64.to_be_bytes());
        assert_eq!(duration(&header), Some(1234.));
    }
}

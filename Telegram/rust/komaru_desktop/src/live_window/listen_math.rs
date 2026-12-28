//! Math for the voice message preview bar, by `history_view_voice_record_bar.cpp`.

use std::ops::Range;

const WAVEFORM_SAMPLES: usize = 100;
const RATE: u64 = 48_000;
const MIN_SAMPLES: u64 = RATE / 5;

/// Bars of a waveform for a place this wide, as the original counts them from values 0..=31.
pub(super) fn bars(waveform: &[u8], width: f32, bar: f32, skip: f32, min: f32, max: f32) -> Vec<f32> {
    if !width.is_finite()
        || !bar.is_finite()
        || !skip.is_finite()
        || !min.is_finite()
        || !max.is_finite()
        || width <= 0.
        || bar <= 0.
        || skip < 0.
    {
        return Vec::new();
    }
    let bar_full_width = bar + skip;
    if bar_full_width <= 0. || !bar_full_width.is_finite() {
        return Vec::new();
    }
    let total_bars_count_f = f64::from(width) / f64::from(bar_full_width);
    if total_bars_count_f <= 0. || !total_bars_count_f.is_finite() {
        return Vec::new();
    }
    let empty = waveform.is_empty();
    let samples_count = if empty { WAVEFORM_SAMPLES } else { waveform.len() };
    let samples_per_bar = samples_count as f64 / total_bars_count_f;
    if samples_per_bar <= 0. || !samples_per_bar.is_finite() {
        return Vec::new();
    }
    let total_bars_count = total_bars_count_f.min(i64::MAX as f64) as i64;
    let samples_count_i = samples_count as i64;
    let wavemax = if empty { 0 } else { waveform.iter().copied().max().unwrap_or(0) };
    let bar_norm_value = u64::from(wavemax) + 1;
    let max_delta = (max - min).max(0.);
    let top = min.max(max);
    let max_bars = total_bars_count_f.ceil() as usize;

    let mut result = Vec::with_capacity(max_bars.min(4096));
    let mut bar_counter = 0.0_f64;
    let mut next_bar_num = 0usize;
    let mut sum = 0_i64;
    let mut max_value = 0_u64;

    for i in 0..samples_count {
        let value = if empty { 0 } else { u64::from(waveform[i]) };
        if i != next_bar_num {
            max_value = max_value.max(value);
            sum = sum.saturating_add(total_bars_count);
            continue;
        }

        sum = sum.saturating_add(total_bars_count.saturating_sub(samples_count_i));
        let is_sum_smaller = sum < total_bars_count.saturating_add(1) / 2;
        if is_sum_smaller {
            max_value = max_value.max(value);
        }
        let bar_value = ((max_value as f64 * f64::from(max_delta)) / bar_norm_value as f64).round() as f32;
        let height = (min + bar_value).min(top);
        max_value = if is_sum_smaller { 0 } else { value };

        let last_bar_num = next_bar_num;
        while last_bar_num == next_bar_num {
            let prev = bar_counter;
            bar_counter += samples_per_bar;
            next_bar_num = bar_counter as usize;
            if result.len() < max_bars {
                result.push(height);
            }
            if bar_counter <= prev || result.len() >= max_bars {
                break;
            }
        }
        if result.len() >= max_bars {
            break;
        }
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Trim {
    pub left: f32,
    pub right: f32,
}

impl Trim {
    pub(super) fn full() -> Self {
        Self { left: 0., right: 1. }
    }

    fn clean(self) -> (f32, f32) {
        let left = if self.left.is_nan() { 0. } else { self.left.clamp(0., 1.) };
        let right = if self.right.is_nan() { 1. } else { self.right.clamp(left, 1.) };
        (left, right)
    }

    /// Moves one of the edges, by the limits of the original (the shortest part, one edge can not pass the other). `duration` in milliseconds.
    pub(super) fn moved(self, left_edge: bool, to: f32, duration: u64) -> Self {
        let (left, right) = self.clean();
        if to.is_nan() {
            return Self { left, right };
        }
        let min_delta = if duration == 0 {
            0.
        } else {
            let samples = (u128::from(duration) * u128::from(RATE)) / 1000;
            if samples == 0 {
                0.
            } else {
                (MIN_SAMPLES as f64 / samples as f64).clamp(0., 1.) as f32
            }
        };
        if left_edge {
            let max_left = (right - min_delta).clamp(0., right);
            Self { left: to.clamp(0., max_left), right }
        } else {
            let min_right = (left + min_delta).clamp(left, 1.);
            Self { left, right: to.clamp(min_right, 1.) }
        }
    }

    pub(super) fn is_full(self) -> bool {
        let (left, right) = self.clean();
        left <= 0. && right >= 1.
    }

    /// First and last sample of 48000 in a second, of `total`.
    pub(super) fn samples(self, total: u64) -> Range<u64> {
        let (left, right) = self.clean();
        let at = |part: f32| {
            if part <= 0. {
                0
            } else if part >= 1. {
                total
            } else {
                ((total as f64 * f64::from(part)).round() as u64).min(total)
            }
        };
        let from = at(left);
        let till = at(right).max(from);
        from..till
    }
}

/// `FormatTrimDuration`
pub(super) fn clock(ms: u64) -> String {
    let total = ms / 1000;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_exact_and_downsampled() {
        assert_eq!(bars(&[0, 31, 16, 31], 16., 3., 1., 2., 17.), vec![2., 17., 10., 17.]);
        assert_eq!(bars(&[0, 31, 0, 0, 16, 0, 0, 31], 16., 3., 1., 2., 17.), vec![2., 17., 10., 2.]);
        assert_eq!(bars(&[0, 0, 0, 0], 16., 3., 1., 2., 17.), vec![2., 2., 2., 2.]);
        let uniform = bars(&[15; 100], 196., 3., 1., 2., 17.);
        assert_eq!(uniform.len(), 49);
        assert!(uniform.iter().all(|&h| h == 16.));
        assert_eq!(bars(&[15; 100], 199., 3., 1., 2., 17.).len(), 50);
    }

    #[test]
    fn bars_empty_and_invalid_inputs() {
        assert_eq!(bars(&[], 100., 3., 1., 2., 17.), vec![2.; 25]);
        assert!(bars(&[10, 20], 0., 3., 1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], -10., 3., 1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], f32::NAN, 3., 1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], f32::INFINITY, 3., 1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], 100., 0., 1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], 100., f32::NAN, 1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], 100., 3., -1., 2., 17.).is_empty());
        assert!(bars(&[10, 20], 100., 3., f32::NAN, 2., 17.).is_empty());
        assert!(bars(&[10, 20], 100., 3., 1., f32::NAN, 17.).is_empty());
        assert!(bars(&[10, 20], 100., 3., 1., 2., f32::NAN).is_empty());
        assert_eq!(bars(&[10, 20], 8., 3., 1., 17., 2.), vec![17., 17.]);
        let single = bars(&[31], 16., 3., 1., 2., 17.);
        assert_eq!(single.len(), 4);
        assert!(single.iter().all(|&h| (2. ..=17.).contains(&h)));
        let large = bars(&[255, 0, 255], 12., 3., 1., 2., 17.);
        assert_eq!(large.len(), 3);
        assert!(large.iter().all(|&h| (2. ..=17.).contains(&h)));
    }

    #[test]
    fn trim_limits_and_edges() {
        assert_eq!(Trim::full(), Trim { left: 0., right: 1. });
        assert!(Trim::full().is_full());

        let moved = Trim::full().moved(true, 0.5, 1000);
        assert_eq!(moved, Trim { left: 0.5, right: 1. });
        assert!(!moved.is_full());

        let clamped_left = Trim::full().moved(true, 0.95, 1000);
        assert!((clamped_left.left - 0.8).abs() < 1e-6);
        assert_eq!(clamped_left.right, 1.);

        let clamped_right = moved.moved(false, 0.2, 1000);
        assert_eq!(clamped_right.left, 0.5);
        assert!((clamped_right.right - 0.7).abs() < 1e-6);

        assert_eq!(Trim::full().moved(true, -0.5, 1000), Trim::full());
        assert_eq!(moved.moved(false, 1.5, 1000), moved);

        assert_eq!(Trim::full().moved(true, 0.5, 100), Trim::full());
        assert_eq!(Trim::full().moved(false, 0.5, 100), Trim::full());

        let zero_left = Trim::full().moved(true, 0.5, 0);
        assert_eq!(zero_left, Trim { left: 0.5, right: 1. });
        assert_eq!(zero_left.moved(false, 0.2, 0), Trim { left: 0.5, right: 0.5 });

        assert_eq!(Trim::full().moved(true, f32::NAN, 1000), Trim::full());
        assert_eq!(Trim { left: f32::NAN, right: f32::NAN }.moved(false, 0.5, 1000), Trim { left: 0., right: 0.5 });
        let inverted = Trim { left: 0.8, right: 0.2 }.moved(true, 0.5, 1000);
        assert!(inverted.left <= inverted.right);
        assert!((Trim::full().moved(true, f32::INFINITY, 1000).left - 0.8).abs() < 1e-6);
        assert_eq!(Trim::full().moved(true, f32::NEG_INFINITY, 1000), Trim::full());
    }

    #[test]
    fn trim_samples() {
        assert_eq!(Trim::full().samples(48_000), 0..48_000);
        assert_eq!(Trim { left: 0.25, right: 0.75 }.samples(48_000), 12_000..36_000);
        assert_eq!(Trim::full().samples(0), 0..0);
        assert_eq!(Trim { left: 0.5, right: 0.5 }.samples(48_000), 24_000..24_000);
        assert_eq!(Trim { left: f32::NAN, right: 0.5 }.samples(100), 0..50);
        assert_eq!(Trim { left: 0.8, right: 0.2 }.samples(100), 80..80);
        assert_eq!(Trim::full().samples(u64::MAX), 0..u64::MAX);
    }

    #[test]
    fn clock_formats() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(999), "0:00");
        assert_eq!(clock(1_000), "0:01");
        assert_eq!(clock(59_000), "0:59");
        assert_eq!(clock(60_000), "1:00");
        assert_eq!(clock(599_000), "9:59");
        assert_eq!(clock(600_000), "10:00");
        assert_eq!(clock(3_599_000), "59:59");
        assert_eq!(clock(3_600_000), "1:00:00");
        assert_eq!(clock(3_661_000), "1:01:01");
        assert_eq!(clock(36_000_000), "10:00:00");
        assert!(!clock(u64::MAX).is_empty());
    }
}

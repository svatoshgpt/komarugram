//! Bars of voice messages, by `PaintWaveform` of `history_view_document.cpp`.

const WAVEFORM_SAMPLES_COUNT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub left: f32,
    pub top: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub bar: f32,
    pub skip: f32,
    pub min: f32,
    pub max: f32,
    pub line: f32,
}

pub fn decode(encoded: &[u8]) -> Vec<u8> {
    let values_count = (encoded.len() / 5) * 8 + ((encoded.len() % 5) * 8) / 5;
    if values_count == 0 {
        return Vec::new();
    }

    let mut result = Vec::with_capacity(values_count);
    for i in 0..values_count {
        let bit_index = i * 5;
        let byte_index = bit_index / 8;
        let bit_shift = bit_index % 8;
        let low = u16::from(encoded[byte_index]);
        let high = encoded.get(byte_index + 1).copied().map_or(0, u16::from);
        let value = low | (high << 8);
        result.push(((value >> bit_shift) & 0x1F) as u8);
    }
    result
}

pub fn bars(values: &[u8], width: f32, look: &Look) -> Vec<Bar> {
    let step = look.bar + look.skip;
    if width <= 0.0 || !width.is_finite() || step <= 0.0 || !step.is_finite() {
        return Vec::new();
    }

    let wf_size = if values.is_empty() {
        WAVEFORM_SAMPLES_COUNT
    } else {
        values.len()
    };
    let bar_count = ((width / step) as usize).min(wf_size);
    if bar_count == 0 {
        return Vec::new();
    }

    let wavemax = values.iter().copied().max().unwrap_or(0);
    let bar_norm_value = i32::from(wavemax) + 1;
    let max_delta = (look.max - look.min) as i32;
    let half = bar_count.div_ceil(2);

    let mut result = Vec::with_capacity(bar_count);
    let mut bar_left = 0.0_f32;
    let mut sum = 0usize;
    let mut max_value = 0u8;

    for i in 0..wf_size {
        let value = values.get(i).copied().unwrap_or(0);
        if bar_count < wf_size - sum {
            max_value = max_value.max(value);
            sum += bar_count;
            continue;
        }

        // Carry fractional remainder across the wf_size * bar_count grid.
        sum = bar_count - (wf_size - sum);
        if sum < half {
            max_value = max_value.max(value);
        }

        let bar_value = ((i32::from(max_value) * max_delta) + (bar_norm_value / 2))
            / bar_norm_value;
        let bar_value_f = bar_value as f32;
        result.push(Bar {
            left: bar_left,
            top: look.line + (look.max - bar_value_f) / 2.0,
            height: look.min + bar_value_f,
        });

        bar_left += step;
        max_value = if sum < half { 0 } else { value };
    }

    result
}

pub fn split(bar: &Bar, bar_width: f32, active: f32) -> (f32, f32) {
    if bar_width <= 0.0 || !bar_width.is_finite() {
        return (0.0, 0.0);
    }
    if bar.left < active && bar.left + bar_width > active {
        let left_width = active - bar.left;
        let right_width = bar_width - left_width;
        (left_width, right_width)
    } else if bar.left < active {
        (bar_width, 0.0)
    } else {
        (0.0, bar_width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_LOOK: Look = Look {
        bar: 2.0,
        skip: 1.0,
        min: 3.0,
        max: 17.0,
        line: 1.0,
    };

    fn encode(values: &[u8]) -> Vec<u8> {
        let total_bits = values.len() * 5;
        let mut out = vec![0u8; total_bits.div_ceil(8)];
        for (i, &v) in values.iter().enumerate() {
            let bit_index = i * 5;
            let byte_index = bit_index / 8;
            let bit_shift = bit_index % 8;
            let shifted = u16::from(v & 0x1F) << bit_shift;
            out[byte_index] |= (shifted & 0xFF) as u8;
            if let Some(next) = out.get_mut(byte_index + 1) {
                *next |= (shifted >> 8) as u8;
            }
        }
        out
    }

    #[test]
    fn decode_empty_and_known_bytes() {
        assert_eq!(decode(&[]), Vec::<u8>::new());
        // 0xF5 = 0b111_10101 -> value 0 is 21, top 3 bits ignored.
        assert_eq!(decode(&[0xF5]), vec![21]);
        // [0x1F, 0xC4] = 0b1_10001_00000_11111 -> [31, 0, 17], top bit ignored.
        assert_eq!(decode(&[0x1F, 0xC4]), vec![31, 0, 17]);
        // Exact 5-byte packing for [1, 2, 3, 4, 5, 6, 7, 31].
        assert_eq!(
            decode(&[0x41, 0x0C, 0x52, 0xCC, 0xF9]),
            vec![1, 2, 3, 4, 5, 6, 7, 31]
        );
    }

    #[test]
    fn decode_round_trip() {
        for len in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 13, 100] {
            let input: Vec<u8> = (0..len).map(|i| ((i * 7 + 3) % 32) as u8).collect();
            let decoded = decode(&encode(&input));
            assert!(decoded.len() >= len);
            assert_eq!(&decoded[..len], input.as_slice());
            assert!(decoded[len..].iter().all(|&v| v == 0));
        }

        let full_100: Vec<u8> = (0..100).map(|i| (i % 32) as u8).collect();
        assert_eq!(decode(&encode(&full_100)), full_100);
    }

    #[test]
    fn bars_silence_empty_and_zeros() {
        let from_empty = bars(&[], 30.0, &DEFAULT_LOOK);
        assert_eq!(from_empty.len(), 10);
        for (i, bar) in from_empty.iter().enumerate() {
            assert_eq!(
                *bar,
                Bar {
                    left: (i as f32) * 3.0,
                    top: 9.5,
                    height: 3.0,
                }
            );
        }

        let capped_empty = bars(&[], 500.0, &DEFAULT_LOOK);
        assert_eq!(capped_empty.len(), WAVEFORM_SAMPLES_COUNT);

        let zeros = vec![0u8; 6];
        let from_zeros = bars(&zeros, 30.0, &DEFAULT_LOOK);
        assert_eq!(from_zeros.len(), 6);
        assert!(from_zeros.iter().all(|b| b.height == 3.0 && b.top == 9.5));
    }

    #[test]
    fn bars_rising_sound() {
        let values = [0u8, 10, 20, 31];

        let four = bars(&values, 12.0, &DEFAULT_LOOK);
        assert_eq!(
            four,
            vec![
                Bar { left: 0.0, top: 9.5, height: 3.0 },
                Bar { left: 3.0, top: 7.5, height: 7.0 },
                Bar { left: 6.0, top: 5.0, height: 12.0 },
                Bar { left: 9.0, top: 2.5, height: 17.0 },
            ]
        );

        let three = bars(&values, 9.0, &DEFAULT_LOOK);
        assert_eq!(
            three,
            vec![
                Bar { left: 0.0, top: 9.5, height: 3.0 },
                Bar { left: 3.0, top: 5.0, height: 12.0 },
                Bar { left: 6.0, top: 2.5, height: 17.0 },
            ]
        );

        let two = bars(&values, 6.0, &DEFAULT_LOOK);
        assert_eq!(
            two,
            vec![
                Bar { left: 0.0, top: 7.5, height: 7.0 },
                Bar { left: 3.0, top: 2.5, height: 17.0 },
            ]
        );
    }

    #[test]
    fn bars_non_positive_and_non_finite_width() {
        let values = [1u8, 2, 3];
        assert!(bars(&values, 0.0, &DEFAULT_LOOK).is_empty());
        assert!(bars(&values, 2.5, &DEFAULT_LOOK).is_empty());
        assert!(bars(&values, -10.0, &DEFAULT_LOOK).is_empty());
        assert!(bars(&values, f32::NAN, &DEFAULT_LOOK).is_empty());
        assert!(bars(&values, f32::INFINITY, &DEFAULT_LOOK).is_empty());
        assert!(bars(&values, f32::NEG_INFINITY, &DEFAULT_LOOK).is_empty());

        let zero_step = Look {
            bar: 0.0,
            skip: 0.0,
            ..DEFAULT_LOOK
        };
        assert!(bars(&values, 30.0, &zero_step).is_empty());
    }

    #[test]
    fn split_all_three_cases() {
        let bar = Bar {
            left: 3.0,
            top: 5.0,
            height: 12.0,
        };
        assert_eq!(split(&bar, 2.0, 1.0), (0.0, 2.0));
        assert_eq!(split(&bar, 2.0, 3.0), (0.0, 2.0));
        assert_eq!(split(&bar, 2.0, 3.5), (0.5, 1.5));
        assert_eq!(split(&bar, 2.0, 5.0), (2.0, 0.0));
        assert_eq!(split(&bar, 2.0, 10.0), (2.0, 0.0));
        assert_eq!(split(&bar, 0.0, 4.0), (0.0, 0.0));
        assert_eq!(split(&bar, -2.0, 4.0), (0.0, 0.0));
        assert_eq!(split(&bar, 2.0, f32::NAN), (0.0, 2.0));
    }
}

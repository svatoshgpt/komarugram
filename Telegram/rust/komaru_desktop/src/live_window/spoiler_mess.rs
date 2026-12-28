//! Frames of moving particles, by `GenerateSpoilerMess`.

const MAX_SIDE: usize = 2048;
const DEFAULT_FRAME_DURATION: u64 = 33;
const DEFAULT_FRAMES_COUNT: usize = 60;
const MAX_SPEED_STEPS: f64 = 2_000_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Descriptor {
    pub particle_fade_in_duration: u64,
    pub particle_shown_duration: u64,
    pub particle_fade_out_duration: u64,
    pub particle_size_min: f64,
    pub particle_size_max: f64,
    pub particle_speed_min: f64,
    pub particle_speed_max: f64,
    pub particle_sprites_count: usize,
    pub particles_count: usize,
    pub canvas_size: usize,
    pub frames_count: usize,
    pub frame_duration: u64,
}

impl Descriptor {
    pub(super) fn text(scale: f32) -> Self {
        let s = sanitized_scale(scale, 128.0);
        Self {
            particle_fade_in_duration: 350,
            particle_shown_duration: 200,
            particle_fade_out_duration: 350,
            particle_size_min: 1.5 * s,
            particle_size_max: 2.0 * s,
            particle_speed_min: 2.5 * s,
            particle_speed_max: 7.5 * s,
            particle_sprites_count: 5,
            particles_count: 7000,
            canvas_size: (128.0 * s).round() as usize,
            frames_count: DEFAULT_FRAMES_COUNT,
            frame_duration: DEFAULT_FRAME_DURATION,
        }
    }

    pub(super) fn image(scale: f32) -> Self {
        let s = sanitized_scale(scale, 256.0);
        Self {
            particle_fade_in_duration: 500,
            particle_shown_duration: 0,
            particle_fade_out_duration: 500,
            particle_size_min: 1.5 * s,
            particle_size_max: 2.0 * s,
            particle_speed_min: 7.5 * s,
            particle_speed_max: 25.0 * s,
            particle_sprites_count: 5,
            particles_count: 2000,
            canvas_size: (256.0 * s).round() as usize,
            frames_count: DEFAULT_FRAMES_COUNT,
            frame_duration: DEFAULT_FRAME_DURATION,
        }
    }
}

pub(super) struct Mess {
    pub side: usize,
    pub frames: usize,
    pub duration: u64,
    pub alpha: Vec<u8>,
}

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn index(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        self.next_u64() % bound
    }
}

struct Particle {
    start: u64,
    sprite_index: usize,
    x: usize,
    y: usize,
    dx: f64,
    dy: f64,
}

struct SpritePixel {
    dx: usize,
    dy: usize,
    cov: u8,
}

struct Sprite {
    pixels: Vec<SpritePixel>,
}

fn sanitized_scale(scale: f32, base_side: f64) -> f64 {
    if !scale.is_finite() || scale <= 0.0 {
        return 0.0;
    }
    f64::from(scale).min(MAX_SIDE as f64 / base_side)
}

#[inline]
fn div255(x: u32) -> u32 {
    let t = x + 128;
    (t + (t >> 8)) >> 8
}

fn random_speed(descriptor: &Descriptor, lifetime: u64, rng: &mut Rng) -> (f64, f64) {
    let count = descriptor.particles_count as u64;
    let speed_min = descriptor.particle_speed_min;
    let speed_max = descriptor.particle_speed_max;
    let value = rng.index(count.saturating_mul(2).saturating_add(2));
    if !speed_min.is_finite() || !speed_max.is_finite() || lifetime == 0 || count == 0 {
        return (0.0, 0.0);
    }
    let negative = value < count.saturating_add(1);
    let module = if negative { value } else { value - count - 1 };
    let speed = speed_min + ((speed_max - speed_min) * module as f64) / count as f64;
    if !(speed_max > 0.0) {
        return (0.0, 0.0);
    }
    let max_f = (speed_max * lifetime as f64).ceil();
    if !max_f.is_finite() || max_f < 1.0 {
        return (0.0, 0.0);
    }
    let max = max_f.min(MAX_SPEED_STEPS) as u64;
    let raw_x = rng.index(2 * max + 1);
    let x = (raw_x as f64 - max as f64) / max as f64;
    let y = (1.0 - x * x).max(0.0).sqrt() * if negative { -1.0 } else { 1.0 };
    let k = speed / lifetime as f64;
    if !k.is_finite() {
        return (0.0, 0.0);
    }
    (k * x, k * y)
}

fn generate_particle(
    descriptor: &Descriptor,
    index: usize,
    side: usize,
    lifetime: u64,
    full_duration: u64,
    rng: &mut Rng,
) -> Particle {
    let (dx, dy) = random_speed(descriptor, lifetime, rng);
    let start = ((index as u128) * (full_duration as u128)
        / (descriptor.particles_count as u128)) as u64;
    let sprite_index = rng.index(descriptor.particle_sprites_count as u64) as usize;
    let x = rng.index(side as u64) as usize;
    let y = rng.index(side as u64) as usize;
    Particle {
        start,
        sprite_index,
        x,
        y,
        dx,
        dy,
    }
}

fn generate_sprite(
    count: usize,
    min_size: f64,
    max_size: f64,
    index: usize,
    sprite_size: usize,
) -> Sprite {
    let middle = count / 2;
    let delta = max_size - min_size;
    let width = if index < middle {
        min_size + delta * (middle - index) as f64 / middle as f64
    } else {
        min_size
    };
    let height = if index > middle {
        min_size + delta * (index - middle) as f64 / (count - 1 - middle) as f64
    } else {
        min_size
    };
    let hw = width * 0.5;
    let hh = height * 0.5;
    let cx = 1.0 + hw;
    let cy = 1.0 + hh;
    let radius = (min_size * 0.5).min(hw).min(hh).max(0.0);
    let r2 = radius * radius;
    let ix = hw - radius;
    let iy = hh - radius;

    let mut pixels = Vec::new();
    for py in 0..sprite_size {
        for px in 0..sprite_size {
            let mut hits = 0u32;
            for sub_y in 0..4 {
                let sy = py as f64 + (sub_y as f64 + 0.5) * 0.25;
                let oy = ((sy - cy).abs() - iy).max(0.0);
                let oy2 = oy * oy;
                for sub_x in 0..4 {
                    let sx = px as f64 + (sub_x as f64 + 0.5) * 0.25;
                    let ox = ((sx - cx).abs() - ix).max(0.0);
                    if ox * ox + oy2 <= r2 {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                pixels.push(SpritePixel {
                    dx: px,
                    dy: py,
                    cov: ((hits * 255 + 8) / 16) as u8,
                });
            }
        }
    }
    Sprite { pixels }
}

fn paint_one_at(
    frame_alpha: &mut [u8],
    side: usize,
    sprite_size: usize,
    descriptor: &Descriptor,
    single_duration: u64,
    sprites: &[Sprite],
    particle: &Particle,
    now: i128,
) {
    if now <= 0 || now >= i128::from(single_duration) {
        return;
    }
    let now_u64 = now as u64;
    let fade_in = descriptor.particle_fade_in_duration;
    let fade_out = descriptor.particle_fade_out_duration;
    let opacity = if now_u64 < fade_in {
        now_u64 as f64 / fade_in as f64
    } else if now_u64 > single_duration - fade_out {
        (single_duration - now_u64) as f64 / fade_out as f64
    } else {
        1.0
    };
    let opacity_u32 = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    if opacity_u32 == 0 {
        return;
    }
    let sprite = &sprites[particle.sprite_index];
    let side_i128 = side as i128;
    let now_f = now_u64 as f64;
    let x = (particle.x as i128 + (now_f * particle.dx).round() as i64 as i128)
        .rem_euclid(side_i128) as usize;
    let y = (particle.y as i128 + (now_f * particle.dy).round() as i64 as i128)
        .rem_euclid(side_i128) as usize;

    // SourceOver compositing for pure white particles reduces to alpha blending.
    if x + sprite_size <= side && y + sprite_size <= side {
        for sp in &sprite.pixels {
            let src = div255(opacity_u32 * u32::from(sp.cov));
            if src == 0 {
                continue;
            }
            let idx = (y + sp.dy) * side + (x + sp.dx);
            let dst = u32::from(frame_alpha[idx]);
            frame_alpha[idx] = (src + div255(dst * (255 - src))) as u8;
        }
    } else {
        for sp in &sprite.pixels {
            let src = div255(opacity_u32 * u32::from(sp.cov));
            if src == 0 {
                continue;
            }
            let px = (x + sp.dx) % side;
            let py = (y + sp.dy) % side;
            let idx = py * side + px;
            let dst = u32::from(frame_alpha[idx]);
            frame_alpha[idx] = (src + div255(dst * (255 - src))) as u8;
        }
    }
}

/// The same seed makes the same picture.
pub(super) fn generate(descriptor: &Descriptor, seed: u64) -> Mess {
    let side = descriptor.canvas_size.min(MAX_SIDE);
    let frames = descriptor.frames_count;
    let duration = descriptor.frame_duration;

    if side == 0 || frames == 0 {
        return Mess {
            side,
            frames,
            duration,
            alpha: Vec::new(),
        };
    }

    let Some(frame_len) = side.checked_mul(side) else {
        return Mess {
            side: 0,
            frames: 0,
            duration,
            alpha: Vec::new(),
        };
    };
    let Some(total_len) = frame_len.checked_mul(frames) else {
        return Mess {
            side,
            frames: 0,
            duration,
            alpha: Vec::new(),
        };
    };

    let mut alpha = Vec::new();
    if alpha.try_reserve_exact(total_len).is_err() {
        return Mess {
            side,
            frames: 0,
            duration,
            alpha: Vec::new(),
        };
    }
    alpha.resize(total_len, 0);

    let min_raw = descriptor.particle_size_min;
    let max_raw = descriptor.particle_size_max;
    let single_duration = descriptor
        .particle_fade_in_duration
        .saturating_add(descriptor.particle_shown_duration)
        .saturating_add(descriptor.particle_fade_out_duration);

    if descriptor.particles_count == 0
        || descriptor.particle_sprites_count == 0
        || duration == 0
        || single_duration == 0
        || !min_raw.is_finite()
        || !max_raw.is_finite()
        || min_raw <= 0.0
        || max_raw < min_raw
    {
        return Mess {
            side,
            frames,
            duration,
            alpha,
        };
    }

    let min_size = min_raw.min(MAX_SIDE as f64);
    let max_size = max_raw.min(MAX_SIDE as f64);
    let sprite_size = 2 + max_size.ceil() as usize;
    let full_duration = (frames as u64).saturating_mul(duration);

    let mut particles = Vec::new();
    if particles.try_reserve_exact(descriptor.particles_count).is_err() {
        return Mess {
            side,
            frames,
            duration,
            alpha,
        };
    }
    let mut sprites = Vec::new();
    if sprites
        .try_reserve_exact(descriptor.particle_sprites_count)
        .is_err()
    {
        return Mess {
            side,
            frames,
            duration,
            alpha,
        };
    }

    let mut rng = Rng::new(seed);
    for i in 0..descriptor.particles_count {
        particles.push(generate_particle(
            descriptor,
            i,
            side,
            single_duration,
            full_duration,
            &mut rng,
        ));
    }
    for i in 0..descriptor.particle_sprites_count {
        sprites.push(generate_sprite(
            descriptor.particle_sprites_count,
            min_size,
            max_size,
            i,
            sprite_size,
        ));
    }

    let full_i128 = i128::from(full_duration);
    for frame in 0..frames {
        let time = i128::from((frame as u64).saturating_mul(duration));
        let frame_start = frame * frame_len;
        let frame_alpha = &mut alpha[frame_start..frame_start + frame_len];
        for particle in &particles {
            let start = i128::from(particle.start);
            paint_one_at(
                frame_alpha,
                side,
                sprite_size,
                descriptor,
                single_duration,
                &sprites,
                particle,
                time - start,
            );
            paint_one_at(
                frame_alpha,
                side,
                sprite_size,
                descriptor,
                single_duration,
                &sprites,
                particle,
                time + full_i128 - start,
            );
        }
    }

    Mess {
        side,
        frames,
        duration,
        alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean_alpha(frame: &[u8]) -> f64 {
        let sum: u64 = frame.iter().map(|&v| u64::from(v)).sum();
        sum as f64 / frame.len() as f64
    }

    #[test]
    fn same_seed_gives_same_data() {
        let desc = Descriptor::text(1.0);
        let a = generate(&desc, 12345);
        let b = generate(&desc, 12345);
        let c = generate(&desc, 12346);
        assert_eq!(a.side, b.side);
        assert_eq!(a.frames, b.frames);
        assert_eq!(a.duration, b.duration);
        assert_eq!(a.alpha, b.alpha);
        assert_ne!(a.alpha, c.alpha);

        let zero_seed = generate(&desc, 0);
        assert!(zero_seed.alpha.iter().any(|&v| v > 0));
    }

    #[test]
    fn sizes_match_descriptors() {
        let text = generate(&Descriptor::text(1.0), 7);
        assert_eq!(text.side, 128);
        assert_eq!(text.frames, 60);
        assert_eq!(text.duration, 33);
        assert_eq!(text.alpha.len(), 128 * 128 * 60);

        let image = generate(&Descriptor::image(1.0), 7);
        assert_eq!(image.side, 256);
        assert_eq!(image.frames, 60);
        assert_eq!(image.duration, 33);
        assert_eq!(image.alpha.len(), 256 * 256 * 60);

        let scaled = Descriptor::text(2.0);
        assert_eq!(scaled.canvas_size, 256);

        let clamped = generate(
            &Descriptor {
                canvas_size: 4096,
                frames_count: 1,
                particles_count: 10,
                ..Descriptor::text(1.0)
            },
            1,
        );
        assert_eq!(clamped.side, 2048);
        assert_eq!(clamped.alpha.len(), 2048 * 2048);
    }

    #[test]
    fn every_frame_has_content() {
        let mess = generate(&Descriptor::text(1.0), 99);
        let frame_len = mess.side * mess.side;
        for f in 0..mess.frames {
            let slice = &mess.alpha[f * frame_len..(f + 1) * frame_len];
            assert!(slice.iter().any(|&v| v > 0), "frame {f} is empty");
        }
    }

    #[test]
    fn first_and_last_frame_have_similar_opacity() {
        let mess = generate(&Descriptor::text(1.0), 2026);
        let frame_len = mess.side * mess.side;
        let first = mean_alpha(&mess.alpha[..frame_len]);
        let last = mean_alpha(&mess.alpha[(mess.frames - 1) * frame_len..]);
        assert!(first > 0.0);
        assert!(last > 0.0);
        let diff = (first - last).abs();
        assert!(diff < 2.0, "first={first}, last={last}, diff={diff}");
    }

    #[test]
    fn particle_wraps_across_edges() {
        let desc = Descriptor {
            particle_fade_in_duration: 10,
            particle_shown_duration: 100,
            particle_fade_out_duration: 10,
            particle_size_min: 4.0,
            particle_size_max: 4.0,
            particle_speed_min: 0.0,
            particle_speed_max: 0.0,
            particle_sprites_count: 1,
            particles_count: 1,
            canvas_size: 8,
            frames_count: 5,
            frame_duration: 33,
        };

        let mut saw_horizontal_wrap = false;
        let mut saw_vertical_wrap = false;
        let side = desc.canvas_size;
        let frame_len = side * side;

        for seed in 1..1000u64 {
            let mess = generate(&desc, seed);
            let frame = &mess.alpha[frame_len..2 * frame_len];

            let left_mask: Vec<bool> = (0..side).map(|y| frame[y * side] > 0).collect();
            let right_mask: Vec<bool> = (0..side)
                .map(|y| frame[y * side + (side - 1)] > 0)
                .collect();
            let has_empty_col =
                (1..side - 1).any(|x| (0..side).all(|y| frame[y * side + x] == 0));
            if left_mask.iter().any(|&v| v) && right_mask.iter().any(|&v| v) && has_empty_col {
                assert_eq!(left_mask, right_mask);
                saw_horizontal_wrap = true;
            }

            let top_mask: Vec<bool> = frame[..side].iter().map(|&v| v > 0).collect();
            let bottom_mask: Vec<bool> = frame[(side - 1) * side..side * side]
                .iter()
                .map(|&v| v > 0)
                .collect();
            let has_empty_row = (1..side - 1)
                .any(|y| frame[y * side..(y + 1) * side].iter().all(|&v| v == 0));
            if top_mask.iter().any(|&v| v) && bottom_mask.iter().any(|&v| v) && has_empty_row {
                assert_eq!(top_mask, bottom_mask);
                saw_vertical_wrap = true;
            }

            if saw_horizontal_wrap && saw_vertical_wrap {
                break;
            }
        }

        assert!(saw_horizontal_wrap, "did not observe horizontal wrap");
        assert!(saw_vertical_wrap, "did not observe vertical wrap");
    }

    #[test]
    fn strange_descriptors_do_not_panic() {
        let base = Descriptor::text(1.0);

        let zero_particles = generate(
            &Descriptor {
                particles_count: 0,
                ..base
            },
            1,
        );
        assert_eq!(zero_particles.alpha.len(), 128 * 128 * 60);
        assert!(zero_particles.alpha.iter().all(|&v| v == 0));

        let zero_frames = generate(
            &Descriptor {
                frames_count: 0,
                ..base
            },
            1,
        );
        assert_eq!(zero_frames.frames, 0);
        assert!(zero_frames.alpha.is_empty());

        let zero_side = generate(
            &Descriptor {
                canvas_size: 0,
                ..base
            },
            1,
        );
        assert_eq!(zero_side.side, 0);
        assert!(zero_side.alpha.is_empty());

        let zero_sprites = generate(
            &Descriptor {
                particle_sprites_count: 0,
                frames_count: 2,
                ..base
            },
            1,
        );
        assert!(zero_sprites.alpha.iter().all(|&v| v == 0));

        let zero_duration = generate(
            &Descriptor {
                frame_duration: 0,
                frames_count: 2,
                ..base
            },
            1,
        );
        assert!(zero_duration.alpha.iter().all(|&v| v == 0));

        let zero_life = generate(
            &Descriptor {
                particle_fade_in_duration: 0,
                particle_shown_duration: 0,
                particle_fade_out_duration: 0,
                frames_count: 2,
                ..base
            },
            1,
        );
        assert!(zero_life.alpha.iter().all(|&v| v == 0));

        let nan_desc = generate(
            &Descriptor {
                particle_size_min: f64::NAN,
                particle_size_max: f64::NAN,
                particle_speed_min: f64::NAN,
                particle_speed_max: f64::NAN,
                frames_count: 2,
                ..base
            },
            1,
        );
        assert!(nan_desc.alpha.iter().all(|&v| v == 0));

        let inverted_sizes = generate(
            &Descriptor {
                particle_size_min: 3.0,
                particle_size_max: 1.0,
                frames_count: 2,
                ..base
            },
            1,
        );
        assert!(inverted_sizes.alpha.iter().all(|&v| v == 0));

        let short_loop = generate(
            &Descriptor {
                frames_count: 5,
                frame_duration: 33,
                ..base
            },
            1,
        );
        assert_eq!(short_loop.alpha.len(), 128 * 128 * 5);

        let inf_speed = generate(
            &Descriptor {
                particle_speed_min: f64::NEG_INFINITY,
                particle_speed_max: f64::INFINITY,
                frames_count: 2,
                particles_count: 10,
                ..base
            },
            1,
        );
        assert_eq!(inf_speed.alpha.len(), 128 * 128 * 2);

        let huge_frames = generate(
            &Descriptor {
                frames_count: usize::MAX,
                ..base
            },
            1,
        );
        assert!(huge_frames.alpha.is_empty());

        for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(Descriptor::text(scale).canvas_size, 0);
            assert_eq!(Descriptor::image(scale).canvas_size, 0);
            assert!(generate(&Descriptor::text(scale), 1).alpha.is_empty());
        }
    }
}

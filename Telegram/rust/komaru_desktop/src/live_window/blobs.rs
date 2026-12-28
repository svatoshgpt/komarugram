//! Blobs around the record button, by `blob.cpp` and `blobs.cpp`.

use std::f64::consts::PI;

const DEFAULT_MIN_SPEED: f32 = 0.8;
const DEFAULT_MAX_SPEED: f32 = 8.2;
const MIN_SEGMENT_SPEED: f64 = 0.017;
const SEGMENT_SPEED_DIFF: f64 = 0.003;

const RATE_LIMIT_F: f64 = 1000.0 / 60.0;
const RATE_LIMIT: u64 = (RATE_LIMIT_F + 0.5) as u64;
const MAX_DT: u64 = 20;

const MAX_LEVEL: f64 = 1800.0;
const BLOB_ALPHA: f32 = 76.0 / 255.0;
const BLOB_MAX_SPEED: f32 = 5.0;
const LEVEL_DURATION: f64 = 100.0 + 500.0 * 0.33;

const RECORD_MINOR_SEGMENTS: usize = 9;
const RECORD_MAJOR_SEGMENTS: usize = 12;

const MINOR_BLOB_MIN_RADIUS: f32 = komaru_style::historyRecordMinorBlobMinRadius;
const MINOR_BLOB_MAX_RADIUS: f32 = komaru_style::historyRecordMinorBlobMaxRadius;
const MAJOR_BLOB_MIN_RADIUS: f32 = komaru_style::historyRecordMajorBlobMinRadius;
const MAJOR_BLOB_MAX_RADIUS: f32 = komaru_style::historyRecordMajorBlobMaxRadius;

#[derive(Clone, Copy)]
struct BlobData {
    segments_count: usize,
    min_scale: f32,
    min_radius: f32,
    max_radius: f32,
    speed_scale: f32,
    alpha: f32,
    min_speed: f32,
    max_speed: f32,
}

const BLOB_DATAS: [BlobData; 2] = [
    BlobData {
        segments_count: RECORD_MINOR_SEGMENTS,
        min_scale: 0.605229,
        min_radius: MINOR_BLOB_MIN_RADIUS,
        max_radius: MINOR_BLOB_MAX_RADIUS,
        speed_scale: 1.0,
        alpha: BLOB_ALPHA,
        min_speed: 0.0,
        max_speed: BLOB_MAX_SPEED,
    },
    BlobData {
        segments_count: RECORD_MAJOR_SEGMENTS,
        min_scale: 0.553943,
        min_radius: MAJOR_BLOB_MIN_RADIUS,
        max_radius: MAJOR_BLOB_MAX_RADIUS,
        speed_scale: 1.0,
        alpha: BLOB_ALPHA,
        min_speed: 0.0,
        max_speed: BLOB_MAX_SPEED,
    },
];

/// One closed outline of cubic curves around (0, 0).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Outline {
    pub start: [f32; 2],
    pub curves: Vec<[[f32; 2]; 3]>, // two control points and the end
    pub alpha: f32,
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn random_additional(&mut self) -> f64 {
        ((self.next_u64() >> 32) as i32 % 100) as f64 / 100.0
    }
}

struct ContinuousValue {
    duration: f64,
    to: f64,
    cur: f64,
    delta: f64,
}

impl ContinuousValue {
    fn new(duration: f64) -> Self {
        Self {
            duration,
            to: 0.0,
            cur: 0.0,
            delta: 0.0,
        }
    }

    fn start(&mut self, to: f64) {
        self.to = to;
        self.delta = (self.to - self.cur) / self.duration;
    }

    fn current(&self) -> f64 {
        self.cur
    }

    fn update(&mut self, dt: u64) {
        if self.to != self.cur {
            self.cur += self.delta * (dt as f64);
            if (self.to != self.cur) && ((self.delta > 0.0) == (self.cur > self.to)) {
                self.cur = self.to;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Radiuses {
    min: f32,
    max: f32,
}

#[derive(Clone, Copy)]
struct TwoValues {
    current: f32,
    next: f32,
}

impl TwoValues {
    fn new() -> Self {
        Self {
            current: 0.0,
            next: 0.0,
        }
    }

    fn set_next(&mut self, v: f32) {
        self.current = self.next;
        self.next = v;
    }
}

#[derive(Clone, Copy)]
struct Segment {
    progress: f32,
    speed: f32,
    radius: TwoValues,
    angle: TwoValues,
}

impl Segment {
    fn new() -> Self {
        Self {
            progress: 0.0,
            speed: 0.0,
            radius: TwoValues::new(),
            angle: TwoValues::new(),
        }
    }
}

struct RadialBlob {
    min_speed: f32,
    max_speed: f32,
    radiuses: Radiuses,
    segment_length: f64,
    min_scale: f32,
    segment_angle: f32,
    angle_diff: f32,
    segments: Vec<Segment>,
    scale: f64,
}

impl RadialBlob {
    fn new(n: usize, min_scale: f32, min_speed: f32, max_speed: f32) -> Self {
        let segment_angle = (360.0 / (n as f64)) as f32;
        Self {
            min_speed: if min_speed != 0.0 {
                min_speed
            } else {
                DEFAULT_MIN_SPEED
            },
            max_speed: if max_speed != 0.0 {
                max_speed
            } else {
                DEFAULT_MAX_SPEED
            },
            radiuses: Radiuses { min: 0.0, max: 0.0 },
            segment_length: (4.0 / 3.0) * (PI / ((2 * n) as f64)).tan(),
            min_scale,
            segment_angle,
            angle_diff: ((segment_angle as f64) * 0.05) as f32,
            segments: vec![Segment::new(); n],
            scale: 0.0,
        }
    }

    fn set_radiuses(&mut self, radiuses: Radiuses) {
        self.radiuses = radiuses;
    }

    fn generate_blob(&mut self, rng: &mut Rng) {
        for i in 0..self.segments.len() {
            self.generate_single_values(i, rng);
            self.generate_two_values(i, rng);
            self.generate_two_values(i, rng);
        }
    }

    fn generate_single_values(&mut self, i: usize, rng: &mut Rng) {
        let s = &mut self.segments[i];
        s.progress = 0.0;
        s.speed = (MIN_SEGMENT_SPEED + SEGMENT_SPEED_DIFF * rng.random_additional().abs()) as f32;
    }

    fn generate_two_values(&mut self, i: usize, rng: &mut Rng) {
        let rad_diff = self.radiuses.max - self.radiuses.min;
        let angle = (self.segment_angle * (i as f32)) as f64
            + rng.random_additional() * (self.angle_diff as f64);
        let radius = (self.radiuses.min as f64)
            + rng.random_additional().abs() * (rad_diff as f64);
        let s = &mut self.segments[i];
        s.angle.set_next(angle as f32);
        s.radius.set_next(radius as f32);
    }

    fn update(&mut self, level: f32, speed_scale: f32, rate: f64, rng: &mut Rng) {
        self.scale = level as f64;
        for i in 0..self.segments.len() {
            let step = ((self.min_speed + level * self.max_speed * speed_scale)
                * self.segments[i].speed) as f64
                * rate;
            self.segments[i].progress = (self.segments[i].progress as f64 + step) as f32;
            if self.segments[i].progress >= 1.0 {
                self.generate_single_values(i, rng);
                self.generate_two_values(i, rng);
            }
        }
    }

    fn point(&self, index: usize) -> (f64, f64) {
        let s = &self.segments[index];
        let p = s.progress as f64;
        let radius = (s.radius.current as f64) * (1.0 - p) + (s.radius.next as f64) * p;
        let angle = (s.angle.current as f64) * (1.0 - p) + (s.angle.next as f64) * p;
        (radius, angle)
    }

    fn scale(&self) -> f64 {
        let min_scale = self.min_scale as f64;
        min_scale + (1.0 - min_scale) * self.scale
    }

    fn outline(&self, outer_scale: f32, alpha: f32) -> Option<Outline> {
        if !outer_scale.is_finite() || outer_scale <= 0.0 {
            return None;
        }
        let scaled = self.scale() * (outer_scale as f64);
        if scaled == 0.0 || !scaled.is_finite() {
            return None;
        }

        let n = self.segments.len();
        let mut start = [0.0f32; 2];
        let mut curves = Vec::with_capacity(n);

        for i in 0..n {
            let (r1, angle1) = self.point(i);
            let next = if i + 1 < n { i + 1 } else { 0 };
            let (r2, angle2) = self.point(next);

            let min_r = r1.min(r2);
            let max_r = r1.max(r2);
            let l = self.segment_length * (min_r + (max_r - min_r) / 2.0);

            let (s1, c1) = angle1.to_radians().sin_cos();
            let (s2, c2) = angle2.to_radians().sin_cos();

            let point_start1 = rotate_scaled(0.0, -r1, s1, c1, scaled);
            let point_start2 = rotate_scaled(l, -r1, s1, c1, scaled);
            let point_end1 = rotate_scaled(0.0, -r2, s2, c2, scaled);
            let point_end2 = rotate_scaled(-l, -r2, s2, c2, scaled);

            if i == 0 {
                start = point_start1;
            }
            curves.push([point_start2, point_end2, point_end1]);
        }

        Some(Outline {
            start,
            curves,
            alpha,
        })
    }
}

fn rotate_scaled(x: f64, y: f64, sin_a: f64, cos_a: f64, scaled: f64) -> [f32; 2] {
    [
        ((x * cos_a - y * sin_a) * scaled) as f32,
        ((x * sin_a + y * cos_a) * scaled) as f32,
    ]
}

pub(super) struct Blobs {
    datas: Vec<BlobData>,
    blobs: Vec<RadialBlob>,
    level_value: ContinuousValue,
    rng: Rng,
}

impl Blobs {
    pub(super) fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let datas = BLOB_DATAS.to_vec();
        let mut blobs = Vec::with_capacity(datas.len());
        for data in &datas {
            let mut blob = RadialBlob::new(
                data.segments_count,
                data.min_scale,
                data.min_speed,
                data.max_speed,
            );
            blob.set_radiuses(Radiuses {
                min: data.min_radius,
                max: data.max_radius,
            });
            blob.generate_blob(&mut rng);
            blobs.push(blob);
        }
        Self {
            datas,
            blobs,
            level_value: ContinuousValue::new(LEVEL_DURATION),
            rng,
        }
    }

    /// `VoiceRecordButton::requestPaintLevel`, the level is 0..=32768.
    pub(super) fn set_level(&mut self, level: f32) {
        if level.is_nan() {
            return;
        }
        let clamped = (level as f64).clamp(0.0, MAX_LEVEL);
        let to = clamped / MAX_LEVEL;
        self.level_value.start(to);
    }

    /// Moves by `dt` milliseconds, `updateLevel`.
    pub(super) fn step(&mut self, dt: u64) {
        let limited_dt = if dt > MAX_DT { RATE_LIMIT } else { dt };
        self.level_value.update(limited_dt);

        let level = self.level_value.current() as f32;
        let rate = (limited_dt as f64) / RATE_LIMIT_F;
        for i in 0..self.blobs.len() {
            self.blobs[i].update(level, self.datas[i].speed_scale, rate, &mut self.rng);
        }
    }

    /// 0..=1, for the radius of the main circle
    pub(super) fn level(&self) -> f32 {
        self.level_value.current() as f32
    }

    /// What to draw, sizes for 100% of the interface scale. `scale` is `outerScale` of the button, 0..=1.
    pub(super) fn outlines(&self, scale: f32) -> Vec<Outline> {
        let mut result = Vec::with_capacity(self.blobs.len());
        for i in 0..self.blobs.len() {
            if let Some(outline) = self.blobs[i].outline(scale, self.datas[i].alpha) {
                result.push(outline);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_finite_point(p: [f32; 2]) -> bool {
        p[0].is_finite() && p[1].is_finite()
    }

    fn dist(p: [f32; 2]) -> f64 {
        (p[0] as f64).hypot(p[1] as f64)
    }

    #[test]
    fn same_seed_gives_same_outlines() {
        let mut a = Blobs::new(42);
        let mut b = Blobs::new(42);
        let mut c = Blobs::new(43);

        a.set_level(1200.0);
        b.set_level(1200.0);
        c.set_level(1200.0);

        for _ in 0..100 {
            a.step(16);
            b.step(16);
            c.step(16);
        }

        assert_eq!(a.outlines(1.0), b.outlines(1.0));
        assert_ne!(a.outlines(1.0), c.outlines(1.0));
    }

    #[test]
    fn finite_after_one_hour_and_edge_inputs() {
        let mut blobs = Blobs::new(0);
        let levels = [0.0, 900.0, 1800.0, 32768.0, f32::NAN, f32::INFINITY, -10.0];
        let steps = 3_600_000 / 16;

        for i in 0..steps {
            if i % 1000 == 0 {
                blobs.set_level(levels[(i / 1000) % levels.len()]);
            }
            blobs.step(16);
        }

        blobs.step(u64::MAX);
        blobs.step(0);

        let level = blobs.level();
        assert!(level.is_finite());
        assert!((0.0..=1.0).contains(&level));

        assert!(blobs.outlines(0.0).is_empty());
        assert!(blobs.outlines(-1.0).is_empty());
        assert!(blobs.outlines(f32::NAN).is_empty());
        assert!(blobs.outlines(f32::INFINITY).is_empty());

        let outlines = blobs.outlines(1.0);
        assert_eq!(outlines.len(), 2);
        for outline in outlines {
            assert!(outline.alpha.is_finite());
            assert!(is_finite_point(outline.start));
            for curve in outline.curves {
                for point in curve {
                    assert!(is_finite_point(point));
                }
            }
        }
    }

    #[test]
    fn points_stay_inside_max_radius_with_reserve() {
        let max_r = MINOR_BLOB_MAX_RADIUS.max(MAJOR_BLOB_MAX_RADIUS) as f64;
        let control_limit = max_r * 1.05;
        let endpoint_limit = max_r + 1e-3;

        let mut blobs = Blobs::new(123456789);
        blobs.set_level(32768.0);

        for _ in 0..500 {
            blobs.step(16);
            let outlines = blobs.outlines(1.0);
            assert_eq!(outlines.len(), 2);
            assert_eq!(outlines[0].curves.len(), RECORD_MINOR_SEGMENTS);
            assert_eq!(outlines[1].curves.len(), RECORD_MAJOR_SEGMENTS);

            for outline in &outlines {
                assert!(dist(outline.start) <= endpoint_limit);
                for curve in &outline.curves {
                    assert!(dist(curve[0]) <= control_limit);
                    assert!(dist(curve[1]) <= control_limit);
                    assert!(dist(curve[2]) <= endpoint_limit);
                }
                let last_end = outline.curves[outline.curves.len() - 1][2];
                let close_dx = (last_end[0] - outline.start[0]).abs();
                let close_dy = (last_end[1] - outline.start[1]).abs();
                assert!(close_dx < 1e-4 && close_dy < 1e-4);
            }
        }
    }

    #[test]
    fn level_goes_to_target_and_back_to_zero() {
        let mut blobs = Blobs::new(7);
        assert_eq!(blobs.level(), 0.0);

        blobs.set_level(900.0);
        blobs.step(16);
        assert!(blobs.level() > 0.0 && blobs.level() < 0.5);
        for _ in 0..30 {
            blobs.step(16);
        }
        assert!((blobs.level() - 0.5).abs() < 1e-6);

        blobs.set_level(32768.0);
        for _ in 0..30 {
            blobs.step(16);
        }
        assert!((blobs.level() - 1.0).abs() < 1e-6);

        blobs.set_level(0.0);
        blobs.step(1000);
        assert!(blobs.level() > 0.0 && blobs.level() < 1.0);
        for _ in 0..30 {
            blobs.step(16);
        }
        assert!(blobs.level().abs() < 1e-6);
    }
}

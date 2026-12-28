//! Covered media that can be seen once, by `ttl_media.cpp`, `media_common.cpp` and `photo.cpp`.

use super::original::*;
use super::*;
use komaru_desktop::telegram::Once;
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::time::Instant;

const ARC_QUARTER_LENGTH: i32 = 90 * 16;
const ARC_FULL_LENGTH: i32 = 360 * 16;
const MAX_PARTICLES: usize = 40;
/// `kMaxDelta`.
const MAX_DELTA: u64 = 20;
const MAX_PER_FRAME: usize = 3;
const PARTICLE_MIN_LIFE: f64 = 400.;
const PARTICLE_LIFE_SPAN: f64 = 100.;
const PARTICLE_MIN_SPEED: f64 = 20.;
const PARTICLE_SPEED_SPAN: f64 = 4.;
const PARTICLE_SPREAD_DEG: f64 = 70.;
const PARTICLE_RADIUS: f32 = 1.66 / 2.;
const STALE_MS: u64 = 1000;

thread_local! {
    static START: Instant = Instant::now();
    static PARTICLES: RefCell<ParticleStates> = RefCell::default();
    static SWEEPING: Cell<bool> = const { Cell::new(false) };
}

/// Everything over the covered picture: the round place in the middle, the fire, the badge "1" or the ring, the label with seconds in the corner. It fills its parent, `id` keeps particles of different messages apart.
pub(super) fn cover(id: i64, once: Once, english: bool) -> Div {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
    let inner_size = st::msgFileLayout.thumbSize;
    let fire_margin = (inner_size / 4.).floor();
    let fire_size = (inner_size - 2. * fire_margin).max(0.);

    let mut center = div()
        .relative()
        .flex_shrink_0()
        .size(px(inner_size))
        .rounded_full()
        .bg(color(st::msgDateImgBg))
        .flex()
        .items_center()
        .justify_center()
        .child(fire_icon(fire_size));

    if once.seconds == 0 {
        let (icon_w, icon_h) = icon_size(st::historyVideoMessageTtlIcon);
        let (x, y, w, h) = single_view_badge_rect(inner_size, icon_w, icon_h);
        center = center.child(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .rounded_full()
                .bg(color(st::msgDateImgBg))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(st::historyVideoMessageTtlIcon)),
        );
    }

    let mut root = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(center);

    if is_counting_down(once, now) {
        let length = arc_length(once, now);
        root = root.child(countdown_canvas(id, inner_size, length));
    } else {
        PARTICLES.with_borrow_mut(|states| states.remove(id));
    }

    if let Some(text) = label_text(once, now, english) {
        root = root.child(
            div()
                .absolute()
                .left(px(st::msgDateImgDelta))
                .top(px(st::msgDateImgDelta))
                .px(px(st::msgDateImgPadding.x))
                .py(px(st::msgDateImgPadding.y))
                .rounded_full()
                .bg(color(st::msgDateImgBg))
                .text_color(color(st::msgDateImgFg))
                .child(line(st::normalFont).child(text)),
        );
    }

    root
}

fn elapsed_ms() -> u64 {
    START.with(|start| start.elapsed().as_millis() as u64)
}

fn sweep(cx: &mut gpui::App) {
    if !SWEEPING.replace(true) {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(STALE_MS))
                    .await;
                if cx.update(|_| ()).is_err() {
                    SWEEPING.set(false);
                    break;
                }
                let seen = elapsed_ms();
                let empty = PARTICLES.with_borrow_mut(|states| {
                    states.prune(seen);
                    states.is_empty()
                });
                if empty {
                    SWEEPING.set(false);
                    break;
                }
            }
        })
        .detach();
    }
}

fn countdown_canvas(id: i64, inner_size: f32, length: i32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if !bounds.intersects(&window.content_mask().bounds) {
                return;
            }
            let still = widgets::still();
            let line_width = st::msgFileRadialLine;
            let radius = f64::from(inner_size / 2. - line_width);
            let fg = color(st::historyFileThumbRadialFg);
            let center = bounds.center();

            if length > 0 {
                match arc_shape(radius, f64::from(line_width), length) {
                    ArcShape::Empty => {}
                    ArcShape::FullRing => paint_ring(radius as f32, line_width, center, fg, window),
                    ArcShape::Polygon(points) => paint_polygon(&points, center, fg, window),
                }
            }

            if still {
                PARTICLES.with_borrow_mut(|states| states.remove(id));
                return;
            }

            if length > 0 && radius > 0. {
                let (pos, dir) = tip(radius, length);
                let tick = elapsed_ms();
                let dots = PARTICLES.with_borrow_mut(|states| states.step(id, tick, pos, dir));
                for dot in dots {
                    paint_dot(dot, center, fg, window);
                }
                sweep(cx);
            } else {
                PARTICLES.with_borrow_mut(|states| states.remove(id));
            }
            widgets::again();
        },
    )
    .absolute()
    .inset_0()
}

fn fire_icon(size: f32) -> impl IntoElement {
    gpui::svg()
        .path("ttl/video_message_icon")
        .size(px(size))
        .flex_shrink_0()
        .text_color(color(st::msgDateImgFg))
}

fn paint_polygon(
    points: &[[f32; 2]],
    origin: gpui::Point<gpui::Pixels>,
    fg: gpui::Rgba,
    window: &mut Window,
) {
    let Some((&first, rest)) = points.split_first() else {
        return;
    };
    let mut path = gpui::PathBuilder::fill();
    path.move_to(origin + gpui::point(px(first[0]), px(first[1])));
    for &[x, y] in rest {
        path.line_to(origin + gpui::point(px(x), px(y)));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, fg);
    }
}

fn paint_ring(
    radius: f32,
    line_width: f32,
    center: gpui::Point<gpui::Pixels>,
    fg: gpui::Rgba,
    window: &mut Window,
) {
    const STEPS: usize = 64;
    let r = px(radius);
    let mut path = gpui::PathBuilder::stroke(px(line_width));
    for i in 0..STEPS {
        let angle = (i as f32 / STEPS as f32) * std::f32::consts::TAU;
        let to = center + gpui::point(r * angle.cos(), r * -angle.sin());
        if i == 0 {
            path.move_to(to);
        } else {
            path.line_to(to);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, fg);
    }
}

fn paint_dot(
    dot: Dot,
    center: gpui::Point<gpui::Pixels>,
    mut fg: gpui::Rgba,
    window: &mut Window,
) {
    const STEPS: usize = 12;
    fg.a *= dot.alpha;
    if fg.a <= 0. || dot.radius <= 0. {
        return;
    }
    let at = center + gpui::point(px(dot.x), px(dot.y));
    let r = px(dot.radius);
    let mut path = gpui::PathBuilder::fill();
    for i in 0..STEPS {
        let angle = (i as f32 / STEPS as f32) * std::f32::consts::TAU;
        let to = at + gpui::point(r * angle.cos(), r * -angle.sin());
        if i == 0 {
            path.move_to(to);
        } else {
            path.line_to(to);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, fg);
    }
}

fn is_counting_down(once: Once, now: i64) -> bool {
    once.until.is_some_and(|until| until.saturating_sub(now) > 0)
}

fn remaining_part(once: Once, now: i64) -> f64 {
    let Some(until) = once.until else {
        return 0.;
    };
    let left = until.saturating_sub(now);
    if left <= 0 {
        return 0.;
    }
    let total = i64::from(once.seconds.max(1)) * 1000;
    (left as f64 / total as f64).clamp(0., 1.)
}

fn arc_length(once: Once, now: i64) -> i32 {
    let part = remaining_part(once, now);
    if part <= 0. {
        return 0;
    }
    (part * f64::from(ARC_FULL_LENGTH)).round() as i32
}

fn tip(radius: f64, length: i32) -> ([f64; 2], [f64; 2]) {
    let angle = (f64::from(ARC_QUARTER_LENGTH + length) / 16.).to_radians();
    let (sina, cosa) = angle.sin_cos();
    ([radius * cosa, -radius * sina], [-sina, -cosa])
}

fn label_text(once: Once, now: i64, english: bool) -> Option<String> {
    if once.seconds <= 0 {
        return None;
    }
    let seconds = match once.until {
        Some(until) => {
            let left = until.saturating_sub(now);
            if left <= 0 {
                return None;
            }
            (left - 1) / 1000 + 1
        }
        None => i64::from(once.seconds),
    };
    let unit = if english { 's' } else { 'с' };
    Some(format!("{seconds}{unit}"))
}

fn single_view_badge_rect(inner_size: f32, icon_w: f32, icon_h: f32) -> (f32, f32, f32, f32) {
    let x = inner_size - (icon_w * 3. / 4.).floor();
    let y = inner_size - (icon_h * 3. / 4.).floor();
    (x, y, icon_w, icon_h)
}

#[derive(Debug, PartialEq)]
enum ArcShape {
    Empty,
    FullRing,
    Polygon(Vec<[f32; 2]>),
}

fn arc_shape(radius: f64, line_width: f64, length: i32) -> ArcShape {
    if length <= 0 || !radius.is_finite() || !line_width.is_finite() || radius <= 0. || line_width <= 0. {
        return ArcShape::Empty;
    }
    let half = (line_width / 2.).min(radius);
    let span = (f64::from(length.min(ARC_FULL_LENGTH)) / f64::from(ARC_FULL_LENGTH)) * TAU;
    let cap_gap = 2. * (half / radius).clamp(0., 1.).asin();
    if span >= TAU - cap_gap {
        return ArcShape::FullRing;
    }
    let start = FRAC_PI_2;
    let end = start + span;
    let r_out = radius + half;
    let r_in = radius - half;
    let arc_steps = (span / TAU * 64.).ceil().max(2.) as usize;
    const CAP_STEPS: usize = 8;
    let mut pts = Vec::with_capacity((arc_steps + 1) * 2 + (CAP_STEPS - 1) * 2);

    for i in 0..=arc_steps {
        let a = start + span * (i as f64 / arc_steps as f64);
        let (s, c) = a.sin_cos();
        pts.push([(r_out * c) as f32, (-r_out * s) as f32]);
    }
    let (se, ce) = end.sin_cos();
    let (ex, ey) = (radius * ce, -radius * se);
    for k in 1..CAP_STEPS {
        let a = end + PI * (k as f64 / CAP_STEPS as f64);
        let (s, c) = a.sin_cos();
        pts.push([(ex + half * c) as f32, (ey - half * s) as f32]);
    }
    for i in (0..=arc_steps).rev() {
        let a = start + span * (i as f64 / arc_steps as f64);
        let (s, c) = a.sin_cos();
        pts.push([(r_in * c) as f32, (-r_in * s) as f32]);
    }
    let (ss, cs) = start.sin_cos();
    let (sx, sy) = (radius * cs, -radius * ss);
    for k in 1..CAP_STEPS {
        let a = start + PI + PI * (k as f64 / CAP_STEPS as f64);
        let (s, c) = a.sin_cos();
        pts.push([(sx + half * c) as f32, (sy - half * s) as f32]);
    }
    ArcShape::Polygon(pts)
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed })
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    fn unit(&mut self) -> f64 {
        f64::from(self.next_u32()) / f64::from(u32::MAX)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Dot {
    x: f32,
    y: f32,
    radius: f32,
    alpha: f32,
}

#[derive(Clone, Copy)]
struct Particle {
    x: f64,
    y: f64,
    vx: f64,
    vy: f64,
    velocity: f64,
    life_time: f64,
    current_time: f64,
    alpha: f64,
}

struct TimerParticles {
    particles: Vec<Particle>,
    rng: Rng,
    last_update: Option<u64>,
}

impl TimerParticles {
    fn new(seed: u64) -> Self {
        Self {
            particles: Vec::with_capacity(MAX_PARTICLES),
            rng: Rng::new(seed),
            last_update: None,
        }
    }

    fn step(&mut self, now: u64, pos: [f64; 2], dir: [f64; 2]) {
        if !(pos[0].is_finite() && pos[1].is_finite() && dir[0].is_finite() && dir[1].is_finite()) {
            return;
        }
        let dt = match self.last_update {
            None => 0,
            Some(prev) if now <= prev => return,
            Some(prev) => (now - prev).min(MAX_DELTA),
        };
        self.last_update = Some(now);
        let free = MAX_PARTICLES - self.particles.len();
        for _ in 0..(free / 12).clamp(1, MAX_PER_FRAME).min(free) {
            self.emit(pos, dir);
        }
        let dt = dt as f64;
        self.particles.retain_mut(|p| {
            if p.current_time >= p.life_time {
                return false;
            }
            let left = 1. - p.current_time / p.life_time;
            p.alpha = left * left;
            p.x += p.vx * p.velocity * dt / 200.;
            p.y += p.vy * p.velocity * dt / 200.;
            p.current_time += dt;
            true
        });
    }

    fn emit(&mut self, pos: [f64; 2], dir: [f64; 2]) {
        let len = dir[0].hypot(dir[1]);
        let (dx, dy) = if len > 0. && len.is_finite() {
            (dir[0] / len, dir[1] / len)
        } else {
            (0., -1.)
        };
        let deg = (self.rng.unit() * 2. - 1.) * PARTICLE_SPREAD_DEG;
        let (sin_a, cos_a) = deg.to_radians().sin_cos();
        let vx = dx * cos_a - dy * sin_a;
        let vy = dx * sin_a + dy * cos_a;
        let velocity = PARTICLE_MIN_SPEED + self.rng.unit() * PARTICLE_SPEED_SPAN;
        let life_time = PARTICLE_MIN_LIFE + self.rng.unit() * PARTICLE_LIFE_SPAN;
        self.particles.push(Particle {
            x: pos[0],
            y: pos[1],
            vx,
            vy,
            velocity,
            life_time,
            current_time: 0.,
            alpha: 1.,
        });
    }

    fn dots(&self) -> impl Iterator<Item = Dot> + '_ {
        self.particles.iter().map(|p| Dot {
            x: p.x as f32,
            y: p.y as f32,
            radius: PARTICLE_RADIUS,
            alpha: p.alpha as f32,
        })
    }
}

struct Entry {
    particles: TimerParticles,
    seen: u64,
}

#[derive(Default)]
struct ParticleStates(HashMap<i64, Entry>);

impl ParticleStates {
    fn step(&mut self, id: i64, now: u64, pos: [f64; 2], dir: [f64; 2]) -> Vec<Dot> {
        self.prune(now);
        let entry = self.0.entry(id).or_insert_with(|| Entry {
            particles: TimerParticles::new(id as u64),
            seen: now,
        });
        entry.seen = now;
        entry.particles.step(now, pos, dir);
        entry.particles.dots().collect()
    }

    fn remove(&mut self, id: i64) {
        self.0.remove(&id);
    }

    fn prune(&mut self, now: u64) {
        self.0.retain(|_, entry| now.saturating_sub(entry.seen) < STALE_MS);
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_part_and_arc_edge_cases() {
        let idle = Once { seconds: 10, until: None };
        assert!(!is_counting_down(idle, 1000));
        assert_eq!(remaining_part(idle, 1000), 0.);
        assert_eq!(arc_length(idle, 1000), 0);

        let past = Once { seconds: 10, until: Some(500) };
        assert!(!is_counting_down(past, 1000));
        assert_eq!(remaining_part(past, 1000), 0.);
        assert_eq!(arc_length(past, 1000), 0);

        let exact = Once { seconds: 10, until: Some(1000) };
        assert!(!is_counting_down(exact, 1000));
        assert_eq!(remaining_part(exact, 1000), 0.);

        let half = Once { seconds: 10, until: Some(15_000) };
        assert!(is_counting_down(half, 10_000));
        assert!((remaining_part(half, 10_000) - 0.5).abs() < 1e-12);
        assert_eq!(arc_length(half, 10_000), ARC_FULL_LENGTH / 2);

        let clamped = Once { seconds: 5, until: Some(100_000) };
        assert_eq!(remaining_part(clamped, 10_000), 1.);
        assert_eq!(arc_length(clamped, 10_000), ARC_FULL_LENGTH);

        let zero_ttl = Once { seconds: 0, until: Some(1500) };
        assert!((remaining_part(zero_ttl, 1000) - 0.5).abs() < 1e-12);

        let neg_ttl = Once { seconds: -30, until: Some(1250) };
        assert!((remaining_part(neg_ttl, 1000) - 0.25).abs() < 1e-12);

        let min_ttl = Once { seconds: i32::MIN, until: Some(1500) };
        assert!((remaining_part(min_ttl, 1000) - 0.5).abs() < 1e-12);

        let huge_future = Once { seconds: i32::MAX, until: Some(i64::MAX) };
        assert!(is_counting_down(huge_future, i64::MIN));
        assert_eq!(remaining_part(huge_future, i64::MIN), 1.);
        assert_eq!(arc_length(huge_future, i64::MIN), ARC_FULL_LENGTH);

        let huge_past = Once { seconds: 10, until: Some(i64::MIN) };
        assert!(!is_counting_down(huge_past, i64::MAX));
        assert_eq!(remaining_part(huge_past, i64::MAX), 0.);
        assert_eq!(arc_length(huge_past, i64::MAX), 0);
    }

    #[test]
    fn tip_angles_match_original() {
        let check = |len: i32, p: [f64; 2], d: [f64; 2]| {
            let (pos, dir) = tip(18., len);
            assert!((pos[0] - p[0]).abs() < 1e-9 && (pos[1] - p[1]).abs() < 1e-9);
            assert!((dir[0] - d[0]).abs() < 1e-9 && (dir[1] - d[1]).abs() < 1e-9);
        };
        check(0, [0., -18.], [-1., 0.]);
        check(ARC_QUARTER_LENGTH, [-18., 0.], [0., 1.]);
        check(ARC_QUARTER_LENGTH * 2, [0., 18.], [1., 0.]);
        check(ARC_QUARTER_LENGTH * 3, [18., 0.], [0., -1.]);
        check(ARC_FULL_LENGTH, [0., -18.], [-1., 0.]);
    }

    #[test]
    fn label_text_edge_cases() {
        assert_eq!(label_text(Once { seconds: 0, until: None }, 0, true), None);
        assert_eq!(label_text(Once { seconds: 0, until: Some(5000) }, 0, true), None);
        assert_eq!(label_text(Once { seconds: -5, until: None }, 0, true), None);
        assert_eq!(label_text(Once { seconds: -5, until: Some(5000) }, 0, false), None);
        assert_eq!(label_text(Once { seconds: i32::MIN, until: Some(i64::MAX) }, 0, true), None);

        assert_eq!(label_text(Once { seconds: 30, until: None }, 0, true).as_deref(), Some("30s"));
        assert_eq!(label_text(Once { seconds: 30, until: None }, 0, false).as_deref(), Some("30с"));

        let active = Once { seconds: 30, until: Some(10_000) };
        assert_eq!(label_text(active, 10_000, true), None);
        assert_eq!(label_text(active, 15_000, true), None);
        assert_eq!(label_text(active, 9_999, true).as_deref(), Some("1s"));
        assert_eq!(label_text(active, 9_000, true).as_deref(), Some("1s"));
        assert_eq!(label_text(active, 8_999, false).as_deref(), Some("2с"));

        let huge = Once { seconds: i32::MAX, until: Some(i64::MAX) };
        assert!(label_text(huge, i64::MIN, true).is_some());
        assert_eq!(label_text(Once { seconds: 10, until: Some(i64::MIN) }, i64::MAX, true), None);
    }

    #[test]
    fn particles_deterministic_capped_and_finite() {
        let mut a = TimerParticles::new(42);
        let mut b = TimerParticles::new(42);
        let mut c = TimerParticles::new(0);
        let mut d = TimerParticles::new(1);

        for i in 0..200u64 {
            let t = i * 16;
            let (pos, dir) = tip(18., ARC_FULL_LENGTH - (i as i32 * 20).min(ARC_FULL_LENGTH));
            a.step(t, pos, dir);
            b.step(t, pos, dir);
            c.step(t, pos, dir);
            d.step(t, pos, dir);

            let da: Vec<_> = a.dots().collect();
            let db: Vec<_> = b.dots().collect();
            assert_eq!(da, db);
            assert!(da.len() <= MAX_PARTICLES);
            for dot in da {
                assert!(dot.x.is_finite() && dot.y.is_finite());
                assert!(dot.radius > 0. && dot.radius.is_finite());
                assert!(dot.alpha > 0. && dot.alpha <= 1.);
                assert!(dot.x.hypot(dot.y) < 90.);
            }
        }
        assert_ne!(c.dots().collect::<Vec<_>>(), d.dots().collect::<Vec<_>>());

        // Fast emission still respects MAX_PARTICLES and ignores non-increasing time.
        let mut fast = TimerParticles::new(7);
        for t in 1..=2000u64 {
            fast.step(t, [0., -18.], [-1., 0.]);
            assert!(fast.dots().count() <= MAX_PARTICLES);
        }
        let before: Vec<_> = fast.dots().collect();
        fast.step(2000, [0., -18.], [-1., 0.]);
        fast.step(100, [0., -18.], [-1., 0.]);
        assert_eq!(fast.dots().collect::<Vec<_>>(), before);

        // Very large time jump, zero direction, and non-finite inputs never panic.
        fast.step(u64::MAX, [18., 0.], [0., 0.]);
        assert!(fast.dots().count() <= MAX_PARTICLES);
        fast.step(u64::MAX, [f64::NAN, 0.], [f64::INFINITY, -1.]);
        for dot in fast.dots() {
            assert!(dot.x.is_finite() && dot.y.is_finite() && dot.alpha.is_finite());
        }
    }

    #[test]
    fn particle_states_keep_messages_apart_and_prune_stale() {
        let mut states = ParticleStates::default();
        let a = states.step(10, 100, [0., -18.], [-1., 0.]);
        let b = states.step(20, 100, [0., 18.], [1., 0.]);
        assert_eq!(a.len(), MAX_PER_FRAME);
        assert_eq!(b.len(), MAX_PER_FRAME);
        assert_ne!(a, b);

        // Message 10 is no longer drawn; message 20 keeps ticking.
        let _ = states.step(20, 100 + STALE_MS, [0., 18.], [1., 0.]);
        assert!(!states.0.contains_key(&10));
        assert!(states.0.contains_key(&20));

        states.remove(20);
        assert!(states.is_empty());

        let _ = states.step(30, 500, [0., -18.], [-1., 0.]);
        states.prune(u64::MAX);
        assert!(states.is_empty());
    }

    #[test]
    fn geometry_helpers_never_panic() {
        assert_eq!(arc_shape(18., 2., 0), ArcShape::Empty);
        assert_eq!(arc_shape(0., 2., 1000), ArcShape::Empty);
        assert_eq!(arc_shape(18., 0., 1000), ArcShape::Empty);
        assert_eq!(arc_shape(f64::NAN, 2., 1000), ArcShape::Empty);
        assert_eq!(arc_shape(18., 2., ARC_FULL_LENGTH), ArcShape::FullRing);
        assert_eq!(arc_shape(18., 2., ARC_FULL_LENGTH - 10), ArcShape::FullRing);

        for len in [1, 1440, 2880, 4320] {
            match arc_shape(18., 2., len) {
                ArcShape::Polygon(pts) => {
                    assert!(pts.len() >= 16);
                    for [x, y] in pts {
                        assert!(x.is_finite() && y.is_finite());
                        assert!(x.hypot(y) <= 19.01);
                    }
                }
                other => panic!("expected polygon for len {len}, got {other:?}"),
            }
        }

        assert_eq!(single_view_badge_rect(44., 16., 16.), (32., 32., 16., 16.));
    }
}

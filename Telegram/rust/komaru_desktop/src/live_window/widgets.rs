//! Motion of the original: waves under a pressed button, panels that open.

use super::original::*;
use super::*;
use gpui::{Bounds, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, RenderImage, canvas};
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

thread_local! {
    static WAVES: RefCell<HashMap<u64, Vec<Wave>>> = RefCell::default();
    /// Panels that are opening: when they were shown at first and how large they are.
    static PANELS: RefCell<HashMap<&'static str, Panel>> = RefCell::default();
    static STILL: Cell<bool> = const { Cell::new(false) };
    static FRAME: Cell<u64> = const { Cell::new(0) };
    static BURIED: RefCell<Vec<(u64, Arc<RenderImage>)>> = const { RefCell::new(Vec::new()) };
    /// Times of frames while they are measured.
    pub(super) static TIMES: RefCell<Option<Vec<Instant>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
struct Panel {
    since: Option<Instant>,
    size: (f32, f32),
    /// The last frame it was seen in.
    seen: u64,
}

/// By `kAnimationTick` of `animations.cpp`, the same for every screen.
const TICK: Duration = Duration::from_millis(1000 / st::universalDuration as u64);

/// Whether the next frame is wanted.
static WANTED: (std::sync::Mutex<bool>, std::sync::Condvar) =
    (std::sync::Mutex::new(false), std::sync::Condvar::new());

/// Draws the window once more at the next tick, for everything that moves.
pub(super) fn again() {
    *WANTED.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WANTED.1.notify_all();
}

/// Counts the ticks, usual timers are too rough for it.
pub(super) fn start_ticks(cx: &mut Context<LiveWindow>) {
    let (tx, ticks) = async_channel::bounded::<()>(1);
    let started = std::thread::Builder::new().name("ticks".into()).spawn(move || {
        let mut last = Instant::now();
        loop {
            {
                let mut wanted = WANTED.0.lock().unwrap_or_else(|e| e.into_inner());
                while !*wanted {
                    let wait = WANTED.1.wait_timeout(wanted, Duration::from_secs(1));
                    wanted = wait.unwrap_or_else(|e| e.into_inner()).0;
                    if tx.is_closed() {
                        return;
                    }
                }
            }
            std::thread::sleep((last + TICK).saturating_duration_since(Instant::now()));
            // Everything asked for until now is drawn by this one.
            *WANTED.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            last = Instant::now();
            if tx.send_blocking(()).is_err() {
                return;
            }
        }
    });
    if started.is_err() {
        return;
    }
    cx.spawn(async move |view, cx| {
        while ticks.recv().await.is_ok() {
            if view.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Forgets an image. The window can show its last picture once more, so the image
/// is kept until there is a newer one.
pub(super) fn bury(image: Arc<RenderImage>) {
    BURIED.with_borrow_mut(|buried| buried.push((FRAME.get(), image)));
    again();
}

/// Called for every frame, `still` turns the motion off.
pub(super) fn next_frame(still: bool, cx: &mut gpui::App) {
    let now = FRAME.get();
    let old = BURIED.with_borrow_mut(|buried| {
        let count = buried.partition_point(|(frame, _)| frame + 1 < now);
        buried.drain(..count).collect::<Vec<_>>()
    });
    old.into_iter().for_each(|(_, image)| cx.drop_image(image, None));
    STILL.set(still);
    let now = FRAME.get() + 1;
    FRAME.set(now);
    TIMES.with_borrow_mut(|times| {
        if let Some(times) = times {
            times.push(Instant::now());
            again();
        }
    });
    // A closed panel opens from the start.
    PANELS.with_borrow_mut(|panels| panels.retain(|_, panel| panel.seen + 1 >= now));
}

struct Wave {
    origin: (f32, f32),
    start: Instant,
    hiding: Option<Instant>,
    noise: Vec<u8>,
    drawn: Option<Arc<RenderImage>>,
    full: bool,
}

fn random(count: usize) -> Vec<u8> {
    let mut hasher = DefaultHasher::new();
    std::time::SystemTime::now().hash(&mut hasher);
    let mut state = hasher.finish() | 1;
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

/// How much of a corner covers a pixel, for a smooth edge.
pub(super) fn corner_cover(x: f32, y: f32, width: f32, height: f32, radius: f32) -> f32 {
    if radius <= 0. {
        return 1.;
    }
    let near = |at: f32, full: f32| (radius - at).max(at - (full - radius)).max(0.);
    let (dx, dy) = (near(x, width), near(y, height));
    if dx == 0. || dy == 0. { 1. } else { (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) }
}

/// One frame of a wave, by `RippleAnimation::Ripple::paint`. Sizes are in real pixels.
fn wave_picture(
    (width, height): (u32, u32),
    origin: (f32, f32),
    radius: f32,
    rounding: f32,
    scale: f32,
    color: gpui::Rgba,
    noise: &[u8],
) -> image::RgbaImage {
    let edge = 56. * scale;
    let inner = (1. - edge / radius.max(1.)).max(0.);
    let ring_full = (inner - 16. * scale / radius.max(1.)).max(0.01);
    let ring_start = (inner - 24. * scale / radius.max(1.)).max(0.);
    let block = (2. * scale).round().max(1.) as u32;
    let columns = width.div_ceil(block);
    let base = [color.b, color.g, color.r].map(|part| part * 255.);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let far = ((px - origin.0).powi(2) + (py - origin.1).powi(2)).sqrt() / radius.max(1.);
        if far >= 1. {
            return image::Rgba([0; 4]);
        }
        let mut alpha = if far <= inner { 1. } else { 1. - (far - inner) / (1. - inner).max(0.001) };
        alpha *= color.a * corner_cover(px, py, width as f32, height as f32, rounding);
        let mut own = base;
        let grain = noise.get((y / block * columns + x / block) as usize).copied().unwrap_or(0);
        if grain > 230 && far > ring_start {
            let shown = ((far - ring_start) / (ring_full - ring_start).max(0.001)).clamp(0., 1.);
            let light = f32::from(grain - 230) * 80. / 25. / 255. * shown;
            own = own.map(|part| part + (part + (255. - part) * 0.3 - part) * light);
        }
        image::Rgba([own[0] as u8, own[1] as u8, own[2] as u8, (alpha * 255.) as u8])
    })
}

fn quint(part: f32) -> f32 {
    1. - (1. - part.clamp(0., 1.)).powi(5)
}

pub(super) fn circ(part: f32) -> f32 {
    (1. - (part.clamp(0., 1.) - 1.).powi(2)).sqrt()
}

/// A wave from the place that is pressed. It has to be the first child of a
/// relative element, `rounding` is the radius of that element.
pub(super) fn ripple(id: impl Hash, rounding: f32, color: st::Color) -> impl IntoElement {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    let key = hasher.finish();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |bounds: Bounds<Pixels>, hitbox, window, _| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                if phase != gpui::DispatchPhase::Bubble
                    || event.button != MouseButton::Left
                    || STILL.get()
                    || !hitbox.is_hovered(window)
                {
                    return;
                }
                let place = event.position - bounds.origin;
                let count = (f32::from(bounds.size.width) + 2.) * (f32::from(bounds.size.height) + 2.) / 2.;
                WAVES.with_borrow_mut(|waves| {
                    let own = waves.entry(key).or_default();
                    if let Some(last) = own.last_mut() {
                        last.hiding.get_or_insert_with(Instant::now);
                    }
                    own.push(Wave {
                        origin: (place.x.into(), place.y.into()),
                        start: Instant::now(),
                        hiding: None,
                        noise: random((count as usize).min(200_000)),
                        drawn: None,
                        full: false,
                    });
                });
                window.refresh();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                if phase == gpui::DispatchPhase::Capture {
                    WAVES.with_borrow_mut(|waves| {
                        if let Some(last) = waves.get_mut(&key).and_then(|own| own.last_mut())
                            && last.hiding.is_none()
                        {
                            last.hiding = Some(Instant::now());
                            window.refresh();
                        }
                    });
                }
            });
            paint_waves(key, bounds, rounding, color, window);
        },
    )
    .absolute()
    .inset_0()
}

fn paint_waves(key: u64, bounds: Bounds<Pixels>, rounding: f32, color: st::Color, window: &mut Window) {
    let times = st::defaultRippleAnimation;
    let Some(mut own) = WAVES.with_borrow_mut(|waves| waves.remove(&key)) else {
        return;
    };
    let scale = window.scale_factor();
    let part = |since: Instant, time: i32| since.elapsed().as_secs_f32() * 1000. / time.max(1) as f32;
    own.retain_mut(|wave| {
        let keep = wave.hiding.is_none_or(|since| part(since, times.hideDuration) < 1.);
        if !keep && let Some(old) = wave.drawn.take() {
            bury(old);
        }
        keep
    });
    let (width, height) = (f32::from(bounds.size.width) * scale, f32::from(bounds.size.height) * scale);
    let mut moving = false;
    for wave in &mut own {
        let shown = part(wave.start, times.showDuration);
        moving |= shown < 1. || wave.hiding.is_some();
        let hidden = wave.hiding.map_or(0., |since| part(since, times.hideDuration)).clamp(0., 1.);
        if !wave.full || hidden > 0. {
            let mut fg = super::original::color(color);
            fg.a *= 1. - hidden;
            let origin = (wave.origin.0 * scale, wave.origin.1 * scale);
            let corners = [(0., 0.), (width, 0.), (width, height), (0., height)];
            let far = corners.map(|(x, y)| ((origin.0 - x).powi(2) + (origin.1 - y).powi(2)).sqrt());
            let last = far.into_iter().fold(0., f32::max) / 0.55;
            let picture = wave_picture(
                (width.round().max(1.) as u32, height.round().max(1.) as u32),
                origin,
                last * quint(shown),
                f32::from(super::original::px(rounding)) * scale,
                scale * ui_scale(),
                fg,
                &wave.noise,
            );
            let picture = Arc::new(RenderImage::new([image::Frame::new(picture)]));
            if let Some(old) = wave.drawn.replace(picture) {
                bury(old);
            }
            wave.full = shown >= 1. && wave.hiding.is_none();
        }
        if let Some(picture) = wave.drawn.clone() {
            let _ = window.paint_image(bounds, Default::default(), picture, 0, false);
        }
    }
    if moving {
        again();
    }
    if !own.is_empty() {
        WAVES.with_borrow_mut(|waves| waves.insert(key, own));
    }
}

/// Whether nothing moves.
pub(super) fn still() -> bool {
    STILL.get()
}

/// How far something has appeared since it was shown, from 0 to 1.
pub(super) fn shown(id: &'static str, time: i32, ease: fn(f32) -> f32) -> f32 {
    if STILL.get() {
        return 1.;
    }
    let now = FRAME.get();
    let since = PANELS.with_borrow_mut(|panels| {
        let own = panels.entry(id).or_insert(Panel { since: Some(Instant::now()), size: (0., 0.), seen: now });
        own.seen = now;
        own.since
    });
    let part = since.map_or(1., |since| since.elapsed().as_secs_f32() * 1000. / time.max(1) as f32);
    if part < 1. {
        again();
    }
    ease(part.min(1.))
}

/// Forgets that something was shown, so it appears once more.
pub(super) fn show_again(id: &'static str) {
    PANELS.with_borrow_mut(|panels| panels.remove(id));
}

/// How far a panel is open: its width, its height and its opacity, by
/// `PanelAnimation::getFrame`.
fn panel_parts(part: f32) -> [f32; 3] {
    let style = st::defaultPanelAnimation;
    let own = |start: f64, time: f64, ease: fn(f32) -> f32| {
        let (start, time) = (start as f32, time as f32);
        start + (1. - start) * ease((part / time.max(0.01)).min(1.))
    };
    [
        own(style.startWidth, style.widthDuration, circ),
        own(style.startHeight, style.heightDuration, circ),
        own(style.startOpacity, style.opacityDuration, circ),
    ]
}

/// A menu or a box that opens from a corner: from the right side and from the bottom.
pub(super) fn opening(id: &'static str, (right, bottom): (bool, bool), content: impl IntoElement) -> Div {
    let time = st::defaultPopupMenu.showDuration as f32;
    let now = FRAME.get();
    let known = PANELS.with_borrow_mut(|panels| {
        let own = panels.entry(id).or_insert(Panel { since: None, size: (0., 0.), seen: now });
        own.seen = now;
        if own.size.0 > 0. && own.since.is_none() {
            own.since = Some(Instant::now());
        }
        *own
    });
    let measure = canvas(
        move |bounds, _, _| {
            PANELS.with_borrow_mut(|panels| {
                if let Some(own) = panels.get_mut(id) {
                    own.size = (unscaled(bounds.size.width), unscaled(bounds.size.height));
                }
            });
        },
        |_, _, _, _| (),
    )
    .absolute()
    .inset_0();
    let content = div().relative().flex_shrink_0().child(content).child(measure);
    let part = known.since.map(|since| since.elapsed().as_secs_f32() * 1000. / time);
    let part = if STILL.get() { Some(1.) } else { part };
    if part.is_none_or(|part| part < 1.) {
        again();
    }
    match part {
        Some(part) if part >= 1. => div().child(content),
        None => div().opacity(0.).child(content),
        Some(part) => {
            let [width, height, opacity] = panel_parts(part);
            // The place of the whole panel is kept, it is only shown by parts.
            div()
                .relative()
                .w(px(known.size.0))
                .h(px(known.size.1))
                .opacity(opacity)
                .child(
                    div()
                        .absolute()
                        .map(|s| if right { s.right_0() } else { s.left_0() })
                        .map(|s| if bottom { s.bottom_0() } else { s.top_0() })
                        .w(px(known.size.0 * width))
                        .h(px(known.size.1 * height))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .map(|s| if right { s.right_0() } else { s.left_0() })
                                .map(|s| if bottom { s.bottom_0() } else { s.top_0() })
                                .w(px(known.size.0))
                                .child(content),
                        ),
                )
        }
    }
}

/// Checked together with the window.
pub(super) fn check() {
    let noise = random(5000);
    assert!(noise.iter().any(|own| *own > 230) && noise.iter().any(|own| *own < 100));
    let white = gpui::rgba(0xffffff80);
    let picture = wave_picture((100, 40), (50., 20.), 30., 0., 1., white, &[]);
    assert!(picture.get_pixel(50, 20).0[3] > picture.get_pixel(70, 20).0[3]);
    assert_eq!(picture.get_pixel(1, 1).0[3], 0);
    let round = wave_picture((40, 40), (20., 20.), 500., 20., 1., white, &noise);
    assert!(round.get_pixel(0, 0).0[3] == 0 && round.get_pixel(20, 20).0[3] == 128);
    assert_eq!(panel_parts(1.), [1.; 3]);
    let [width, height, opacity] = panel_parts(0.3);
    assert!(width > 0.5 && width < 1. && height > 0.45 && height < 1. && opacity == 1.);
}

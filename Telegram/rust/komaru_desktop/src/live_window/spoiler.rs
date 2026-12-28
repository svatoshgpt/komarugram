//! Moving particles over a hidden text, by `Renderer::paintSpoilerRects`.

use super::original::*;
use super::spoiler_mess::{Descriptor, Mess, generate};
use super::*;
use gpui::{Bounds, Pixels, Point, RenderImage, TextLayout, canvas, point, size};
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Frames by the size of their side, they are counted by another thread once.
static READY: Mutex<Vec<(usize, Option<Arc<Mess>>)>> = Mutex::new(Vec::new());

thread_local! {
    static PAINTED: RefCell<HashMap<(usize, u32), Arc<RenderImage>>> = RefCell::default();
    static TICKING: Cell<bool> = const { Cell::new(false) };
    static START: Instant = Instant::now();
}

fn mess(scale: f32) -> Option<Arc<Mess>> {
    let own = Descriptor::text(scale);
    let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, mess)) = ready.iter().find(|(side, _)| *side == own.canvas_size) {
        return mess.clone();
    }
    ready.push((own.canvas_size, None));
    std::thread::spawn(move || {
        let mess = Arc::new(generate(&own, 0x6b6f6d617275));
        let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, place)) = ready.iter_mut().find(|(side, _)| *side == own.canvas_size) {
            *place = Some(mess);
        }
    });
    None
}

fn picture(mess: &Mess, fg: gpui::Rgba) -> Option<Arc<RenderImage>> {
    let key = (mess.side, u32::from(fg));
    PAINTED.with_borrow_mut(|painted| {
        if let Some(own) = painted.get(&key) {
            return Some(own.clone());
        }
        if painted.len() >= 8 {
            painted.drain().for_each(|(_, old)| widgets::bury(old));
        }
        let byte = |x: f32| (x * 255.).round() as u8;
        let own = [byte(fg.b), byte(fg.g), byte(fg.r)];
        let frames: Option<Vec<_>> = mess
            .alpha
            .chunks_exact(mess.side * mess.side)
            .map(|frame| {
                let bytes = frame.iter().flat_map(|&a| [own[0], own[1], own[2], (f32::from(a) * fg.a).round() as u8]).collect();
                image::RgbaImage::from_raw(mess.side as u32, mess.side as u32, bytes).map(image::Frame::new)
            })
            .collect();
        let own = Arc::new(RenderImage::new(frames.filter(|frames| !frames.is_empty())?));
        painted.insert(key, own.clone());
        Some(own)
    })
}

/// Places of a part of the text, one for each shown line.
fn rects(layout: &TextLayout, text: &str, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
    let height = layout.line_height();
    let mut result: Vec<Bounds<Pixels>> = Vec::new();
    for (i, c) in text.char_indices().skip_while(|(i, _)| *i < range.start).take_while(|(i, _)| *i < range.end) {
        let start = text[..i].rfind('\n').map_or(0, |at| at + 1);
        let (Some(from), Some(line)) = (layout.position_for_index(i), layout.line_layout_for_index(i)) else { continue };
        if c == '\n' {
            continue;
        }
        let line = &line.unwrapped_layout;
        let width = line.x_for_index(i + c.len_utf8() - start) - line.x_for_index(i - start);
        match result.last_mut().filter(|last| last.origin.y == from.y) {
            Some(last) => last.size.width = from.x + width - last.origin.x,
            None => result.push(Bounds::new(from, size(width, height))),
        }
    }
    result
}

fn fill(place: Bounds<Pixels>, side: Pixels, image: &Arc<RenderImage>, frame: usize, window: &mut Window) {
    window.with_content_mask(Some(gpui::ContentMask { bounds: place }), |window| {
        let mut y = place.top();
        while y < place.bottom() {
            let mut x = place.left();
            while x < place.right() {
                let tile = Bounds::new(point(x, y), size(side, side));
                let _ = window.paint_image(tile, Default::default(), image.clone(), frame, false);
                x += side;
            }
            y += side;
        }
    });
}

/// The next frame of particles, all of them go together.
fn tick(cx: &mut gpui::App) {
    if !TICKING.replace(true) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(33)).await;
            TICKING.set(false);
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }
}

/// Particles over parts of a text that is drawn by `layout`.
pub(super) fn cover(
    layout: TextLayout,
    text: String,
    ranges: Vec<Range<usize>>,
    fg: st::Color,
    quiet: bool,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if !bounds.intersects(&window.content_mask().bounds) {
                return;
            }
            let still = widgets::still();
            let scale = window.scale_factor();
            if let Some(mess) = mess(f32::from(px(1.)) * scale)
                && mess.side > 0
                && mess.frames > 0
                && let Some(image) = picture(&mess, color(fg))
            {
                let now = START.with(|start| start.elapsed().as_millis() as u64);
                let frame = if still { 0 } else { (now / mess.duration.max(1)) as usize % mess.frames };
                let side = gpui::px(mess.side as f32 / scale);
                let snap = |x: Pixels| gpui::px((f32::from(x) * scale).round() / scale);
                for place in ranges.iter().flat_map(|range| rects(&layout, &text, range)) {
                    let origin: Point<Pixels> = point(snap(place.origin.x), snap(place.origin.y));
                    fill(Bounds::new(origin, place.size), side, &image, frame, window);
                }
                if still || quiet {
                    return;
                }
            }
            tick(cx);
        },
    )
    .absolute()
    .inset_0()
}

type Key = (i64, i64, i64, bool);

#[derive(Default)]
pub(super) struct Reveals(HashMap<Key, Reveal>);

#[derive(Clone, Copy)]
pub(super) struct Reveal {
    at: Point<Pixels>,
    start: Instant,
}

impl Reveals {
    pub(super) fn get(&self, key: Key) -> Option<Reveal> {
        self.0.get(&key).copied()
    }

    pub(super) fn show(&mut self, key: Key, at: Point<Pixels>) {
        if self.0.len() >= 512 {
            self.0.retain(|_, value| value.start.elapsed() < Duration::from_secs(60));
        }
        self.0.insert(key, Reveal { at, start: Instant::now() });
    }
}

impl Reveal {
    fn progress(self) -> f32 {
        (self.start.elapsed().as_secs_f32() * 1000. / st::fadeWrapDuration as f32).min(1.)
    }

    pub(super) fn animating(self) -> bool {
        !widgets::still() && self.progress() < 1.
    }
}

pub(super) fn blur(frame: image::Frame) -> image::Frame {
    let source = frame.into_buffer();
    let longest = source.width().max(source.height()).max(1);
    let side = |n: u32| (n * 40 / longest).max(1);
    let scaled = image::imageops::thumbnail(&source, side(source.width()), side(source.height()));
    image::Frame::new(image::imageops::blur(&scaled, 4.))
}

type Particles = (usize, Option<Arc<RenderImage>>);
static PARTICLES: Mutex<Particles> = Mutex::new((0, None));

fn particles(own: Descriptor) -> Option<Arc<RenderImage>> {
    let mut slot = PARTICLES.lock().unwrap_or_else(|e| e.into_inner());
    if slot.0 == own.canvas_size {
        return slot.1.clone();
    }
    if let Some(old) = slot.1.take() {
        widgets::bury(old);
    }
    slot.0 = own.canvas_size;
    std::thread::spawn(move || {
        let mess = generate(&own, 0x6b6f6d617275);
        let side = mess.side as u32;
        let frames: Vec<_> = mess.alpha.chunks_exact(mess.side * mess.side).map(|alpha| {
            let bytes = alpha.iter().flat_map(|&a| [255, 255, 255, a]).collect();
            image::Frame::new(image::RgbaImage::from_raw(side, side, bytes).unwrap())
        }).collect();
        let mut slot = PARTICLES.lock().unwrap_or_else(|e| e.into_inner());
        if slot.0 == own.canvas_size {
            slot.1 = Some(Arc::new(RenderImage::new(frames)));
        }
    });
    None
}

pub(super) fn overlay(
    image: Option<Arc<RenderImage>>,
    corners: [f32; 4],
    reveal: Option<Reveal>,
    quiet: bool,
) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, _, window, cx| {
        if !bounds.intersects(&window.content_mask().bounds) {
            return;
        }
        let scale = window.scale_factor();
        let desc = Descriptor::image((f32::from(px(1.)) * scale).min(2.));
        let dots = particles(desc);
        let still = widgets::still() || quiet;
        if reveal.is_some() {
            widgets::again();
        } else if dots.is_none() || !still {
            tick(cx);
        }
        let elapsed = START.with(|t| t.elapsed().as_millis() as u64);
        let frame = if still { 0 } else { (elapsed / desc.frame_duration) as usize % desc.frames_count };
        let side = gpui::px(desc.canvas_size as f32 / scale);
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        let corners = corners.map(|r| f32::from(px(r)).min(w.min(h) / 2.));
        let circle = reveal.map(|r| {
            let center = r.at - bounds.origin;
            let x = f32::from(center.x).clamp(0., w);
            let y = f32::from(center.y).clamp(0., h);
            (x, y, x.max(w - x).hypot(y.max(h - y)) * r.progress())
        });
        let paint = |window: &mut Window, x: f32, y: f32, right: f32, bottom: f32| {
            if right <= x { return; }
            let at = bounds.origin + point(gpui::px(x), gpui::px(y));
            let clip = Bounds::new(at, size(gpui::px(right - x), gpui::px(bottom - y)));
            window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                window.paint_quad(gpui::fill(bounds, color(st::overviewPhotoBg)));
                if let Some(image) = &image {
                    let _ = window.paint_image(bounds, Default::default(), image.clone(), 0, false);
                }
                window.paint_quad(gpui::fill(bounds, color(st::msgDateImgBg)));
                if let Some(dots) = &dots {
                    fill(bounds, side, dots, frame, window);
                }
            });
        };
        let [tl, tr, br, bl] = corners;
        let inset = |r: f32, d: f32| r - (r*r - (r-d).max(0.).powi(2)).max(0.).sqrt();
        let mut y = 0.;
        while y < h {
            let bottom = if circle.is_none() && y >= tl.max(tr) && y < h - bl.max(br) {
                h - bl.max(br)
            } else {
                (y + 1. / scale).min(h)
            };
            let mid = (y + bottom) / 2.;
            let left = inset(tl, mid).max(inset(bl, h - mid));
            let right = w - inset(tr, mid).max(inset(br, h - mid));
            if let Some((cx, cy, radius)) = circle && (mid - cy).abs() < radius {
                let dx = (radius * radius - (mid - cy).powi(2)).sqrt();
                paint(window, left, y, right.min(cx - dx), bottom);
                paint(window, left.max(cx + dx), y, right, bottom);
            } else {
                paint(window, left, y, right, bottom);
            }
            y = bottom;
        }
    }).absolute().inset_0()
}

pub(super) fn check_media() {
    let mut reveals = Reveals::default();
    let key = (1, 2, 3, false);
    reveals.show(key, point(px(0.), px(0.)));
    assert!(reveals.get(key).is_some());
    assert!(reveals.get((1, 4, 3, false)).is_none());
    assert!(reveals.get((1, 2, 3, true)).is_none());
    let source = image::RgbaImage::from_fn(160, 80, |x, _| image::Rgba([if x < 80 { 0 } else { 255 }; 4]));
    let blurred = blur(image::Frame::new(source)).into_buffer();
    assert_eq!(blurred.dimensions(), (40, 20));
    assert!((1..255).contains(&blurred.get_pixel(20, 10)[0]));
}

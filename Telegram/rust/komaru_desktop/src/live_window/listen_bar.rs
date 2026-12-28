//! Preview and trim bar for a recorded voice message, by `ListenWrap` in
//! `history_view_voice_record_bar.cpp`.

use super::listen_math::*;
use super::original::*;
use super::*;
use gpui::{
    Bounds, Corners, CursorStyle, DispatchPhase, MouseButton, Pixels, Point, SharedString, canvas,
    point, size,
};
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

/// `kHideWaveformBgOffset`.
const HIDE_OFFSET: f32 = 50.;
/// `kControlWidthDuration`.
const CONTROL_WIDTH_DURATION: i32 = 150;

pub(super) struct Listen {
    pub waveform: Vec<u8>,
    pub duration: u64,
    pub trim: Trim,
    pub progress: f32,
    pub playing: bool,
    pub moving: Option<bool>,
    pub place: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag {
    Trim(bool),
    Seek,
}

#[derive(Clone, Copy, Default)]
struct Slide {
    on: bool,
    since: Option<Instant>,
}

impl Slide {
    fn turn(&mut self, on: bool) {
        if self.on != on {
            *self = Self { on, since: Some(Instant::now()) };
        }
    }

    fn part(&self, time: i32) -> f32 {
        let part = match self.since {
            Some(since) if !widgets::still() => {
                (since.elapsed().as_secs_f32() * 1000. / time.max(1) as f32).min(1.)
            }
            _ => 1.,
        };
        if part < 1. {
            widgets::again();
        }
        if self.on { part } else { 1. - part }
    }
}

#[derive(Clone, Copy, Default)]
struct WidthAnim {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl WidthAnim {
    fn set(&mut self, target: f32) {
        if self.to <= 0. || widgets::still() {
            *self = Self { from: target, to: target, since: None };
        } else if (self.to - target).abs() > 0.5 {
            let current = self.value();
            *self = Self { from: current, to: target, since: Some(Instant::now()) };
        }
    }

    fn value(&self) -> f32 {
        let Some(since) = self.since else { return self.to };
        if widgets::still() {
            return self.to;
        }
        let part = (since.elapsed().as_secs_f32() * 1000. / CONTROL_WIDTH_DURATION as f32).min(1.);
        if part < 1. {
            widgets::again();
        }
        between(self.from, self.to, widgets::circ(part))
    }
}

struct AnimState {
    last_shown: f32,
    is_show: bool,
    play_slide: Slide,
    control_width: WidthAnim,
    measured_text: String,
    measured_scale: f32,
    measured_width: Option<f32>,
}

impl Default for AnimState {
    fn default() -> Self {
        Self {
            last_shown: 0.,
            is_show: true,
            play_slide: Slide::default(),
            control_width: WidthAnim::default(),
            measured_text: String::new(),
            measured_scale: 0.,
            measured_width: None,
        }
    }
}

thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static PLAY_WAITING: Cell<bool> = const { Cell::new(false) };
    static ANIM: RefCell<AnimState> = RefCell::new(AnimState::default());
}

#[derive(Clone, Copy, Default)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn is_empty(self) -> bool {
        self.w <= 0. || self.h <= 0.
    }

    fn right(self) -> f32 {
        self.x + self.w
    }

    fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = (self.y + self.h).min(other.y + other.h);
        Self { x: x0, y: y0, w: (x1 - x0).max(0.), h: (y1 - y0).max(0.) }
    }
}

#[derive(Clone, Copy, Default)]
struct TrimGeom {
    frame: Rect,
    left_handle: Rect,
    right_handle: Rect,
}

fn between(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

fn with_alpha(fg: st::Color, alpha: f32) -> gpui::Rgba {
    let mut own = color(fg);
    own.a *= alpha.clamp(0., 1.);
    own
}

fn clean_trim(trim: Trim) -> (f32, f32) {
    let left = if trim.left.is_nan() { 0. } else { trim.left.clamp(0., 1.) };
    let right = if trim.right.is_nan() { 1. } else { trim.right.clamp(left, 1.) };
    (left, right)
}

fn progress_at(x: Pixels, place: Bounds<Pixels>) -> f32 {
    let width = unscaled(place.size.width) - 1.;
    if width <= 0. || !width.is_finite() {
        return 0.;
    }
    let rel = unscaled(x - place.left());
    if !rel.is_finite() {
        return 0.;
    }
    (rel / width).clamp(0., 1.)
}

fn min_control_trim_progress(bg_w: f32, bg_h: f32) -> f32 {
    if bg_w <= 0. || bg_h <= 0. || !bg_w.is_finite() || !bg_h.is_finite() {
        return 0.;
    }
    let width = bg_w.floor();
    let handle_w = st::historyRecordTrimHandleWidth.min((width / 2.).floor()).max(1.);
    let preview_range = (width - handle_w * 2.).max(1.);
    let control_h = st::historyRecordCenterControlHeight.min(bg_h);
    let min_control_w = st::historyRecordCenterControlPadding * 2.
        + control_h
        + st::historyRecordCenterControlMinimumProgressPadding * 2.;
    (min_control_w / preview_range).clamp(0., 1.)
}

fn clamp_trim_part(left_edge: bool, part: f32, trim: Trim, place: Bounds<Pixels>) -> f32 {
    let (left, right) = clean_trim(trim);
    let min_delta = min_control_trim_progress(unscaled(place.size.width), unscaled(place.size.height));
    if left_edge {
        let max_left = (right - min_delta).clamp(0., right);
        part.clamp(0., max_left)
    } else {
        let min_right = (left + min_delta).clamp(left, 1.);
        part.clamp(min_right, 1.)
    }
}

fn compute_trim_geometry(trim_rect: Rect, trim: Trim) -> TrimGeom {
    if trim_rect.is_empty() {
        return TrimGeom::default();
    }
    let width = trim_rect.w.floor();
    if width <= 0. {
        return TrimGeom::default();
    }
    let handle_w = st::historyRecordTrimHandleWidth.min((width / 2.).floor()).max(1.);
    let preview_range = (width - handle_w * 2.).max(1.);
    let min_boundary = trim_rect.x + handle_w;
    let max_boundary = trim_rect.x + width - handle_w;
    if max_boundary < min_boundary {
        return TrimGeom::default();
    }
    let (left_p, right_p) = clean_trim(trim);
    let left_boundary =
        (min_boundary + (preview_range * left_p).round()).clamp(min_boundary, max_boundary);
    let right_boundary =
        (min_boundary + (preview_range * right_p).round()).clamp(left_boundary, max_boundary);
    TrimGeom {
        left_handle: Rect { x: left_boundary - handle_w, y: trim_rect.y, w: handle_w, h: trim_rect.h },
        right_handle: Rect { x: right_boundary, y: trim_rect.y, w: handle_w, h: trim_rect.h },
        frame: Rect {
            x: left_boundary,
            y: trim_rect.y,
            w: (right_boundary - left_boundary).max(1.).min(trim_rect.right() - left_boundary).max(0.),
            h: trim_rect.h,
        },
    }
}

fn compute_waveform_rect(center_rect: Rect, bg_height: f32) -> Rect {
    let top = ((bg_height - st::msgWaveformMax) / 2.).floor().max(0.);
    let left = st::historyRecordTrimHandleWidth;
    Rect {
        x: center_rect.x + left,
        y: center_rect.y + top,
        w: (center_rect.w - left * 2.).max(0.),
        h: (center_rect.h - top * 2.).max(0.),
    }
}

fn animated_bg_rect(bar_w: f32, full_h: f32, send: f32, shown: f32, is_show: bool) -> (Rect, Rect) {
    let margins = st::historyRecordWaveformBgMargins;
    let remove = st::defaultRecordBar.remove;
    let bg_h = (full_h - margins.top - margins.bottom).max(0.);
    let final_center = Rect {
        x: margins.left + remove.width,
        y: margins.top,
        w: (bar_w - margins.left - margins.right - remove.width).max(0.),
        h: bg_h,
    };
    if shown >= 1. {
        return (final_center, final_center);
    }
    let total_w = bar_w + send;
    let hide_offset = if is_show { 0. } else { between(HIDE_OFFSET, 0., shown) };
    let delete_icon_left = remove.iconPosition.x;
    let anim_p = if is_show { shown } else { 1. };
    let bg_left_margin = between(total_w - delete_icon_left - bg_h, remove.width, anim_p) - hide_offset;
    let bg_right_margin = between(delete_icon_left, send, anim_p) + hide_offset;
    let x = margins.left + bg_left_margin;
    let right = total_w - margins.right - bg_right_margin;
    let bg_rect = Rect { x, y: margins.top, w: (right - x).max(0.), h: bg_h };
    (final_center, bg_rect)
}

fn duration_label(listen: &Listen) -> String {
    let (left, right) = clean_trim(listen.trim);
    if let Some(left_edge) = listen.moving {
        let edge = if left_edge { left } else { right };
        let ms = (listen.duration as f64 * f64::from(edge)).round() as u64;
        return clock(ms);
    }
    if listen.trim.is_full() {
        return clock(listen.duration);
    }
    let total = (u128::from(listen.duration) * 48_000) / 1000;
    if total == 0 {
        return clock(listen.duration);
    }
    let range = listen.trim.samples(total.min(u128::from(u64::MAX)) as u64);
    let from = (u128::from(range.start) * 1000) / 48_000;
    let till = (u128::from(range.end) * 1000) / 48_000;
    let ms = if till > from { (till - from) as u64 } else { listen.duration };
    clock(ms)
}

fn estimate_clock_width(text: &str) -> f32 {
    let size = real_size(st::historyRecordFont.size);
    text.chars().map(|c| size * if c == ':' { 0.28 } else { 0.60 }).sum()
}

fn fill_rounded_poly(
    points: &[(f32, f32)],
    radius: f32,
    at: impl Fn(f32, f32) -> Point<Pixels>,
    fg: gpui::Rgba,
    window: &mut Window,
) {
    let mut clean = Vec::with_capacity(points.len());
    for &p in points {
        let dup = clean.last().is_some_and(|&(lx, ly): &(f32, f32)| (p.0 - lx).hypot(p.1 - ly) < 1e-3);
        if !dup {
            clean.push(p);
        }
    }
    if clean.len() > 1 {
        let first = clean[0];
        let last = clean[clean.len() - 1];
        if (first.0 - last.0).hypot(first.1 - last.1) < 1e-3 {
            clean.pop();
        }
    }
    let n = clean.len();
    if n < 3 {
        return;
    }
    let mut path = gpui::PathBuilder::fill();
    for i in 0..n {
        let prev = clean[(i + n - 1) % n];
        let curr = clean[i];
        let next = clean[(i + 1) % n];
        let (vin_x, vin_y) = (curr.0 - prev.0, curr.1 - prev.1);
        let (vout_x, vout_y) = (next.0 - curr.0, next.1 - curr.1);
        let len_in = vin_x.hypot(vin_y);
        let len_out = vout_x.hypot(vout_y);
        if radius <= 0. || len_in < 1e-3 || len_out < 1e-3 {
            if i == 0 {
                path.move_to(at(curr.0, curr.1));
            } else {
                path.line_to(at(curr.0, curr.1));
            }
            continue;
        }
        let (uin_x, uin_y) = (vin_x / len_in, vin_y / len_in);
        let (uout_x, uout_y) = (vout_x / len_out, vout_y / len_out);
        let cos = (-(uin_x * uout_x + uin_y * uout_y)).clamp(-0.999, 0.999);
        let tan_half = ((1. - cos) / (1. + cos)).sqrt();
        let d = (radius / tan_half).min(len_in * 0.45).min(len_out * 0.45);
        let p_in = (curr.0 - uin_x * d, curr.1 - uin_y * d);
        let p_out = (curr.0 + uout_x * d, curr.1 + uout_y * d);
        let c1 = (p_in.0 + (curr.0 - p_in.0) * (2. / 3.), p_in.1 + (curr.1 - p_in.1) * (2. / 3.));
        let c2 = (p_out.0 + (curr.0 - p_out.0) * (2. / 3.), p_out.1 + (curr.1 - p_out.1) * (2. / 3.));
        if i == 0 {
            path.move_to(at(p_in.0, p_in.1));
        } else {
            path.line_to(at(p_in.0, p_in.1));
        }
        path.cubic_bezier_to(at(p_out.0, p_out.1), at(c1.0, c1.1), at(c2.0, c2.1));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, fg);
    }
}

/// Play/pause icon morphed by `pause` (0..=1), by `PlayButtonLayout` and `initPlayButton`.
fn draw_play_pause(bounds: Bounds<Pixels>, pause: f32, shown: f32, window: &mut Window) {
    let icon = st::historyRecordCenterControlIcon;
    let scale = shown * st::historyRecordCenterControlIconScale as f32;
    if scale <= 0.001 {
        return;
    }
    let center = bounds.center();
    let at = |x: f32, y: f32| {
        center
            + point(
                px((x - icon.size.width / 2.) * scale),
                px((y - icon.size.height / 2.) * scale),
            )
    };
    let fg = color(st::historyRecordVoiceFgActiveIcon);
    let x0 = icon.playPosition.x;
    let y0 = icon.playPosition.y;
    let x1 = x0 + icon.playSize.width;
    let y1 = y0 + icon.playSize.height;
    let ym = (y0 + y1) / 2.;
    let bx0 = icon.pausePosition.x;
    let by0 = icon.pausePosition.y;
    let bw = icon.pauseBarWidth;
    let bh = icon.pauseSize.height;
    let bx1 = bx0 + icon.pauseSize.width - bw;
    let by1 = by0 + bh;

    if pause <= 0.001 {
        fill_rounded_poly(&[(x0, y0), (x1, ym), (x0, y1)], icon.playRadius as f32, at, fg, window);
    } else if pause >= 0.999 {
        let r = px(icon.pauseRadius as f32 * scale);
        for x in [bx0, bx1] {
            let quad = Bounds::new(at(x, by0), size(px(bw * scale), px(bh * scale)));
            window.paint_quad(gpui::fill(quad, fg).corner_radii(r));
        }
    } else {
        let xm = (x0 + x1) / 2.;
        let yt = (y0 + ym) / 2.;
        let yb = (y1 + ym) / 2.;
        let mix = |a: (f32, f32), b: (f32, f32)| (between(a.0, b.0, pause), between(a.1, b.1, pause));
        let radius = between(icon.playRadius as f32, icon.pauseRadius as f32, pause);
        let left_half = [
            mix((x0, y0), (bx0, by0)),
            mix((xm, yt), (bx0 + bw, by0)),
            mix((xm, yb), (bx0 + bw, by1)),
            mix((x0, y1), (bx0, by1)),
        ];
        let right_half = [
            mix((xm, yt), (bx1, by0)),
            mix((x1, ym), (bx1 + bw, by0)),
            mix((x1, ym), (bx1 + bw, by1)),
            mix((xm, yb), (bx1, by1)),
        ];
        fill_rounded_poly(&left_half, radius, at, fg, window);
        fill_rounded_poly(&right_half, radius, at, fg, window);
    }
}

impl LiveWindow {
    /// Everything between the delete button and the send button, `shown` is the opacity and the progress of `requestPaintProgress`.
    pub(super) fn listen_bar(&self, listen: &Listen, shown: f32, cx: &mut Context<Self>) -> Div {
        let bar = st::defaultRecordBar;
        let remove = bar.remove;
        let margins = st::historyRecordWaveformBgMargins;
        let full = st::historySendSize.height;
        let send = st::historySendSize.width + st::historySendRight;
        let shown = if shown.is_finite() { shown.clamp(0., 1.) } else { 0. };

        if shown <= 0. {
            DRAG.set(None);
            ANIM.with_borrow_mut(|state| {
                state.last_shown = 0.;
                state.is_show = true;
                state.control_width = WidthAnim::default();
                state.play_slide = Slide { on: listen.playing, since: None };
            });
            return div().absolute().left_0().right_0().top_0().bottom_0().opacity(0.);
        }

        if let Some(left_edge) = listen.moving {
            DRAG.set(Some(Drag::Trim(left_edge)));
        } else if matches!(DRAG.get(), Some(Drag::Trim(_))) {
            DRAG.set(None);
        }

        let (left_p, right_p) = clean_trim(listen.trim);
        let play_progress = match listen.moving {
            Some(true) => left_p,
            Some(false) => right_p,
            None => {
                if listen.progress.is_finite() {
                    listen.progress.clamp(0., 1.)
                } else {
                    0.
                }
            }
        };

        let duration_str = duration_label(listen);
        let duration_text: SharedString = duration_str.clone().into();
        let scale = ui_scale();

        let (is_show, pause_part, duration_w, is_measured) = ANIM.with_borrow_mut(|state| {
            if state.last_shown <= 0. {
                state.is_show = true;
                state.play_slide = Slide { on: listen.playing, since: None };
                state.control_width = WidthAnim::default();
            } else if (shown - state.last_shown).abs() > 1e-5 {
                state.is_show = state.last_shown < shown;
            }
            state.last_shown = shown;
            state.play_slide.turn(listen.playing);
            let pause_part = state.play_slide.part(st::historyRecordCenterControlIcon.duration);
            let cached = (state.measured_text == duration_str
                && (state.measured_scale - scale).abs() < 1e-4)
                .then_some(state.measured_width)
                .flatten();
            match cached {
                Some(w) => (state.is_show, pause_part, w, true),
                None => (state.is_show, pause_part, estimate_clock_width(&duration_str), false),
            }
        });

        let bg_h = (full - margins.top - margins.bottom).max(0.);
        let bg_w = unscaled(listen.place.get().size.width);
        let known_place = bg_w > 0. && bg_w.is_finite();
        let local_center = Rect { x: 0., y: 0., w: bg_w.max(0.), h: bg_h };
        let local_trim = if known_place {
            compute_trim_geometry(local_center, listen.trim)
        } else {
            TrimGeom::default()
        };
        let available = if known_place && !local_trim.frame.is_empty() {
            local_trim.frame
        } else {
            local_center
        };

        let control_h = st::historyRecordCenterControlHeight.min(bg_h);
        let padding = st::historyRecordCenterControlPadding;
        let text_skip = st::historyRecordCenterControlTextSkip;
        let skip = st::historyRecordCenterControlMinimumProgressPadding;
        let icon_only_w = padding * 2. + control_h;
        let full_w = icon_only_w + text_skip + duration_w;
        let has_duration = if known_place {
            available.w - skip * 2. >= full_w
        } else {
            true
        };
        let target_w = if known_place {
            (if has_duration { full_w } else { icon_only_w }).min(available.w)
        } else {
            full_w
        };
        let shown_ctrl_w = ANIM.with_borrow_mut(|state| {
            if known_place && is_measured && target_w > 0. {
                state.control_width.set(target_w);
                state.control_width.value().round().max(0.)
            } else {
                target_w.round().max(0.)
            }
        });
        let text_opacity = if full_w <= icon_only_w {
            0.
        } else {
            ((shown_ctrl_w - icon_only_w) / (full_w - icon_only_w)).clamp(0., 1.)
        };
        let icon_left_rel = padding.min(((shown_ctrl_w - control_h) / 2.).floor()).max(0.);

        let show_control = if known_place && shown < 1. {
            let full_bar_w = bg_w + margins.left + margins.right + remove.width;
            let (_, bg_rect) = animated_bg_rect(full_bar_w, full, send, shown, is_show);
            let radius = st::historyRecordWaveformBgRadius;
            let bg_center = Rect {
                x: bg_rect.x + radius,
                y: bg_rect.y,
                w: (bg_rect.w - radius * 2.).max(0.),
                h: bg_rect.h,
            };
            !compute_waveform_rect(bg_center, bg_h).is_empty()
        } else {
            true
        };

        let view = cx.entity();
        let place = listen.place.clone();
        let prepaint_place = listen.place.clone();
        let waveform = listen.waveform.clone();
        let trim = listen.trim;
        let playing = listen.playing;
        let paint_duration = duration_text.clone();
        let paint_duration_str = duration_str.clone();
        let font = st::historyRecordFont;

        let wave_canvas = div()
            .absolute()
            .inset_0()
            .text_size(px(real_size(font.size)))
            .line_height(px(height(font) + 2. * letters_shift(real_size(font.size))))
            .font_weight(if font.bold { bold() } else { gpui::FontWeight::NORMAL })
            .when(font.italic, |s| s.italic())
            .child(
                canvas(
                    move |bounds, _, _| {
                        let bar_w = unscaled(bounds.size.width);
                        let bar_h = unscaled(bounds.size.height);
                        let (final_center, _) = animated_bg_rect(bar_w, bar_h, send, 1., true);
                        let center_bounds = Bounds::new(
                            bounds.origin + point(px(final_center.x), px(final_center.y)),
                            size(px(final_center.w), px(final_center.h)),
                        );
                        if prepaint_place.replace(center_bounds) != center_bounds {
                            widgets::again();
                        }
                    },
                    move |bounds, _, window, cx| {
                        let bar_w = unscaled(bounds.size.width);
                        let bar_h = unscaled(bounds.size.height);
                        let (final_center, bg_rect) =
                            animated_bg_rect(bar_w, bar_h, send, shown, is_show);
                        let radius = st::historyRecordWaveformBgRadius;
                        let bg_center = Rect {
                            x: bg_rect.x + radius,
                            y: bg_rect.y,
                            w: (bg_rect.w - radius * 2.).max(0.),
                            h: bg_rect.h,
                        };
                        let trim_geom = if shown >= 1. {
                            compute_trim_geometry(final_center, trim)
                        } else {
                            compute_trim_geometry(bg_center, trim)
                        };
                        let waveform_rect = if shown >= 1. {
                            compute_waveform_rect(final_center, final_center.h)
                        } else {
                            compute_waveform_rect(bg_center, bg_rect.h)
                        };

                        let rect_bounds = |x: f32, y: f32, w: f32, h: f32| {
                            Bounds::new(bounds.origin + point(px(x), px(y)), size(px(w), px(h)))
                        };

                        if !bg_rect.is_empty() {
                            let outside_alpha =
                                (st::historyRecordWaveformOutsideAlpha as f32).clamp(0., 1.);
                            let solid_bg = color(bar.cancelActive);
                            let active_bg = with_alpha(bar.cancelActive, outside_alpha);
                            let active_bg_rect = trim_geom.frame.intersect(bg_rect);
                            let r = radius.min(bg_rect.h / 2.);
                            if active_bg_rect.is_empty() {
                                window.paint_quad(
                                    gpui::fill(
                                        rect_bounds(bg_rect.x, bg_rect.y, bg_rect.w, bg_rect.h),
                                        solid_bg,
                                    )
                                    .corner_radii(px(r)),
                                );
                            } else {
                                let left_w = (active_bg_rect.x - bg_rect.x).max(0.);
                                let right_w = (bg_rect.right() - active_bg_rect.right()).max(0.);
                                if left_w > 0. {
                                    let lr = px(r.min(left_w));
                                    window.paint_quad(
                                        gpui::fill(
                                            rect_bounds(bg_rect.x, bg_rect.y, left_w, bg_rect.h),
                                            solid_bg,
                                        )
                                        .corner_radii(Corners {
                                            top_left: lr,
                                            top_right: px(0.),
                                            bottom_right: px(0.),
                                            bottom_left: lr,
                                        }),
                                    );
                                }
                                let lr = if left_w <= 0. { px(r) } else { px(0.) };
                                let rr = if right_w <= 0. { px(r) } else { px(0.) };
                                window.paint_quad(
                                    gpui::fill(
                                        rect_bounds(
                                            active_bg_rect.x,
                                            active_bg_rect.y,
                                            active_bg_rect.w,
                                            active_bg_rect.h,
                                        ),
                                        active_bg,
                                    )
                                    .corner_radii(Corners {
                                        top_left: lr,
                                        top_right: rr,
                                        bottom_right: rr,
                                        bottom_left: lr,
                                    }),
                                );
                                if right_w > 0. {
                                    let rr = px(r.min(right_w));
                                    window.paint_quad(
                                        gpui::fill(
                                            rect_bounds(
                                                active_bg_rect.right(),
                                                bg_rect.y,
                                                right_w,
                                                bg_rect.h,
                                            ),
                                            solid_bg,
                                        )
                                        .corner_radii(Corners {
                                            top_left: px(0.),
                                            top_right: rr,
                                            bottom_right: rr,
                                            bottom_left: px(0.),
                                        }),
                                    );
                                }
                            }

                            if !waveform_rect.is_empty() {
                                let bar_width = st::historyRecordWaveformBar;
                                let bar_skip = st::msgWaveformSkip;
                                let min_h = st::msgWaveformMin;
                                let max_h = st::msgWaveformMax;
                                let step = bar_width + bar_skip;
                                let heights =
                                    bars(&waveform, waveform_rect.w, bar_width, bar_skip, min_h, max_h);
                                let active_bar = color(st::historyRecordVoiceFgActiveIcon);
                                let inactive_alpha =
                                    (st::historyRecordWaveformInactiveAlpha as f32).clamp(0., 1.);
                                let inactive_bar =
                                    with_alpha(st::historyRecordVoiceFgActiveIcon, inactive_alpha);
                                let dimmed_bar = with_alpha(
                                    st::historyRecordVoiceFgActiveIcon,
                                    inactive_alpha * outside_alpha,
                                );
                                let active_wf = trim_geom.frame.intersect(waveform_rect);
                                let play_x =
                                    waveform_rect.x + (waveform_rect.w * play_progress).round();

                                let mut paint_slice = |a: f32, b: f32, y: f32, h: f32, fg: gpui::Rgba| {
                                    if b > a && h > 0. {
                                        window.paint_quad(gpui::fill(
                                            rect_bounds(a, y, b - a, h),
                                            fg,
                                        ));
                                    }
                                };

                                for (i, h) in heights.into_iter().enumerate() {
                                    let x0 = waveform_rect.x + i as f32 * step;
                                    let x1 = (x0 + bar_width).min(waveform_rect.right());
                                    if x1 <= x0 {
                                        continue;
                                    }
                                    let y = waveform_rect.y + (max_h - h) / 2.;
                                    if !active_wf.is_empty() {
                                        paint_slice(x0, x1.min(active_wf.x), y, h, dimmed_bar);
                                        let a0 = x0.max(active_wf.x);
                                        let a1 = x1.min(active_wf.right());
                                        if a1 > a0 {
                                            paint_slice(a0, a1.min(play_x), y, h, active_bar);
                                            paint_slice(a0.max(play_x), a1, y, h, inactive_bar);
                                        }
                                        paint_slice(x0.max(active_wf.right()), x1, y, h, dimmed_bar);
                                    } else {
                                        paint_slice(x0, x1.min(play_x), y, h, active_bar);
                                        paint_slice(x0.max(play_x), x1, y, h, inactive_bar);
                                    }
                                }

                                if !trim_geom.frame.is_empty() {
                                    let inner = st::historyRecordTrimHandleInnerSize;
                                    for handle in [trim_geom.left_handle, trim_geom.right_handle] {
                                        let w = inner.width.min(handle.w);
                                        let h = inner.height.min(handle.h);
                                        if w > 0. && h > 0. {
                                            let x = handle.x + ((handle.w - w) / 2.).floor();
                                            let y = handle.y + ((handle.h - h) / 2.).floor();
                                            window.paint_quad(
                                                gpui::fill(rect_bounds(x, y, w, h), active_bar)
                                                    .corner_radii(px(w / 2.)),
                                            );
                                        }
                                    }
                                    let line_top = trim_geom.left_handle.y;
                                    let line_h = trim_geom.left_handle.h;
                                    let left_line_x = trim_geom.frame.x;
                                    let right_line_x = trim_geom.frame.right() - 1.;
                                    if line_h > 0. {
                                        let line_fg = color(bar.bg);
                                        window.paint_quad(gpui::fill(
                                            rect_bounds(left_line_x, line_top, 1., line_h),
                                            line_fg,
                                        ));
                                        if (right_line_x - left_line_x).abs() >= 0.5 {
                                            window.paint_quad(gpui::fill(
                                                rect_bounds(right_line_x, line_top, 1., line_h),
                                                line_fg,
                                            ));
                                        }
                                    }
                                }
                            }
                        }

                        let style = window.text_style();
                        let font_size = style.font_size.to_pixels(window.rem_size());
                        let runs = vec![style.to_run(paint_duration.len())];
                        let shaped = window.text_system().shape_line(
                            paint_duration.clone(),
                            font_size,
                            &runs,
                            None,
                        );
                        let exact_w = unscaled(shaped.width);
                        let cur_scale = ui_scale();
                        let changed = ANIM.with_borrow_mut(|state| {
                            let diff = state.measured_text != paint_duration_str
                                || (state.measured_scale - cur_scale).abs() >= 1e-4
                                || state.measured_width.is_none_or(|w| (w - exact_w).abs() > 0.5);
                            if diff {
                                state.measured_text = paint_duration_str.clone();
                                state.measured_scale = cur_scale;
                                state.measured_width = Some(exact_w);
                            }
                            diff
                        });
                        if changed {
                            widgets::again();
                        }

                        let (moves_view, moves_place) = (view.clone(), place.clone());
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let Some(drag) = DRAG.get() else { return };
                            if !event.dragging() {
                                DRAG.set(None);
                                let part = progress_at(event.position.x, moves_place.get());
                                moves_view.update(cx, |v, cx| match drag {
                                    Drag::Trim(_) => v.trim_ended(cx),
                                    Drag::Seek => v.seek_note(part, true, cx),
                                });
                                return;
                            }
                            let b = moves_place.get();
                            let part = progress_at(event.position.x, b);
                            match drag {
                                Drag::Trim(left_edge) => {
                                    let part = clamp_trim_part(left_edge, part, trim, b);
                                    moves_view.update(cx, |v, cx| v.trim_note(left_edge, part, cx));
                                }
                                Drag::Seek => {
                                    moves_view.update(cx, |v, cx| v.seek_note(part, false, cx));
                                }
                            }
                        });

                        let (up_view, up_place) = (view.clone(), place.clone());
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                                return;
                            }
                            let Some(drag) = DRAG.replace(None) else { return };
                            match drag {
                                Drag::Trim(_) => {
                                    up_view.update(cx, |v, cx| v.trim_ended(cx));
                                }
                                Drag::Seek => {
                                    let part = progress_at(event.position.x, up_place.get());
                                    up_view.update(cx, |v, cx| v.seek_note(part, true, cx));
                                }
                            }
                        });

                        if playing && !widgets::still() && !PLAY_WAITING.replace(true) {
                            let timer = cx.background_executor().timer(Duration::from_millis(50));
                            cx.spawn(async move |_| {
                                timer.await;
                                PLAY_WAITING.set(false);
                                widgets::again();
                            })
                            .detach();
                        }
                    },
                )
                .size_full(),
            );

        let wf_top = ((bg_h - st::msgWaveformMax) / 2.).floor().max(0.);
        let handle_default = st::historyRecordTrimHandleWidth;
        let seek_place = listen.place.clone();
        let wave_hit = div()
            .id("listen-wave")
            .absolute()
            .left(px(handle_default))
            .right(px(handle_default))
            .top(px(wf_top))
            .bottom(px(wf_top))
            .when(self.note_started(), |s| {
                s.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, event: &gpui::MouseDownEvent, _, cx| {
                        DRAG.set(Some(Drag::Seek));
                        v.seek_note(progress_at(event.position.x, seek_place.get()), false, cx);
                    }),
                )
            });

        let left_hit = div()
            .id("listen-left")
            .occlude()
            .absolute()
            .top_0()
            .bottom_0()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &gpui::MouseDownEvent, _, cx| {
                    DRAG.set(Some(Drag::Trim(true)));
                    v.trim_note(true, left_p, cx);
                }),
            );
        let right_hit = div()
            .id("listen-right")
            .occlude()
            .absolute()
            .top_0()
            .bottom_0()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _: &gpui::MouseDownEvent, _, cx| {
                    DRAG.set(Some(Drag::Trim(false)));
                    v.trim_note(false, right_p, cx);
                }),
            );

        let play_pill = div()
            .occlude()
            .relative()
            .flex_shrink_0()
            .w(px(shown_ctrl_w))
            .h(px(control_h))
            .rounded(px(control_h / 2.))
            .bg(color(bar.cancelActive))
            .overflow_hidden()
            .child(
                div()
                    .id("listen-play")
                    .cursor_pointer()
                    .on_click(cx.listener(|v, _, _, cx| v.play_note(cx)))
                    .absolute()
                    .left(px(icon_left_rel))
                    .top_0()
                    .size(px(control_h))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                draw_play_pause(bounds, pause_part, shown, window);
                            },
                        )
                        .size_full(),
                    ),
            )
            .when(text_opacity > 0., |s| {
                s.child(
                    div()
                        .absolute()
                        .left(px(icon_left_rel + control_h))
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .opacity(text_opacity)
                        .child(
                            line(font)
                                .text_color(color(st::historyRecordVoiceFgActiveIcon))
                                .child(duration_text),
                        ),
                )
            });

        let overlays = div()
            .absolute()
            .left(px(margins.left + remove.width))
            .right(px(margins.right))
            .top(px(margins.top))
            .bottom(px(margins.bottom))
            .child(wave_hit)
            .map(|s| {
                if known_place {
                    let s = s
                        .when(!local_trim.left_handle.is_empty(), |s| {
                            s.child(
                                left_hit
                                    .left(px(local_trim.left_handle.x))
                                    .w(px(local_trim.left_handle.w)),
                            )
                        })
                        .when(!local_trim.right_handle.is_empty(), |s| {
                            s.child(
                                right_hit
                                    .left(px(local_trim.right_handle.x))
                                    .w(px(local_trim.right_handle.w)),
                            )
                        });
                    s.when(show_control && shown_ctrl_w > 0. && control_h > 0., |s| {
                        let ctrl_x = available.x + ((available.w - target_w) / 2.).floor();
                        let shown_x = ctrl_x + ((target_w - shown_ctrl_w) / 2.).floor();
                        let ctrl_y = available.y + ((available.h - control_h) / 2.).floor();
                        s.child(
                            div()
                                .absolute()
                                .left(px(shown_x))
                                .top(px(ctrl_y))
                                .child(play_pill),
                        )
                    })
                } else {
                    s.child(
                        div().absolute().left_0().right(px(2. * handle_default)).top_0().bottom_0().child(
                            left_hit.left(gpui::relative(left_p)).w(px(handle_default)),
                        ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(handle_default))
                            .right(px(handle_default))
                            .top_0()
                            .bottom_0()
                            .child(right_hit.left(gpui::relative(right_p)).w(px(handle_default))),
                    )
                    .when(show_control && shown_ctrl_w > 0. && control_h > 0., |s| {
                        s.child(
                            div()
                                .absolute()
                                .left(px(handle_default))
                                .right(px(handle_default))
                                .top_0()
                                .bottom_0()
                                .child(
                                    div()
                                        .absolute()
                                        .left(gpui::relative(left_p))
                                        .w(gpui::relative((right_p - left_p).max(0.)))
                                        .top_0()
                                        .bottom_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(play_pill),
                                ),
                        )
                    })
                }
            });

        let delete = if shown >= 1. {
            div().absolute().left_0().top_0().child(
                icon_button("listen-delete", remove)
                    .on_click(cx.listener(|v, _, _, cx| v.delete_note(cx))),
            )
        } else {
            let (w, h) = icon_size(remove.icon);
            let at = |p: f32, full: f32, size: f32| {
                px(if p < 0. { ((full - size) / 2.).floor() } else { p })
            };
            div()
                .absolute()
                .left(at(remove.iconPosition.x, remove.width, w))
                .top(at(remove.iconPosition.y, remove.height, h))
                .child(glyph(remove.icon))
        };

        div()
            .absolute()
            .left_0()
            .right_0()
            .top_0()
            .bottom_0()
            .occlude()
            .overflow_hidden()
            .opacity(shown)
            .bg(color(bar.bg))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(full))
                    .child(wave_canvas)
                    .child(delete)
                    .child(overlays),
            )
    }
}

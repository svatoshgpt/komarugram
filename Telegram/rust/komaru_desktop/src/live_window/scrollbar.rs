//! Bars that are shown while something is scrolled, by `ui/widgets/scroll_area.cpp`
//! and `ayu/ui/components/chat_scrollbar.cpp`.

use super::original::*;
use super::*;
use gpui::{
    Bounds, DispatchPhase, HitboxBehavior, ListOffset, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Rgba, ScrollHandle, canvas, point, size,
};
use komaru_style as st;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

/// What is scrolled.
#[derive(Clone)]
pub(super) enum Scrolled {
    Handle(ScrollHandle),
    /// Heights of the rows out of sight are not known, so rows are counted.
    Rows(ListState),
}

/// How much is over the shown part, in it and under it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Parts {
    above: f32,
    shown: f32,
    below: f32,
}

impl Scrolled {
    fn bounds(&self) -> Bounds<Pixels> {
        match self {
            Self::Handle(handle) => handle.bounds(),
            Self::Rows(list) => list.viewport_bounds(),
        }
    }

    fn parts(&self) -> Parts {
        match self {
            Self::Handle(handle) => {
                let most = f32::from(handle.max_offset().height).max(0.);
                let above = (-f32::from(handle.offset().y)).clamp(0., most);
                Parts { above, shown: handle.bounds().size.height.into(), below: most - above }
            }
            Self::Rows(list) => {
                let count = list.item_count();
                let view = list.viewport_bounds();
                let top = list.logical_scroll_top();
                let part = |inside: Pixels, row: Bounds<Pixels>| {
                    (f32::from(inside) / f32::from(row.size.height).max(1.)).clamp(0., 1.)
                };
                let mut above = top.item_ix as f32;
                if let Some(row) = list.bounds_for_item(top.item_ix) {
                    above += part(top.offset_in_item, row);
                }
                let mut end = 0.;
                for i in top.item_ix..count {
                    let Some(row) = list.bounds_for_item(i).filter(|row| row.top() < view.bottom()) else { break };
                    end = i as f32 + part(view.bottom() - row.top(), row);
                }
                if end == 0. {
                    // The end of the list is shown and its place is not told.
                    return Parts { above: count as f32, shown: 0., below: 0. };
                }
                Parts { above, shown: (end - above).max(0.), below: (count as f32 - end).max(0.) }
            }
        }
    }

    /// How many rows are under the shown part.
    pub(super) fn below(&self) -> f32 {
        self.parts().below
    }

    fn scroll(&self, above: f32) {
        match self {
            Self::Handle(handle) => handle.set_offset(point(handle.offset().x, gpui::px(-above))),
            Self::Rows(list) => {
                let item_ix = above.max(0.).floor() as usize;
                let row = list.bounds_for_item(item_ix).map_or(0., |row| f32::from(row.size.height));
                list.scroll_to(ListOffset { item_ix, offset_in_item: gpui::px(row * above.fract()) });
            }
        }
    }
}

/// The place of the bar and its height.
fn place(parts: Parts, height: f32, least: f32) -> Option<(f32, f32)> {
    let hidden = parts.above + parts.below;
    let full = (height * parts.shown / (hidden + parts.shown).max(1.)).floor();
    if hidden <= 0.01 || full >= height || height < least {
        return None;
    }
    let full = full.max(least);
    Some((((height - full) * parts.above / hidden).min(height - full), full))
}

#[derive(Default)]
struct State {
    /// The last place, it is shown when it changes.
    above: f32,
    /// When it appears and when it goes away.
    since: Option<Instant>,
    until: Option<Instant>,
    over: bool,
    /// Where the bar was taken and what was over the shown part then.
    moving: Option<(f32, f32)>,
    waiting: bool,
}

thread_local! {
    static STATES: RefCell<HashMap<&'static str, State>> = RefCell::default();
}

impl State {
    fn wake(&mut self, style: &st::ScrollArea, now: Instant) {
        let gone = self.until.is_none_or(|until| until + ms(style.duration) <= now);
        if gone {
            self.since = Some(now);
        }
        self.until = Some(now + ms(style.hiding));
    }

    fn opacity(&self, style: &st::ScrollArea, now: Instant) -> f32 {
        if style.hiding == 0 {
            return 1.;
        }
        let (Some(since), Some(until)) = (self.since, self.until) else { return 0. };
        let time = ms(style.duration).as_secs_f32();
        let shown = (now.saturating_duration_since(since).as_secs_f32() / time).min(1.);
        if self.moving.is_some() || self.over {
            return shown;
        }
        shown.min(1. - (now.saturating_duration_since(until).as_secs_f32() / time).min(1.))
    }
}

fn ms(time: i32) -> Duration {
    Duration::from_millis(time.max(1) as u64)
}

fn faded(color: Rgba, part: f32) -> Rgba {
    Rgba { a: color.a * part, ..color }
}

/// A bar at the right side of what is scrolled. It has to be drawn after it.
pub(super) fn scrollbar(key: &'static str, style: st::ScrollArea, scrolled: Scrolled, top_skip: f32) -> impl IntoElement {
    scrollbar_with(key, style, scrolled, top_skip, |_| ())
}

/// Lists do not tell that they were moved by the bar, so `moved` is called.
pub(super) fn scrollbar_with(
    key: &'static str,
    style: st::ScrollArea,
    scrolled: Scrolled,
    top_skip: f32,
    moved: impl Fn(&mut gpui::App) + 'static,
) -> impl IntoElement {
    let after = std::rc::Rc::new(moved);
    let area = scrolled.clone();
    canvas(
        move |_, window, _| {
            let view = area.bounds();
            let track = Bounds::new(
                point(view.right() - px(style.width), view.top() + px(style.deltat + top_skip)),
                size(px(style.width), (view.size.height - px(style.deltat + style.deltab + top_skip)).max(gpui::px(0.))),
            );
            let inside = window.insert_hitbox(view, HitboxBehavior::Normal);
            (inside, window.insert_hitbox(track, HitboxBehavior::Normal))
        },
        move |_, (inside, track), window, cx| {
            let now = Instant::now();
            let parts = scrolled.parts();
            let bounds = track.bounds;
            let height = unscaled(bounds.size.height);
            let placed = place(parts, height, style.minHeight);
            let Some((top, high)) = placed else {
                STATES.with_borrow_mut(|states| states.remove(key));
                return;
            };
            let bar = Bounds::new(
                bounds.origin + point(px(style.deltax), px(top)),
                size(px(style.width - 2. * style.deltax), px(high)),
            );
            let (opacity, over, wait) = STATES.with_borrow_mut(|states| {
                let first = !states.contains_key(key);
                let state = states.entry(key).or_default();
                if !first && (state.above - parts.above).abs() > 0.01 {
                    state.wake(&style, now);
                }
                state.above = parts.above;
                let opacity = state.opacity(&style, now);
                let until = state.until.filter(|_| style.hiding != 0 && !state.over && state.moving.is_none());
                let wait = until.map(|until| until.saturating_duration_since(now)).filter(|_| opacity > 0.);
                let moves = (opacity > 0. && opacity < 1.) || wait == Some(Duration::ZERO) || state.since == Some(now);
                if moves {
                    widgets::again();
                }
                let wait = wait.filter(|wait| !wait.is_zero() && !std::mem::replace(&mut state.waiting, true));
                (opacity, state.over || state.moving.is_some(), wait)
            });
            if let Some(wait) = wait {
                let timer = cx.background_executor().timer(wait);
                cx.spawn(async move |_| {
                    timer.await;
                    STATES.with_borrow_mut(|states| {
                        if let Some(state) = states.get_mut(key) {
                            state.waiting = false;
                        }
                    });
                    widgets::again();
                })
                .detach();
            }
            if opacity > 0. {
                let outer = Bounds::new(
                    bounds.origin + point(px(style.deltax), px(0.)),
                    size(px(style.width - 2. * style.deltax), bounds.size.height),
                );
                let radius = if style.round > 0. { px(style.round) } else { outer.size.width / 2. };
                let bg = color(if over { style.bgOver } else { style.bg });
                let fg = color(if over { style.barBgOver } else { style.barBg });
                window.paint_quad(gpui::fill(outer, faded(bg, opacity)).corner_radii(radius));
                window.paint_quad(gpui::fill(bar, faded(fg, opacity)).corner_radii(radius));
            }

            let hidden = parts.above + parts.below;
            let room = (height - high).max(1.);
            let (own, track_box, inside_box, tell) = (scrolled.clone(), track.clone(), inside.clone(), after.clone());
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let over = track_box.is_hovered(window);
                let near = inside_box.is_hovered(window);
                let (changed, moved) = STATES.with_borrow_mut(|states| {
                    let state = states.entry(key).or_default();
                    if state.moving.is_some() && !event.dragging() {
                        state.moving = None;
                    }
                    let was = (state.over, state.opacity(&style, Instant::now()) > 0.);
                    state.over = over;
                    if near || state.moving.is_some() {
                        state.wake(&style, Instant::now());
                    }
                    let moved = state.moving.map(|(from, above)| {
                        let shift = unscaled(event.position.y) - from;
                        (above + shift * hidden / room).clamp(0., hidden)
                    });
                    (was.0 != over || near && !was.1, moved)
                });
                if let Some(above) = moved {
                    own.scroll(above);
                    tell(cx);
                    cx.stop_propagation();
                }
                if changed || moved.is_some() {
                    window.refresh();
                }
            });
            let own = scrolled.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left || !track.is_hovered(window) {
                    return;
                }
                let mut above = parts.above;
                if !bar.contains(&event.position) {
                    // The middle of the bar goes to the pointer.
                    let y = unscaled(event.position.y - bounds.top()) - high / 2.;
                    above = (y.clamp(0., room) * hidden / room).clamp(0., hidden);
                    own.scroll(above);
                    after(cx);
                }
                STATES.with_borrow_mut(|states| {
                    let state = states.entry(key).or_default();
                    state.moving = Some((unscaled(event.position.y), above));
                    state.wake(&style, Instant::now());
                });
                cx.stop_propagation();
                window.refresh();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let moved = STATES.with_borrow_mut(|states| states.get_mut(key).and_then(|state| state.moving.take()));
                if moved.is_some() {
                    cx.stop_propagation();
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Checked together with the window.
pub(super) fn check() {
    let parts = |above: f32, shown: f32, below: f32| Parts { above, shown, below };
    assert_eq!(place(parts(0., 100., 0.), 100., 20.), None);
    assert_eq!(place(parts(0., 100., 100.), 100., 20.), Some((0., 50.)));
    assert_eq!(place(parts(100., 100., 0.), 100., 20.), Some((50., 50.)));
    // It is never too small.
    assert_eq!(place(parts(5000., 100., 5000.), 100., 20.), Some((40., 20.)));
    assert_eq!(place(parts(1., 1., 1.), 10., 20.), None);
    assert_eq!(State::default().opacity(&st::boxScroll, Instant::now()), 1.);
    let style = st::defaultScrollArea;
    let (mut state, now) = (State::default(), Instant::now());
    assert_eq!(state.opacity(&style, now), 0.);
    state.wake(&style, now);
    assert_eq!(state.opacity(&style, now + ms(style.duration)), 1.);
    assert_eq!(state.opacity(&style, now + ms(style.hiding + style.duration)), 0.);
}

//! Choosing a text or whole messages with the mouse, by `history_inner_widget.cpp`.

use super::original::*;
use super::popups::menu_item;
use super::select_math::{self, Copied, Unit};
use super::*;
use gpui::{Bounds, ClipboardItem, DispatchPhase, MouseButton, Pixels, Point, TextLayout, canvas};
use komaru_desktop::telegram::chosen::MOST;
use komaru_desktop::telegram::{Kind, Mark, Marks, MessageMenu, Row};
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

/// `QApplication::startDragDistance`.
const DRAG: f32 = 10.;
/// `DraggingScrollManager`.
const SCROLL: Duration = Duration::from_millis(15);

/// A text of a message where it was drawn last.
struct Words {
    layout: TextLayout,
    shown: Rc<emoji::Shown>,
    text: String,
    mono: Vec<Range<usize>>,
    objects: Vec<Range<usize>>,
    links: Vec<Range<usize>>,
    own: usize,
}

impl Words {
    /// The place in the text and whether something is drawn there.
    fn at(&self, point: Point<Pixels>) -> (usize, bool) {
        let bounds = self.layout.bounds();
        let found = self.layout.index_for_position(point);
        let inside = found.is_ok() && bounds.contains(&point);
        let shown = found.unwrap_or_else(|place| place);
        (self.shown.source_index(shown.min(self.own)).min(self.text.len()), inside && shown < self.own)
    }

    /// The place between letters that is the closest one, by `afterSymbol`.
    fn edge(&self, point: Point<Pixels>) -> usize {
        let shown = match self.layout.index_for_position(point) {
            Ok(place) if place < self.own => {
                let text = self.shown.text.get(place..).unwrap_or_default();
                let next = place + text.chars().next().map_or(0, char::len_utf8);
                let left = self.layout.position_for_index(place);
                let right = self.layout.position_for_index(next).filter(|right| left.is_some_and(|left| left.y == right.y));
                match (left, right) {
                    (Some(left), Some(right)) if point.x > (left.x + right.x) / 2. => next,
                    _ => place,
                }
            }
            Ok(place) | Err(place) => place,
        };
        self.shown.source_index(shown.min(self.own)).min(self.text.len())
    }

    fn adjust(&self, from: usize, to: usize, unit: Unit) -> Range<usize> {
        select_math::adjust(&self.text, from, to, unit, &self.mono, &self.objects)
    }
}

/// The chosen part of a text. It is forgotten when the message is changed.
#[derive(Clone)]
pub(super) struct Part {
    pub row: i64,
    pub range: Range<usize>,
    text: String,
}

struct Press {
    /// The message of the press, the first one of its album.
    row: i64,
    at: Point<Pixels>,
    now: Point<Pixels>,
    unit: Unit,
    /// The message with the text, the letter under the mouse and the closest place between letters.
    anchor: Option<(i64, usize, usize)>,
    /// From the top of the message, the list can be scrolled.
    skip: Pixels,
    moved: bool,
}

#[derive(Default)]
pub(super) struct Selecting {
    chat: i64,
    pub chosen: BTreeSet<i64>,
    pub text: Option<Part>,
    press: Option<Press>,
    /// From, to and whether they are going to be chosen.
    drag: Option<(BTreeSet<i64>, bool)>,
    words: Rc<RefCell<HashMap<i64, Words>>>,
    /// Places of messages, with nothing around them.
    rows: Rc<RefCell<HashMap<i64, Bounds<Pixels>>>>,
    scrolling: bool,
    /// The menu was opened over the chosen text.
    over_text: bool,
    shown: Cell<Option<(bool, Instant)>>,
    count: Cell<usize>,
}

impl Selecting {
    pub fn on(&self) -> bool {
        !self.chosen.is_empty() || self.drag.as_ref().is_some_and(|(rows, _)| !rows.is_empty())
    }

    pub fn has(&self, id: i64) -> bool {
        match &self.drag {
            Some((rows, choose)) if rows.contains(&id) => *choose,
            _ => self.chosen.contains(&id),
        }
    }

    /// The part of a text to draw, places are of the text without changes.
    pub fn part(&self, id: i64, text: &str) -> Option<Range<usize>> {
        let part = self.text.as_ref().filter(|part| part.row == id && !part.range.is_empty())?;
        (part.text == text).then(|| part.range.clone())
    }

    fn turn(&self) {
        let now = self.on();
        if self.shown.get().is_none_or(|(on, _)| on != now) && (now || self.shown.get().is_some()) {
            self.shown.set(Some((now, Instant::now())));
        }
        if now {
            let extra = self.drag.iter().flat_map(|(rows, _)| rows).filter(|id| !self.chosen.contains(id)).count();
            let gone = self.drag.iter().filter(|(_, choose)| !choose).flat_map(|(rows, _)| rows).count();
            let choose = self.drag.as_ref().is_some_and(|(_, choose)| *choose);
            let count = if choose { self.chosen.len() + extra } else { self.chosen.len().saturating_sub(gone) };
            if count > 0 {
                self.count.set(count);
            }
        }
    }

    /// How far the mode is turned on.
    pub fn progress(&self, time: i32, ease: fn(f32) -> f32) -> f32 {
        let Some((on, since)) = self.shown.get() else { return 0. };
        let part = since.elapsed().as_secs_f32() * 1000. / time.max(1) as f32;
        let part = if widgets::still() { 1. } else { part.min(1.) };
        if part < 1. {
            widgets::again();
        }
        if on { ease(part) } else { 1. - ease(part) }
    }
}

/// Messages from one to another when the mouse goes from `start` to `now`, by `mouseActionUpdate`.
/// `rows` are messages in their order with places on the screen, `None` is out of it.
fn dragged(rows: &[(i64, Option<(f32, f32)>)], from: i64, start: f32, now: f32) -> Vec<i64> {
    let first = rows.iter().position(|(id, _)| *id == from);
    let seen = || rows.iter().enumerate().filter_map(|(i, (_, place))| place.map(|(top, bottom)| (i, top, bottom)));
    let over = seen().find(|(_, _, bottom)| now < *bottom).or(seen().last());
    let (Some(first), Some((last, top, bottom))) = (first, over) else { return Vec::new() };
    let down = first < last || first == last && start < now;
    let (mut first, mut last) = (first as i64, last as i64);
    // Messages are not chosen when the mouse is only near them.
    if let Some((_, Some((from_top, from_bottom)))) = rows.get(first as usize) {
        if down && start >= *from_bottom {
            first += 1;
        } else if !down && start < *from_top {
            first -= 1;
        }
    }
    if first != last {
        if down && now < top {
            last -= 1;
        } else if !down && now >= bottom {
            last += 1;
        }
    }
    let (low, high) = if down { (first, last) } else { (last, first) };
    if low > high || high < 0 {
        return Vec::new();
    }
    let mut result: Vec<i64> = (low.max(0)..=high).filter_map(|i| rows.get(i as usize)).map(|(id, _)| *id).collect();
    if !down {
        result.reverse();
    }
    result
}

impl LiveWindow {
    /// Messages that can be chosen, by `HistoryItem::canBeSelected`.
    fn selectable(row: &Row) -> bool {
        row.id > 0 && !row.service && row.status.is_empty()
    }

    /// An album is chosen together.
    pub(super) fn with_album(&self, id: i64) -> Vec<i64> {
        let Some(index) = self.visible.iter().position(|row| row.id == id) else { return Vec::new() };
        self.visible[self.album(index)].iter().filter(|row| Self::selectable(row)).map(|row| row.id).collect()
    }

    pub(super) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.selecting;
        (s.press, s.drag, s.text) = (None, None, None);
        s.chosen.clear();
        s.turn();
        self.session.forget_rights();
        cx.notify();
    }

    /// Forgets what is gone, called when messages are changed.
    pub(super) fn check_selection(&mut self) {
        let chat = self.session.history.chat;
        if self.selecting.chat != chat {
            self.selecting = Selecting { chat, ..Default::default() };
            self.session.forget_rights();
            return;
        }
        let rows = &self.session.history.rows;
        let s = &mut self.selecting;
        s.chosen.retain(|id| rows.contains_key(id));
        if s.text.as_ref().is_some_and(|part| !rows.contains_key(&part.row)) {
            s.text = None;
        }
        s.turn();
    }

    fn mark_chosen(&mut self, ids: &[i64], on: bool) {
        if on {
            // Everything or nothing, by `changeSelectionAsGroup`.
            let more = ids.iter().filter(|id| !self.selecting.chosen.contains(id)).count();
            if self.selecting.chosen.len() + more > MOST {
                return;
            }
            self.selecting.chosen.extend(ids);
            self.session.ask_rights(ids.iter().copied());
        } else {
            self.selecting.chosen.retain(|id| !ids.contains(id));
        }
    }

    /// Chooses a message by its menu.
    pub(super) fn choose_message(&mut self, id: i64, cx: &mut Context<Self>) {
        self.selecting.text = None;
        let ids = self.with_album(id);
        self.mark_chosen(&ids, true);
        self.selecting.turn();
        self.refresh(cx);
    }

    fn row_at(&self, y: Pixels) -> Option<i64> {
        let rows = self.selecting.rows.borrow();
        self.visible.iter().find_map(|row| {
            let bounds = rows.get(&row.id)?;
            (y >= bounds.top() && y < bounds.bottom()).then_some(row.id)
        })
    }

    /// The text under the mouse.
    fn words_at(&self, point: Point<Pixels>) -> Option<(i64, usize, usize)> {
        let list = self.messages.viewport_bounds();
        self.selecting.words.borrow().iter().find_map(|(id, words)| {
            let (place, inside) = words.at(point);
            let link = words.links.iter().any(|range| range.contains(&place));
            (inside && !link && list.contains(&point)).then(|| (*id, place, words.edge(point)))
        })
    }

    pub(super) fn press_messages(&mut self, event: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let had = self.selecting.text.take().is_some();
        let point = event.position;
        let row = self.row_at(point.y);
        let text = self.words_at(point).filter(|_| !self.selecting.on() && !event.first_mouse);
        let unit = match event.click_count {
            _ if text.is_none() => Unit::Letters,
            0 | 1 => Unit::Letters,
            2 => Unit::Words,
            _ => Unit::Paragraphs,
        };
        let row = row.or(text.map(|(id, ..)| id));
        self.selecting.press = row.filter(|_| !event.first_mouse).map(|row| Press {
            row,
            at: point,
            now: point,
            unit,
            anchor: text,
            skip: self.selecting.rows.borrow().get(&row).map_or(gpui::px(0.), |place| point.y - place.top()),
            moved: false,
        });
        if text.is_some() {
            self.editor.drop_selection();
            self.update_part();
        }
        if had || text.is_some() {
            cx.notify();
        }
    }

    /// Counts the chosen part of the text by the press and where the mouse is now.
    fn update_part(&mut self) {
        let part = self.selecting.press.as_ref().and_then(|press| {
            let (id, start, edge) = press.anchor?;
            let words = self.selecting.words.borrow();
            let words = words.get(&id)?;
            let range = if press.unit == Unit::Letters {
                words.adjust(edge, words.edge(press.now), Unit::Letters)
            } else {
                let (now, _) = words.at(press.now);
                let (from, to) = (words.adjust(start, start, press.unit), words.adjust(now, now, press.unit));
                from.start.min(to.start)..from.end.max(to.end)
            };
            Some(Part { row: id, range, text: words.text.clone() })
        });
        self.selecting.text = part;
    }

    pub(super) fn move_messages(&mut self, point: Point<Pixels>, dragging: bool, cx: &mut Context<Self>) {
        let Some(press) = &mut self.selecting.press else { return };
        if !dragging {
            // It was released somewhere else.
            return self.release_messages(cx);
        }
        press.now = point;
        let far = |a: Pixels, b: Pixels| (unscaled(a) - unscaled(b)).abs();
        press.moved |= far(point.x, press.at.x) + far(point.y, press.at.y) >= DRAG;
        self.follow_mouse();
        self.scroll_by_mouse(cx);
        cx.notify();
    }

    fn follow_mouse(&mut self) {
        let Some(press) = &self.selecting.press else { return };
        let (from, now, anchor, moved) = (press.row, press.now, press.anchor, press.moved);
        let start = self.selecting.rows.borrow().get(&from).map_or(press.at.y, |place| place.top() + press.skip);
        let list = self.messages.viewport_bounds();
        let y = now.y.clamp(list.top(), (list.bottom() - gpui::px(1.)).max(list.top()));
        let same = self.row_at(y).is_none_or(|row| row == from);
        if anchor.is_some() && same {
            self.selecting.drag = None;
            self.update_part();
        } else if moved || anchor.is_some() {
            let rows: Vec<_> = {
                let places = self.selecting.rows.borrow();
                let mut rows = Vec::with_capacity(self.visible.len());
                let mut i = 0;
                while i < self.visible.len() {
                    let id = self.visible[i].id;
                    rows.push((id, places.get(&id).map(|b| (f32::from(b.top()), f32::from(b.bottom())))));
                    i = self.album(i).end.max(i + 1);
                }
                rows
            };
            let ids = dragged(&rows, from, f32::from(start), f32::from(y));
            let mut all = Vec::new();
            for id in ids {
                all.extend(self.with_album(id));
            }
            let choose = all.first().is_some_and(|id| !self.selecting.chosen.contains(id));
            if choose {
                all.retain(|id| !self.selecting.chosen.contains(id));
                all.truncate(MOST.saturating_sub(self.selecting.chosen.len()));
            }
            self.selecting.text = None;
            self.selecting.drag = (!all.is_empty()).then(|| (all.into_iter().collect(), choose));
        }
        self.selecting.turn();
    }

    /// The list goes after the mouse that is out of it.
    fn scroll_by_mouse(&mut self, cx: &mut Context<Self>) {
        if self.selecting.scrolling || self.scroll_step() == 0. {
            return;
        }
        self.selecting.scrolling = true;
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(SCROLL).await;
                let more = view.update(cx, |v, cx| {
                    let step = v.scroll_step();
                    if step == 0. {
                        v.selecting.scrolling = false;
                        return false;
                    }
                    v.messages.scroll_by(px(step));
                    let end = v.visible.len();
                    v.messages_scrolled(v.away_from_bottom, end, cx);
                    v.follow_mouse();
                    cx.notify();
                    true
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn scroll_step(&self) -> f32 {
        let Some(press) = self.selecting.press.as_ref().filter(|press| press.moved) else { return 0. };
        let list = self.messages.viewport_bounds();
        let (y, top, bottom) = (unscaled(press.now.y), unscaled(list.top()), unscaled(list.bottom()));
        let delta = if y < top { y - top } else if y >= bottom { y - bottom + 1. } else { return 0. };
        let step = (delta * 3. / 20.).trunc();
        if delta > 0. { (step + 1.).min(37.) } else { (step - 1.).max(-37.) }
    }

    pub(super) fn release_messages(&mut self, cx: &mut Context<Self>) {
        let Some(press) = self.selecting.press.take() else { return };
        if let Some((rows, choose)) = self.selecting.drag.take() {
            let rows: Vec<i64> = rows.into_iter().collect();
            self.mark_chosen(&rows, choose);
        } else if !self.selecting.chosen.is_empty() && !press.moved {
            let ids = self.with_album(press.row);
            let on = !ids.iter().all(|id| self.selecting.chosen.contains(id));
            self.mark_chosen(&ids, on);
        }
        match &self.selecting.text {
            Some(part) if part.range.is_empty() => self.selecting.text = None,
            Some(part) => {
                let id = part.row;
                self.session.ask_rights([id]);
            }
            None => {}
        }
        self.selecting.turn();
        self.refresh(cx);
    }

    /// Remembers where a text is when it is drawn.
    pub(super) fn watch_words(&self, id: i64, layout: TextLayout, shown: Rc<emoji::Shown>, text: &str, marks: &Marks) -> impl IntoElement + use<> {
        let own = |wanted: fn(&Mark) -> bool| -> Vec<Range<usize>> {
            marks.iter().filter(|(_, mark)| wanted(mark)).map(|(range, _)| range.clone()).collect()
        };
        let words = Words {
            layout,
            own: shown.text.len(),
            shown,
            text: text.to_owned(),
            mono: own(|mark| matches!(mark, Mark::Mono)),
            objects: own(|mark| matches!(mark, Mark::Custom(_))),
            links: own(|mark| matches!(mark, Mark::Link(_) | Mark::User(_))),
        };
        let places = self.selecting.words.clone();
        canvas(|_, _, _| (), move |_, _, _, _| {
            places.borrow_mut().insert(id, words);
        })
        .absolute()
        .inset_0()
    }

    /// Remembers where a message is.
    pub(super) fn watch_row(&self, id: i64) -> impl IntoElement + use<> {
        let places = self.selecting.rows.clone();
        canvas(|_, _, _| (), move |bounds, _, _, _| {
            places.borrow_mut().insert(id, bounds);
        })
        .absolute()
        .top(px(st::msgMargin.top))
        .bottom(px(st::msgMargin.bottom))
        .left_0()
        .right_0()
    }

    /// Listens to the mouse over the messages. It is drawn before them.
    pub(super) fn selection_area(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let (words, rows) = (self.selecting.words.clone(), self.selecting.rows.clone());
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                // Only what is drawn now has a place.
                words.borrow_mut().clear();
                rows.borrow_mut().clear();
                let down = view.clone();
                window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        down.update(cx, |v, cx| v.press_messages(event, cx));
                    }
                });
                let moves = view.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && moves.read(cx).selecting.press.is_some() {
                        moves.update(cx, |v, cx| v.move_messages(event.position, event.dragging(), cx));
                    }
                });
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && view.read(cx).selecting.press.is_some() {
                        view.update(cx, |v, cx| v.release_messages(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// In this mode a message only can be chosen, nothing in it works.
    pub(super) fn selection_cover(&self, id: i64, view: gpui::WeakEntity<Self>) -> Option<Div> {
        if !self.selecting.on() {
            return None;
        }
        let menu = view.clone();
        Some(
            div()
                .absolute()
                .inset_0()
                .block_mouse_except_scroll()
                .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                    let _ = view.update(cx, |v, cx| v.press_messages(event, cx));
                })
                .on_mouse_down(MouseButton::Right, move |event: &gpui::MouseDownEvent, _, cx| {
                    let _ = menu.update(cx, |v, cx| v.open_message_menu(id, event.position, cx));
                }),
        )
    }

    /// The round check at the right side, by `Message::draw`.
    pub(super) fn selection_check(&self, id: i64, width: f32, wide: bool) -> Option<Div> {
        let progress = self.selecting.progress(st::universalDuration, |part| part);
        if progress == 0. {
            return None;
        }
        let style = st::msgSelectionCheck;
        let size = style.size;
        let right = if wide {
            (st::msgMaxWidth + st::msgPhotoSkip + st::msgSelectionOffset + st::msgPadding.left + size).min(width)
        } else {
            width
        };
        let left = right
            - (st::msgSelectionOffset * progress - size) / 2.
            - (st::msgPadding.right / 2.).floor()
            - size
            - st::historyScroll.deltax;
        let half = style.width / 2.;
        let on = self.selecting.has(id);
        let circle = |own: f32| div().absolute().size(px(own)).rounded_full();
        Some(
            div()
                .absolute()
                .left(px(left - half))
                .bottom(px(st::msgMargin.bottom + st::msgSelectionBottomSkip - half))
                .size(px(size + style.width))
                .opacity(progress)
                .map(|s| {
                    if on {
                        s.child(circle(size + style.width).bg(color(style.border))).child(
                            circle(size - style.width)
                                .top(px(style.width))
                                .left(px(style.width))
                                .bg(color(style.bgActive)),
                        )
                        .child(div().absolute().top(px(half)).left(px(half)).child(glyph(style.check)))
                    } else {
                        s.child(
                            circle(size + style.width)
                                .border(px(style.width))
                                .border_color(color(style.border))
                                .bg(color(st::msgServiceBg)),
                        )
                    }
                }),
        )
    }

    /// How far a message moves for the check, by `AdditionalSpaceForSelectionCheckbox`.
    pub(super) fn selection_shift(&self) -> f32 {
        let free = st::msgMargin.left - st::msgPadding.right - st::msgSelectionOffset;
        (-free).clamp(0., st::msgSelectionOffset) * self.selecting.progress(st::universalDuration, |part| part)
    }

    /// Whether everything chosen allows something, unknown is allowed until it is known.
    fn all_allow(&self, wanted: fn(&komaru_desktop::telegram::chosen::Rights) -> bool) -> bool {
        self.selecting.chosen.iter().all(|&id| self.session.rights(id).is_none_or(|own| wanted(&own)))
    }

    /// Buttons over the bar of the chat, by `TopBarWidget::updateControlsGeometry`.
    pub(super) fn selection_bar(&self, narrow: bool, cx: &mut Context<Self>) -> Option<(f32, Div)> {
        let part = self.selecting.progress(st::slideWrapDuration, widgets::circ);
        if part == 0. {
            return None;
        }
        let p = self.preferences;
        let count = self.selecting.count.get();
        let button = |id: &'static str, text: &'static str| {
            let style = st::defaultActiveButton;
            div()
                .id(id)
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(px(style.height))
                .px(px(-style.width / 2.))
                .rounded(px(style.height / 2.))
                .cursor_pointer()
                .bg(color(style.textBg))
                .text_color(color(style.textFg))
                .hover(|s| s.bg(color(style.textBgOver)))
                .child(widgets::ripple(("chosen", id), style.height / 2., style.ripple.color))
                .child(line(style.style.font).child(text))
                .child(line(style.style.font).ml(px(style.numbersSkip)).text_color(color(style.numbersTextFg)).child(count.to_string()))
        };
        let clear = st::topBarClearButton;
        let bar = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px((part - 1.) * st::topBarHeight))
            .h(px(st::topBarHeight))
            .flex()
            .items_center()
            .gap(px(st::topBarActionSkip))
            .pl(px(st::topBarActionSkip + if narrow { 0. } else { st::lineWidth }))
            .pr(px(st::topBarActionSkip))
            .bg(color(st::topBarBg))
            .occlude()
            .when(self.all_allow(|own| own.forward), |s| {
                s.child(button("chosen-forward", p.text("ПЕРЕСЛАТЬ", "FORWARD"))
                    .on_click(cx.listener(|v, _, _, cx| v.forward_chosen(cx))))
            })
            .when(self.all_allow(|own| own.delete_for_self || own.delete_for_all), |s| {
                s.child(button("chosen-delete", p.text("УДАЛИТЬ", "DELETE"))
                    .on_click(cx.listener(|v, _, _, cx| v.confirm_delete_chosen(cx))))
            })
            .child(div().flex_1())
            .child(
                div()
                    .id("chosen-clear")
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .h(px(clear.height))
                    .px(px(-clear.width / 2.))
                    .rounded(px(clear.height / 2.))
                    .cursor_pointer()
                    .text_color(color(clear.textFg))
                    .hover(|s| s.bg(color(clear.textBgOver)))
                    .child(widgets::ripple(("chosen", "clear"), clear.height / 2., clear.ripple.color))
                    .child(line(clear.style.font).child(p.text("ОТМЕНА", "CANCEL")))
                    .on_click(cx.listener(|v, _, _, cx| v.clear_selection(cx))),
            );
        Some((part, bar))
    }

    pub(super) fn forward_chosen(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<i64> = self.selecting.chosen.iter().copied().collect();
        if ids.iter().any(|&id| self.session.rights(id).is_none()) {
            // The answer is on its way.
            self.session.ask_rights(ids);
            return self.refresh(cx);
        }
        if ids.iter().all(|&id| self.session.rights(id).is_some_and(|own| own.forward)) {
            self.open_share(self.session.history.chat, ids, cx);
        }
    }

    pub(super) fn confirm_delete_chosen(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<i64> = self.selecting.chosen.iter().copied().collect();
        let Some(rights) = ids.iter().map(|&id| self.session.rights(id)).collect::<Option<Vec<_>>>() else {
            // The answer is on its way.
            return self.session.ask_rights(ids);
        };
        let own = !rights.is_empty() && rights.iter().all(|own| own.delete_for_self);
        let all = !rights.is_empty() && rights.iter().all(|own| own.delete_for_all);
        if !own && !all && !rights.iter().all(|own| own.delete_for_self || own.delete_for_all) || ids.is_empty() {
            return;
        }
        let p = self.preferences;
        let chat = self.session.history.chat;
        let count = ids.len();
        let about = match (p.english, count) {
            (true, 1) => "Do you want to delete this message?".to_owned(),
            (true, _) => format!("Do you want to delete {count} messages?"),
            (false, 1) => "Удалить сообщение?".to_owned(),
            (false, _) => format!("Удалить {count} {}?", many(count, ["сообщение", "сообщения", "сообщений"])),
        };
        let delete = move |v: &mut Self, for_all: bool, cx: &mut Context<Self>| {
            // Ones that can not be deleted the wanted way are left to the other one.
            let (every, single): (Vec<i64>, Vec<i64>) = ids.iter().zip(&rights)
                .fold((Vec::new(), Vec::new()), |(mut every, mut single), (&id, own)| {
                    if own.delete_for_all && (for_all || !own.delete_for_self) { every.push(id) } else { single.push(id) }
                    (every, single)
                });
            v.session.delete_messages(chat, &every, true);
            v.session.delete_messages(chat, &single, false);
            v.clear_selection(cx);
            v.refresh(cx);
        };
        let delete = Rc::new(delete);
        let both = own && all;
        let left = delete.clone();
        self.show_popup(
            super::popups::Popup {
                about: about.into(),
                left: both.then(|| {
                    let press: Rc<dyn Fn(&mut Self, &mut Context<Self>)> = Rc::new(move |v, cx| {
                        v.close_popup(cx);
                        left(v, true, cx);
                    });
                    (p.text("Удалить у всех", "Delete for everyone").into(), press)
                }),
                ok: Some((
                    match (both, all) {
                        (true, _) => p.text("У меня", "For me"),
                        (_, true) => p.text("Удалить у всех", "Delete for everyone"),
                        _ => p.text("Удалить", "Delete"),
                    }
                    .into(),
                    Rc::new(move |v, _, cx| {
                        delete(v, !both && all, cx);
                        true
                    }),
                )),
                attention: true,
                ..Default::default()
            },
            cx,
        );
    }

    /// What is chosen as a text, by `getSelectedText`.
    fn selected_text(&self) -> Option<String> {
        if self.selecting.chosen.is_empty() {
            let part = self.selecting.text.as_ref()?;
            return part.text.get(part.range.clone()).filter(|text| !text.is_empty()).map(str::to_owned);
        }
        let p = self.preferences;
        let name = |row: &Row| super::message::sender(row).map_or_else(
            || self.session.dialogs.get(&self.session.history.chat).map_or(String::new(), |chat| chat.title.clone()),
            |peer| self.session.peer_name(peer).to_owned(),
        );
        let mut items = Vec::new();
        let mut index = 0;
        while index < self.visible.len() {
            let range = self.album(index);
            index = range.end.max(index + 1);
            let parts = &self.visible[range];
            let all = parts.iter().all(|row| self.selecting.chosen.contains(&row.id));
            let single = if all { parts.len() } else { 1 };
            for rows in parts.chunks(single).filter(|rows| rows.iter().all(|row| self.selecting.chosen.contains(&row.id))) {
                let row = &rows[0];
                let mut captions = rows.iter().filter(|row| !row.label && !row.body.is_empty());
                let caption = match (captions.next(), captions.next()) {
                    (Some(one), None) => one.body.as_str(),
                    _ => "",
                };
                let label = row.media.as_ref().map(|media| media_label(media.kind, rows.len(), p.english, &row.body, row.label));
                let text = match label {
                    Some(label) if caption.is_empty() => format!("[ {label} ]"),
                    Some(label) => format!("[ {label} ]\n\n{caption}"),
                    None => row.body.clone(),
                };
                let reply = row.reply.and_then(|id| self.session.history.rows.get(&id)).map(|to| {
                    let quote = if row.quote.is_empty() { cut_quote(&to.body) } else { row.quote.clone() };
                    (name(to), quote)
                });
                let forwarded = row.forward.as_ref().map(|forward| self.forward_name(forward));
                // One message is copied without anything around.
                let text = if self.selecting.chosen.len() == rows.len() { if caption.is_empty() && row.media.is_none() { row.body.clone() } else { caption.to_owned() } } else { text };
                items.push(Copied { name: name(row), sent: visuals::short_date(row.timestamp), text, reply, forwarded });
            }
        }
        Some(select_math::joined(&items, p.english)).filter(|text| !text.is_empty())
    }

    /// Whether there was something to copy.
    pub(super) fn copy_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selected_text() else { return false };
        let ids: Vec<i64> = match &self.selecting.text {
            Some(part) if self.selecting.chosen.is_empty() => vec![part.row],
            _ => self.selecting.chosen.iter().copied().collect(),
        };
        if ids.iter().any(|&id| self.session.rights(id).is_some_and(|own| !own.save)) {
            self.show_toast(self.preferences.text("Копирование запрещено", "Copying is not allowed here"), cx);
            return true;
        }
        if ids.iter().any(|&id| self.session.rights(id).is_none()) {
            self.session.ask_rights(ids);
            self.refresh(cx);
            return true;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    /// Keys for what is chosen in the messages.
    pub(super) fn selection_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let on = !self.selecting.chosen.is_empty();
        let ctrl = key.modifiers.control && !key.modifiers.alt && !key.modifiers.shift;
        match key.key.as_str() {
            "escape" if on || self.selecting.text.is_some() => self.clear_selection(cx),
            "delete" if on && !key.modifiers.modified() => self.confirm_delete_chosen(cx),
            "insert" | "c" | "с" if ctrl && (on || self.editor.selection().is_empty()) => return self.copy_selected(cx),
            _ => return false,
        }
        true
    }

    /// Whether the menu is over the chosen text.
    pub(super) fn note_menu_place(&mut self, id: i64, point: Point<Pixels>) {
        let over = self.selecting.text.as_ref().is_some_and(|part| {
            let words = self.selecting.words.borrow();
            self.with_album(id).contains(&part.row)
                && words.get(&part.row).is_some_and(|words| {
                    let (place, inside) = words.at(point);
                    inside && part.range.contains(&place)
                })
        });
        self.selecting.over_text = over;
    }

    pub(super) fn over_selected_text(&self) -> bool {
        self.selecting.over_text && self.selecting.text.is_some()
    }

    /// Items for everything that is chosen, instead of ones of the message.
    pub(super) fn selection_items(&self, menu: &MessageMenu, cx: &mut Context<Self>) -> Option<Vec<gpui::Stateful<Div>>> {
        if !self.selecting.chosen.contains(&menu.id) {
            return None;
        }
        let p = self.preferences;
        let mut items = Vec::new();
        let close = |v: &mut Self, cx: &mut Context<Self>| v.close_message_menu(cx);
        if self.all_allow(|own| own.save) {
            items.push(menu_item("chosen-copy", st::menuIconCopy, p.text("Копировать как текст", "Copy Selected as Text"), false)
                .on_click(cx.listener(move |v, _, _, cx| {
                    close(v, cx);
                    v.copy_selected(cx);
                    v.clear_selection(cx);
                })));
        }
        if self.all_allow(|own| own.forward) {
            items.push(menu_item("chosen-forward-item", st::menuIconForward, p.text("Переслать выбранные", "Forward Selected"), false)
                .on_click(cx.listener(move |v, _, _, cx| {
                    close(v, cx);
                    v.forward_chosen(cx);
                })));
        }
        if self.all_allow(|own| own.delete_for_self || own.delete_for_all) {
            items.push(menu_item("chosen-delete-item", st::menuIconDelete, p.text("Удалить выбранные", "Delete Selected"), false)
                .on_click(cx.listener(move |v, _, _, cx| {
                    close(v, cx);
                    v.confirm_delete_chosen(cx);
                })));
        }
        items.push(menu_item("chosen-clear-item", st::menuIconSelect, p.text("Снять выделение", "Clear Selection"), false)
            .on_click(cx.listener(move |v, _, _, cx| {
                close(v, cx);
                v.clear_selection(cx);
            })));
        Some(items)
    }
}

/// The date over the messages while they are scrolled.
pub(super) struct ScrollDate {
    date: super::floating_date::FloatingDate,
    start: Instant,
    chat: i64,
    top: Option<(i64, f32)>,
    timer: Option<u64>,
}

impl Default for ScrollDate {
    fn default() -> Self {
        let date = super::floating_date::FloatingDate::new(st::historyDateFadeDuration as u64);
        Self { date, start: Instant::now(), chat: 0, top: None, timer: None }
    }
}

impl LiveWindow {
    /// Whether the usual date of the first message gave its place to the floating one.
    pub(super) fn date_floats(&self, index: usize) -> bool {
        // The list can not be asked while it is drawn.
        self.floating.get() == Some(index)
    }

    /// By `enumerateDates`, it is pushed out by the next day.
    pub(super) fn scroll_date(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let top = self.messages.logical_scroll_top();
        self.floating.set((top.offset_in_item > px(0.)).then_some(top.item_ix));
        let row = self.visible.get(top.item_ix)?;
        let mut state = self.scroll_date.borrow_mut();
        let state = &mut *state;
        let now = state.start.elapsed().as_millis() as u64;
        let chat = self.session.history.chat;
        if state.chat != chat {
            *state = ScrollDate { chat, start: state.start, ..Default::default() };
        }
        let place = (row.id, unscaled(top.offset_in_item));
        if state.top != Some(place) {
            let index = |id: i64| self.visible.iter().position(|row| row.id == id);
            match state.top.and_then(|(id, skip)| Some((index(id)?, skip))) {
                Some(before) if before < (top.item_ix, place.1) => {
                    let crossed = visuals::day(self.visible[before.0].timestamp) != visuals::day(row.timestamp);
                    state.date.moved(Some(place), crossed, now);
                }
                _ => state.date.scrolled(Some(place), now),
            }
            state.top = Some(place);
        }
        state.date.tick(now);
        let next = state.date.next(now);
        if next != state.timer {
            state.timer = next;
            if let Some(next) = next {
                cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_millis(next - now + 1)).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        let opacity = state.date.opacity(now);
        if opacity > 0. && opacity < 1. {
            widgets::again();
        }
        // The usual one is at its place.
        let new_day = top.item_ix.checked_sub(1).and_then(|i| self.visible.get(i))
            .is_none_or(|before| visuals::day(before.timestamp) != visuals::day(row.timestamp));
        if opacity == 0. || row.timestamp <= 0 || new_day && place.1 <= 0. {
            return None;
        }
        let today = visuals::day(row.timestamp);
        let list = self.messages.viewport_bounds();
        let own = height(st::msgServiceFont) + st::msgServicePadding.top + st::msgServicePadding.bottom;
        let next = (top.item_ix + 1..self.visible.len())
            .take_while(|&i| self.messages.bounds_for_item(i).is_some_and(|b| b.top() < list.top() + px(2. * own + st::msgServiceMargin.top)))
            .find(|&i| visuals::day(self.visible[i].timestamp) != today)
            .and_then(|i| self.messages.bounds_for_item(i));
        let y = next.map_or(st::msgServiceMargin.top, |b| (unscaled(b.top() - list.top()) - own).min(st::msgServiceMargin.top));
        Some(
            div()
                .absolute()
                .top(px(y))
                .left_0()
                .w(px(super::message::middle(width)))
                .flex()
                .justify_center()
                .opacity(opacity)
                .child(self.date_pill(row.timestamp, ("floating-day", 0), cx.weak_entity()).occlude()),
        )
    }
}

/// `kSelectedCopyReplyPreviewLimit`.
fn cut_quote(text: &str) -> String {
    const LIMIT: usize = 64;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= LIMIT {
        return line;
    }
    let cut: String = line.chars().take(LIMIT).collect();
    format!("{}…", cut.trim_end())
}

fn many(count: usize, words: [&'static str; 3]) -> &'static str {
    match (count % 10, count % 100) {
        (_, 11..=14) => words[2],
        (1, _) => words[0],
        (2..=4, _) => words[1],
        _ => words[2],
    }
}

/// By `SelectedCopyMediaLabel` and `SelectedCopyAlbumLabel`.
fn media_label(kind: Kind, count: usize, english: bool, body: &str, labeled: bool) -> String {
    let (ru, en) = match kind {
        Kind::Photo => (["фотография", "фотографии", "фотографий"], "photos"),
        Kind::Video => (["видео", "видео", "видео"], "videos"),
        Kind::Audio => (["аудиофайл", "аудиофайла", "аудиофайлов"], "audio files"),
        _ => (["файл", "файла", "файлов"], "files"),
    };
    if count > 1 {
        return if english { format!("{count} {en}") } else { format!("{count} {}", many(count, ru)) };
    }
    if labeled && !body.is_empty() {
        return body.to_owned();
    }
    match (kind, english) {
        (Kind::Photo, false) => "Фотография",
        (Kind::Photo, true) => "Photo",
        (Kind::Video, false) => "Видео",
        (Kind::Video, true) => "Video",
        (Kind::Animation, _) => "GIF",
        (Kind::Audio, false) => "Аудиофайл",
        (Kind::Audio, true) => "Audio file",
        (_, false) => "Файл",
        (_, true) => "File",
    }
    .to_owned()
}

/// Checked together with the window.
pub(super) fn check() {
    let rows = [(1, Some((0., 10.))), (2, Some((20., 30.))), (3, Some((40., 50.))), (4, None)];
    assert_eq!(dragged(&rows, 1, 5., 45.), [1, 2, 3]);
    assert_eq!(dragged(&rows, 3, 45., 5.), [3, 2, 1]);
    assert_eq!(dragged(&rows, 2, 25., 28.), [2]);
    assert_eq!(dragged(&rows, 1, 5., 35.), [1, 2]);
    assert_eq!(dragged(&rows, 1, 5., 99.), [1, 2, 3]);
    assert!(dragged(&rows, 9, 5., 99.).is_empty());
    assert_eq!(many(1, ["а", "б", "в"]), "а");
    assert_eq!(many(12, ["а", "б", "в"]), "в");
    assert_eq!(many(23, ["а", "б", "в"]), "б");
    assert_eq!(cut_quote(&"д".repeat(70)).chars().count(), 65);
}

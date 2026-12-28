//! Calendar "jump to date" view, by `ui/boxes/calendar_box.cpp`.

use super::calendar_math::*;
use super::original::*;
use super::popups::{Body, Popup};
use super::*;
use gpui::{AnyElement, ScrollWheelEvent};
use komaru_style as st;

pub(super) struct Calendar {
    pub month: Month,
    pub chosen: Date,
    pub first: Date,
    pub last: Date,
}

fn arrow(
    id: &'static str,
    button: st::IconButton,
    disabled: st::Icon,
    enabled: bool,
    back: bool,
    cx: &mut Context<LiveWindow>,
) -> AnyElement {
    if enabled {
        return icon_button(id, button)
            .on_click(cx.listener(move |v, _, _, cx| v.turn_calendar(back, cx)))
            .into_any_element();
    }
    let (width, height) = icon_size(disabled);
    let place = |pos: f32, full: f32, size: f32| {
        px(if pos < 0. { ((full - size) / 2.).floor() } else { pos })
    };
    div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .w(px(button.width))
        .h(px(button.height))
        .child(
            div()
                .absolute()
                .left(place(button.iconPosition.x, button.width, width))
                .top(place(button.iconPosition.y, button.height, height))
                .child(glyph(disabled)),
        )
        .into_any_element()
}

/// When a day starts here.
fn day_start(date: Date) -> i64 {
    let wanted = date.days() * 86_400;
    let mut time = wanted;
    // The clock can be moved near to it.
    for _ in 0..3 {
        let own = Date::parse(&visuals::day(time)).map_or(date, |own| own).days() * 86_400;
        let clock = visuals::time(time);
        let (hours, minutes) = clock.split_once(':').unwrap_or_default();
        let seconds = hours.parse::<i64>().unwrap_or(0) * 3600 + minutes.parse::<i64>().unwrap_or(0) * 60;
        let shift = wanted - own - seconds;
        time += shift;
        if shift == 0 {
            break;
        }
    }
    time
}

impl LiveWindow {
    /// By `SessionController::showCalendar`.
    pub(super) fn open_calendar(&mut self, timestamp: i64, cx: &mut Context<Self>) {
        // Telegram was launched in August 2013 :)
        const LAUNCH: Date = Date { year: 2013, month: 8, day: 1 };
        let day = |timestamp: i64| Date::parse(&visuals::day(timestamp));
        let Some(chosen) = day(timestamp) else { return };
        let history = &self.session.history;
        if history.topic != 0 || self.popup.is_some() {
            return;
        }
        let first = self.visible.first().filter(|_| history.end).and_then(|row| day(row.timestamp)).unwrap_or(LAUNCH);
        let last = if history.has_newer { None } else { self.visible.last().and_then(|row| day(row.timestamp)) };
        let last = last.or_else(|| day(visuals::unix_now())).unwrap_or(chosen).max(chosen);
        let calendar = Calendar { month: Month { year: chosen.year, month: chosen.month }, chosen, first: first.min(chosen), last };
        self.show_popup(Popup { body: Body::Calendar(calendar), ..Default::default() }, cx);
    }

    fn turn_calendar(&mut self, back: bool, cx: &mut Context<Self>) {
        if let Some(Popup { body: Body::Calendar(calendar), .. }) = &mut self.popup
            && can_go(calendar.month, calendar.first, calendar.last)[usize::from(!back)]
        {
            calendar.month = if back { calendar.month.previous() } else { calendar.month.next() };
            cx.notify();
        }
    }

    fn pick_day(&mut self, date: Date, cx: &mut Context<Self>) {
        self.close_popup(cx);
        self.session.jump_to_day(day_start(date), day_start(Date::from_days(date.days() + 1)));
        self.refresh(cx);
    }

    /// The inside of the window, without the title of the box and its buttons.
    pub(super) fn calendar_body(&self, calendar: &Calendar, cx: &mut Context<Self>) -> AnyElement {
        let sizes = st::defaultCalendarSizes;
        let english = self.preferences.english;
        let [can_back, can_forward] = can_go(calendar.month, calendar.first, calendar.last);
        let days = cells(calendar.month, calendar.first, calendar.last);
        let names = if english {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        } else {
            ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
        };

        let header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(st::calendarTitleHeight))
            .pl(px(sizes.padding.left + (sizes.cellSize.width - 20.) / 2.))
            .pr(px(sizes.padding.right))
            .child(
                line(st::calendarTitleFont)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .text_color(color(st::boxTitleFg))
                    .child(elided(calendar.month.title(english))),
            )
            .child(arrow(
                "calendar-prev",
                st::calendarPrevious,
                st::calendarPreviousDisabled,
                can_back,
                true,
                cx,
            ))
            .child(arrow(
                "calendar-next",
                st::calendarNext,
                st::calendarNextDisabled,
                can_forward,
                false,
                cx,
            ));

        let weekdays = div()
            .flex()
            .flex_shrink_0()
            .h(px(sizes.daysHeight))
            .pl(px(sizes.padding.left))
            .pr(px(sizes.padding.right))
            .children(names.into_iter().map(|name| {
                div()
                    .flex()
                    .flex_shrink_0()
                    .justify_center()
                    .items_start()
                    .w(px(sizes.cellSize.width))
                    .h(px(sizes.daysHeight))
                    .child(
                        line(st::calendarDaysFont)
                            .text_color(color(st::calendarDaysFg))
                            .child(name),
                    )
            }));

        let grid = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .h(px(sizes.padding.top + 6. * sizes.cellSize.height + sizes.padding.bottom))
            .pt(px(sizes.padding.top))
            .pb(px(sizes.padding.bottom))
            .pl(px(sizes.padding.left))
            .pr(px(sizes.padding.right))
            .children(days.chunks(7).enumerate().map(|(row, week)| {
                div()
                    .flex()
                    .flex_shrink_0()
                    .h(px(sizes.cellSize.height))
                    .children(week.iter().copied().enumerate().map(|(col, cell)| {
                        let chosen = cell.date == calendar.chosen;
                        let fg = if chosen {
                            if cell.outside {
                                st::windowSubTextFg
                            } else {
                                st::dialogsNameFgActive
                            }
                        } else if !cell.enabled || cell.outside {
                            st::windowSubTextFg
                        } else {
                            st::windowFg
                        };
                        let id = ("calendar-day", row * 7 + col);
                        let inner = div()
                            .id(id)
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(sizes.cellInner))
                            .rounded_full()
                            .when(chosen, |s| {
                                s.bg(color(if cell.outside {
                                    st::windowBgOver
                                } else {
                                    st::dialogsBgActive
                                }))
                            })
                            .when(cell.enabled, |s| {
                                let date = cell.date;
                                s.cursor_pointer()
                                    .when(!chosen, |s| s.hover(|s| s.bg(color(st::windowBgOver))))
                                    .child(widgets::ripple(
                                        id,
                                        sizes.cellInner / 2.,
                                        st::calendarPrevious.ripple.color,
                                    ))
                                    .on_click(cx.listener(move |v, _, _, cx| v.pick_day(date, cx)))
                            })
                            .child(
                                line(st::calendarDaysFont)
                                    .text_color(color(fg))
                                    .child(cell.date.day.to_string()),
                            );
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .w(px(sizes.cellSize.width))
                            .h(px(sizes.cellSize.height))
                            .child(inner)
                    }))
            }));

        div()
            .id("calendar-body")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(sizes.width))
            .on_scroll_wheel(cx.listener(move |v, event: &ScrollWheelEvent, window, cx| {
                let y = f32::from(event.delta.pixel_delta(window.line_height()).y);
                if y > 0. && can_back {
                    v.turn_calendar(true, cx);
                } else if y < 0. && can_forward {
                    v.turn_calendar(false, cx);
                }
            }))
            .child(header)
            .child(weekdays)
            .child(grid)
            .into_any_element()
    }
}

/// Checked together with the window.
pub(super) fn check() {
    for days in [0, 100, 16_000, 20_449, 20_600] {
        let date = Date::from_days(days);
        let start = day_start(date);
        if start > 0 {
            assert_eq!(Date::parse(&visuals::day(start)), Some(date));
            assert_eq!(Date::parse(&visuals::day(start - 60)), Some(Date::from_days(days - 1)));
        }
    }
}

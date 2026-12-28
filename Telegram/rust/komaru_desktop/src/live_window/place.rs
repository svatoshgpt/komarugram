//! Places in messages, by `history/view/media/history_view_location.cpp`.

use super::message::{Side, natural_width};
use super::original::*;
use super::visuals::unix_now;
use super::*;
use gpui::{WeakEntity, point};
use komaru_desktop::telegram::{Mark, PlaceNote, Row};
use komaru_style as st;

/// Texts under the map: the title, the second line and its color.
pub(super) struct Words {
    title: String,
    about: String,
    live: Option<(String, f32)>,
}

impl Words {
    /// The time of the message gives its place to the time that is left.
    pub(super) fn is_live(&self) -> bool {
        self.live.is_some()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.title.is_empty() && self.about.is_empty()
    }
}

pub(super) fn map_size(limit: f32) -> (f32, f32) {
    let width = st::locationSize.width.min(limit).max(st::minPhotoSize);
    (width, (st::locationSize.height * width / st::locationSize.width).round())
}

impl LiveWindow {
    pub(super) fn place_words(&self, row: &Row, place: &PlaceNote) -> Words {
        let p = self.preferences;
        let now = unix_now();
        let Some(live) = place.left(row.timestamp, now) else {
            return Words { title: place.title.clone(), about: place.address.clone(), live: None };
        };
        let minutes = (now - row.changed.max(row.timestamp)).max(0) / 60;
        let about = match (minutes, p.english) {
            (0, _) => p.text("обновлено только что", "updated just now").to_owned(),
            (1..60, false) => format!("обновлено {} назад", top_bar::plural(minutes, ["минуту", "минуты", "минут"])),
            (1..60, true) => format!("updated {minutes} minutes ago"),
            (60..720, false) => format!("обновлено {} назад", top_bar::plural(minutes / 60, ["час", "часа", "часов"])),
            (60..720, true) => format!("updated {} hours ago", minutes / 60),
            _ => format!("{} {} {}", p.text("обновлено", "updated"), visuals::day(row.changed), visuals::time(row.changed)),
        };
        Words { title: p.text("Трансляция геопозиции", "Live Location").into(), about, live: Some(live) }
    }

    pub(super) fn place_map(&self, row: &Row, place: &PlaceNote, size: (f32, f32), corners: [f32; 4], view: WeakEntity<Self>) -> gpui::Stateful<Div> {
        let map = self.session.map_of(place);
        let url = place.url();
        let middle = (size.0 / 2., size.1 / 2.);
        let pin = if place.live > 0 {
            let (radius, tail) = (st::historyMapPinRadius, st::historyMapPinTailHeight);
            let (dot, stroke) = (st::historyMapPinDotRadius, st::historyMapPinDotStroke);
            let half = st::historyMapPinTailHalfWidth;
            let photo = st::historyMapPinUserpicSize;
            let tip = gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                let mut path = gpui::PathBuilder::fill();
                path.move_to(bounds.origin);
                path.line_to(bounds.top_right());
                path.line_to(point(bounds.center().x, bounds.bottom()));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color(st::mapPointDot));
                }
            });
            // The tail begins where it touches the circle.
            let inside = radius - (radius * radius - half * half).max(0.).sqrt();
            let whole = 2. * (dot + stroke);
            div()
                .child(div().absolute().left(px(middle.0 - half)).top(px(middle.1 - tail - inside)).child(tip.w(px(2. * half)).h(px(tail + inside))))
                .child(
                    div().absolute().left(px(middle.0 - radius)).top(px(middle.1 - tail - 2. * radius)).size(px(2. * radius)).rounded_full()
                        .bg(color(st::mapPointDot)).flex().items_center().justify_center()
                        .children(message::sender(row).map(|peer| self.userpic(peer, photo))),
                )
                .child(
                    div().absolute().left(px(middle.0 - whole / 2.)).top(px(middle.1)).size(px(whole)).rounded_full().bg(color(st::mapPointDot))
                        .flex().items_center().justify_center().child(div().size(px(2. * dot)).rounded_full().bg(color(st::mapPointDrop))),
                )
        } else {
            let mark = |icon: st::Icon| {
                let (wide, tall) = icon_size(icon);
                div().absolute().left(px(((size.0 - wide) / 2.).floor())).top(px((middle.1 - tall).floor())).child(glyph(icon))
            };
            div().child(mark(st::historyMapPoint)).child(mark(st::historyMapPointInner))
        };
        let _ = view;
        div()
            .id(("place", row.id as u64))
            .relative()
            .flex_shrink_0()
            .w(px(size.0))
            .h(px(size.1))
            .cursor_pointer()
            .children(map.map(|map| self.viewer.picture(map.id, None, corners, true)))
            .children(map.and_then(|map| self.viewer.sharp(map, size, corners)))
            .child(pin.absolute().inset_0())
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
    }

    pub(super) fn place_text(&self, words: &Words, side: Side, full: f32, info: f32, window: &Window) -> Div {
        let (title, about) = (st::webPageTitleFont, st::webPageDescriptionFont);
        let marks = |text: &str| vec![(0..text.len(), Mark::Bold)];
        let ring = words.live.as_ref().map(|(left, part)| {
            let (fg, part) = (color(side.name), *part);
            let round = gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                let radius = bounds.size.width / 2.;
                let mut arc = |part: f32, fg: gpui::Hsla| {
                    let count = (part * 90.).ceil().max(2.) as usize;
                    let mut path = gpui::PathBuilder::stroke(px(2.));
                    for i in 0..=count {
                        // From the top against the clock.
                        let angle = (0.25 + part * i as f32 / count as f32) * std::f32::consts::TAU;
                        let to = bounds.center() + point(radius * angle.cos(), radius * -angle.sin());
                        if i == 0 { path.move_to(to) } else { path.line_to(to) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, fg);
                    }
                };
                /// By `kLiveElapsedPartOpacity`.
                const PAST: f32 = 0.2;
                arc(1., gpui::Hsla::from(fg).opacity(PAST));
                if part > 1. / 360. {
                    arc(part, fg.into());
                }
            });
            div().relative().flex_shrink_0().size(px(st::liveLocationRemainingSize)).flex().items_center().justify_center()
                .child(round.absolute().size_full()).child(line(st::semiboldFont).text_color(fg).child(left.clone()))
        });
        let (last, bold) = if words.about.is_empty() { (&words.title, true) } else { (&words.about, false) };
        let wide = natural_width(window, last, &if bold { marks(last) } else { vec![] }, real_size(title.size));
        let clash = ring.is_none() && wide + info > full;
        div()
            .flex()
            .justify_between()
            .items_center()
            .when(clash, |s| s.pb(px(height(st::msgDateFont))))
            .child(
                div().flex().flex_col().flex_1().min_w_0()
                    .when(!words.title.is_empty(), |s| {
                        s.child(div().text_size(px(real_size(title.size))).line_height(px(height(title))).font_weight(bold_weight())
                            .text_color(color(side.text)).line_clamp(2).child(words.title.clone()))
                    })
                    .when(!words.about.is_empty(), |s| {
                        let fg = if words.live.is_some() { side.date } else { side.text };
                        s.child(div().text_size(px(real_size(about.size))).line_height(px(height(about))).text_color(color(fg))
                            .line_clamp(3).child(words.about.clone()))
                    }),
            )
            .children(ring)
    }
}

fn bold_weight() -> gpui::FontWeight {
    original::bold()
}

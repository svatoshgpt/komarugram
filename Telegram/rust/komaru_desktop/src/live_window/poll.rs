//! Polls in messages, by `history/view/media/history_view_poll.cpp`.

use super::message::{NAMES, Side, shown_text, natural_width, sender};
use super::original::*;
use super::visuals::unix_now;
use super::popups::{Body, Popup};
use super::*;
use gpui::{AnyElement, WeakEntity};
use super::fireworks::{Fireworks, Shape};
use komaru_desktop::telegram::{Mark, Peer, Poll, PollOption, Refusal, Row};
use komaru_style as st;
use poll_math::{closes, percents};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

/// What was done with a poll here and is not known to the server.
#[derive(Default)]
pub(super) struct Choice {
    places: BTreeSet<i64>,
    /// The author looks at the votes without a vote.
    results: bool,
    explained: bool,
    voted: bool,
    /// For a right answer, with the time of its start.
    fireworks: Option<(std::rc::Rc<RefCell<Fireworks>>, Instant)>,
}

impl Choice {
    fn start_fireworks(&mut self, wait: Duration) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        self.fireworks = Some((std::rc::Rc::new(RefCell::new(Fireworks::new(now.as_nanos() as u64))), Instant::now() + wait));
    }
}

/// Bars that go to their places.
struct Bars {
    shown: bool,
    to: Vec<(f32, i64)>,
    from: Vec<f32>,
    /// Votes have appeared, not only changed.
    fresh: bool,
    since: Option<Instant>,
    seen: Instant,
}

thread_local! {
    static BARS: RefCell<HashMap<(i64, i64), Bars>> = RefCell::default();
}

/// Lines of a text and the width of the last of them.
fn lines(window: &Window, row: &Row, size: f32, width: f32) -> (usize, f32) {
    let (text, runs) = shown_text(window, &row.body, &row.marks, size);
    let lines = window.text_system().shape_text(text.into(), px(size), &runs, Some(px(width)), None);
    let (mut count, mut last) = (0, 0.);
    for line in lines.into_iter().flatten() {
        count += line.wrap_boundaries().len() + 1;
        let start = line.wrap_boundaries().last().map_or(gpui::px(0.), |end| {
            line.unwrapped_layout.runs[end.run_ix].glyphs[end.glyph_ix].position.x
        });
        last = unscaled(line.unwrapped_layout.width - start);
    }
    (count.max(1), last)
}

/// Where the parts of one option stand, by `countAnswerGeometry`.
struct Place {
    height: f32,
    text_top: f32,
    media_top: f32,
    bar_top: f32,
    votes_top: f32,
}

fn place(text: f32, media: f32, extra: f32, shown: bool) -> Place {
    let padding = if media > 0. { st::historyPollAnswerPadding } else { st::historyPollAnswerPaddingNoMedia };
    let percent = height(st::historyPollPercentFont);
    let (bar, choice) = (st::historyPollFillingHeight, icon_size(st::historyPollChoiceRight).1);
    let many = text > percent;
    let filling = if shown && (media > 0. || many || extra > 0.) {
        text.max(percent) + extra + st::historyPollFillingTop + ((bar + choice) / 2.).floor()
    } else {
        0.
    };
    let text_top = padding.top + ((media - text) / 2.).floor().max(0.);
    let media_top = text_top + ((text - media) / 2.).floor();
    let content = if many || extra > 0. { text + extra } else { text };
    Place {
        height: (text_top + text.max(filling)).max(media_top + media) + padding.bottom,
        text_top,
        media_top,
        bar_top: text_top + percent.max(content) + st::historyPollFillingTop,
        votes_top: text_top + if many || extra > 0. { text - if extra > 0. { 0. } else { height(st::normalFont) } } else { 0. },
    }
}

impl LiveWindow {
    fn poll_shows(&self, row: &Row, poll: &Poll) -> bool {
        poll.shows_votes() || self.polls.get(&row.id).is_some_and(|own| own.results)
    }

    fn votes_text(&self, poll: &Poll, count: i64) -> String {
        let p = self.preferences;
        let (ru, en) = if poll.quiz {
            (["ответ", "ответа", "ответов"], ["answer", "answers"])
        } else {
            (["голос", "голоса", "голосов"], ["vote", "votes"])
        };
        match (count, p.english) {
            (0, true) => format!("No {}", en[1]),
            (0, false) => format!("Нет {}", ru[2]),
            (_, true) => format!("{} {}", top_bar::spaced(count), en[usize::from(count != 1)]),
            (_, false) => top_bar::plural(count, ru),
        }
    }

    /// The width without the paddings of the bubble when nothing limits it.
    pub(super) fn poll_width(&self, poll: &Poll, window: &Window) -> f32 {
        let size = self.text_size();
        let wide = |row: &Row| natural_width(window, &row.body, &row.marks, size) + 2.;
        let media = if poll.options.iter().any(|option| option.picture.is_some()) { option_media() + 2. * st::historyPollPercentSkip } else { 0. };
        let padding = st::historyPollAnswerPadding;
        let options = poll.options.iter().map(|option| wide(&option.words) + padding.left + padding.right + media);
        let texts = [Some(&poll.question), poll.about.as_ref()].into_iter().flatten().map(|row| wide(row));
        let least = st::msgFileMinWidth - st::msgPadding.left - st::msgPadding.right;
        let picture = poll.picture.as_ref().map(|media| fit_picture(media.width));
        options.chain(texts).chain(picture).fold(least, f32::max)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn poll_block(
        &self,
        row: &Row,
        poll: &Poll,
        side: Side,
        inner: f32,
        headed: bool,
        info: f32,
        window: &Window,
        view: WeakEntity<Self>,
    ) -> Div {
        let p = self.preferences;
        let shown = self.poll_shows(row, poll);
        let choice = self.polls.get(&row.id);
        let words = |own: &Row| self.message_text(own, side, 0., view.clone(), window);
        let subtitle = match (poll.closed, poll.quiz, poll.anonymous) {
            (true, ..) => p.text("Опрос завершён", "Final results"),
            (_, true, true) => p.text("Анонимная викторина", "Anonymous Quiz"),
            (_, true, false) => p.text("Викторина", "Quiz"),
            (_, false, true) => p.text("Анонимный опрос", "Anonymous Poll"),
            (_, false, false) => p.text("Опрос", "Poll"),
        };
        let explained = choice.is_some_and(|own| own.explained);
        let explanation = poll.explanation.as_ref().filter(|_| shown);
        let id = row.id;
        let size = st::historyPollRecentVoterSize;
        let recent = (!poll.recent.is_empty()).then(|| {
            let list: Vec<_> = poll.recent.iter().take(3).collect();
            let width = size + (list.len() - 1) as f32 * st::historyPollRecentVoterSkip;
            div().relative().flex_shrink_0().ml(px(st::historyPollRecentVotersSkip)).w(px(width)).h(px(size))
                .children(list.into_iter().enumerate().rev().map(|(i, peer)| {
                    let line = st::lineWidth;
                    div().absolute().left(px(i as f32 * st::historyPollRecentVoterSkip - line)).top(px(-line)).p(px(line))
                        .rounded_full().bg(color(side.bg)).child(self.userpic(*peer, size))
                }))
        });
        let bulb = explanation.filter(|_| !explained).map(|_| {
            let icon = if row.outgoing { st::historyQuizExplainOut } else { st::historyQuizExplainIn };
            let view = view.clone();
            div().id(("poll-explain", id as u64)).ml_auto().flex_shrink_0().cursor_pointer().child(glyph(icon)).on_click(move |_, _, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |v, cx| {
                    v.polls.entry(id).or_default().explained = true;
                    v.refresh(cx);
                });
            })
        });
        let top = st::historyPollQuestionTop - if headed { st::msgFileTopMinus } else { 0. };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(inner))
            .when(poll.picture.is_none(), |s| s.pt(px(top)))
            .children(poll.picture.as_ref().map(|media| {
                let high = picture_height(media, inner);
                let corners = [st::roundRadiusLarge; 4];
                div().relative().flex_shrink_0().w(px(inner)).h(px(high)).mt(px(top)).mb(px(st::historyPollMediaSkip))
                    .child(self.viewer.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), corners, true))
                    .children(self.viewer.sharp(media, (inner, high), corners))
            }))
            .children(poll.about.as_ref().map(|about| div().flex_shrink_0().pb(px(st::historyPollDescriptionSkip)).child(words(about))))
            .children(explanation.filter(|_| explained).map(|text| {
                div().flex_shrink_0().pb(px(st::historyPollExplanationSkip)).child(self.explanation(row, text, side, view.clone(), window))
            }))
            .child(div().flex_shrink_0().child(words(&poll.question)))
            .child(
                line(st::msgDateFont).flex().flex_shrink_0().items_center().mt(px(st::historyPollSubtitleSkip)).mb(px(st::historyPollAnswersSkip))
                    .text_color(color(side.date)).child(subtitle).children(recent).children(bulb),
            )
            .children(self.poll_options(row, poll, side, inner, shown, window, view.clone()))
            .child(self.poll_footer(row, poll, side, inner, shown, info, window, view.clone()))
    }

    fn explanation(&self, row: &Row, text: &Row, side: Side, view: WeakEntity<Self>, window: &Window) -> Div {
        let padding = st::historyPagePreview.padding;
        let accent = match sender(row) {
            Some(author) if !row.outgoing => NAMES[self.session.peer_color(author)],
            _ => side.name,
        };
        let (id, place, cross) = (row.id, st::historyPollExplanationCloseSize, st::historyPollExplanationCloseIconSize);
        let fg = color(accent);
        let mark = gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
            for down in [true, false] {
                let (from, to) = if down { (bounds.origin, bounds.bottom_right()) } else { (bounds.bottom_left(), bounds.top_right()) };
                let mut path = gpui::PathBuilder::stroke(px(st::historyPollExplanationCloseStroke));
                path.move_to(from);
                path.line_to(to);
                if let Ok(path) = path.build() {
                    window.paint_path(path, fg);
                }
            }
        });
        let close = view.clone();
        div().relative().flex().flex_col().rounded(px(5.)).overflow_hidden().bg(gpui::Hsla::from(fg).opacity(0.12))
            .pl(px(padding.left)).pr(px(padding.right)).pt(px(padding.top)).pb(px(padding.bottom))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(fg))
            .child(
                line(st::semiboldFont).flex().justify_between().text_color(fg).mb(px(st::historyPollExplanationTitleSkip))
                    .child(self.preferences.text("Пояснение", "Explanation"))
                    .child(
                        div().id(("poll-unexplain", id as u64)).w(px(place)).flex().items_center().justify_center().cursor_pointer()
                            .child(mark.size(px(cross))).on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let _ = close.update(cx, |v, cx| {
                                    v.polls.entry(id).or_default().explained = false;
                                    v.refresh(cx);
                                });
                            }),
                    ),
            )
            .child(self.message_text(text, side, 0., view, window))
    }

    /// How far votes have appeared and the bars of now.
    fn poll_bars(&self, row: &Row, poll: &Poll, shown: bool, to: Vec<(f32, i64)>) -> (f32, Vec<f32>) {
        let still = self.preferences.no_animations;
        BARS.with_borrow_mut(|known| {
            let now = Instant::now();
            known.retain(|_, bars| now.duration_since(bars.seen) < Duration::from_secs(60));
            let bars = known.entry((row.id, poll.id)).or_insert_with(|| Bars {
                shown, to: to.clone(), from: vec![0.; to.len()], fresh: false, since: None, seen: now,
            });
            bars.seen = now;
            let part = |bars: &Bars| bars.since.map_or(1., |since| {
                (since.elapsed().as_secs_f32() * 1000. / st::historyPollDuration as f32).min(1.)
            });
            let current = |bars: &Bars| -> Vec<f32> {
                let part = widgets::circ(part(bars));
                bars.from.iter().zip(&bars.to).map(|(from, (to, _))| from + (to - from) * part).collect()
            };
            if bars.shown != shown || bars.to != to {
                let from = if bars.shown && shown && bars.to.len() == to.len() { current(bars) } else { vec![0.; to.len()] };
                *bars = Bars { shown, fresh: bars.shown != shown, to, from, since: (!still).then_some(now), seen: now };
            }
            let part = part(bars);
            if part < 1. {
                widgets::again();
            }
            (if bars.fresh { part } else { 1. }, current(bars))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn poll_options(
        &self,
        row: &Row,
        poll: &Poll,
        side: Side,
        inner: f32,
        shown: bool,
        window: &Window,
        view: WeakEntity<Self>,
    ) -> Vec<AnyElement> {
        let votes: Vec<i64> = poll.options.iter().map(|option| option.votes).collect();
        let shares = percents(&votes, poll.total);
        let (part, bars) = self.poll_bars(row, poll, shown, shares.iter().map(|share| *share as f32 / 100.).zip(votes).collect());
        let left = st::historyPollAnswerPadding.left;
        let size = self.text_size();
        let step = if self.preferences.large_text { 24. } else { height(st::msgFont) };
        let media = if poll.options.iter().any(|option| option.picture.is_some()) { option_media() + 2. * st::historyPollPercentSkip } else { 0. };
        let width = (inner - left - st::historyPollAnswerPadding.right - media).max(1.);
        let chosen = self.polls.get(&row.id).map(|own| &own.places);
        poll.options.iter().enumerate().map(|(i, option)| {
            let (count, last) = lines(window, &option.words, size, width);
            let voters = option.recent.len().min(3) as f32;
            let small = st::historyPollAnswerUserpics;
            let pictures = if voters > 0. { small.size + (voters - 1.) * (small.size - small.shift) + st::historyPollAnswerUserpicsSkip } else { 0. };
            let number = top_bar::spaced(option.votes);
            let number_width = natural_width(window, &number, &vec![], real_size(st::normalFont.size));
            let any = shown && option.votes > 0;
            let taken = number_width + pictures + st::historyPollFillingRight + st::historyPollPercentSkip;
            let extra = if any && last + taken > width { height(st::normalFont) } else { 0. };
            let place = place(count as f32 * step, option.picture.as_ref().map_or(0., |_| option_media()), extra, shown);
            let selected = chosen.is_some_and(|places| places.contains(&option.place));
            let (id, own) = (row.id, option.place);
            let percent = format!("{}%", (bars.get(i).copied().unwrap_or(0.) * 100.).round());
            let press = view.clone();
            div()
                .id(gpui::SharedString::from(format!("poll-{id}-{own}")))
                .relative()
                .flex_shrink_0()
                .w(px(inner))
                .h(px(place.height))
                .cursor_pointer()
                .child(
                    div().absolute().left(px(-st::msgPadding.left)).right(px(-st::msgPadding.right)).top_0().bottom_0()
                        .opacity(st::historyPollRippleOpacity as f32)
                        .child(widgets::ripple(("poll-option", id, own), 0., side.wave[1])),
                )
                .when(!shown || part < 1., |s| {
                    s.child(div().absolute().left_0().top(px(place.text_top)).opacity(if shown { 1. - part } else { 1. })
                        .child(self.poll_mark(row, poll, option, selected, side)))
                })
                .when(shown, |s| {
                    s.child(
                        line(st::historyPollPercentFont).absolute().left_0().w(px(left - st::historyPollPercentSkip)).flex().justify_end()
                            .top(px(place.text_top + st::historyPollPercentTop)).opacity(part).text_color(color(side.text))
                            .whitespace_nowrap().child(percent),
                    )
                    .child(self.poll_bar(row, poll, option, side, (width - st::historyPollFillingRight).max(1.), bars.get(i).copied().unwrap_or(0.))
                        .top(px(place.bar_top)).opacity(part.sqrt()))
                })
                .when(any, |s| {
                    s.child(
                        line(st::normalFont).absolute().flex().items_center().right(px(media + st::historyPollFillingRight)).top(px(place.votes_top))
                            .opacity(part).text_color(color(side.date)).child(number)
                            .when(voters > 0., |s| {
                                s.child(div().flex().ml(px(st::historyPollAnswerUserpicsSkip)).children(option.recent.iter().take(3).enumerate().map(|(i, peer)| {
                                    let stroke = st::lineWidth;
                                    div().rounded_full().bg(color(side.bg)).p(px(stroke)).m(px(-stroke))
                                        .when(i > 0, |s| s.ml(px(-small.shift - stroke))).child(self.userpic(*peer, small.size))
                                })))
                            }),
                    )
                })
                .children(option.picture.as_ref().map(|picture| {
                    let (size, corners) = (option_media(), [st::historyPollAnswerThumbRadius; 4]);
                    div().absolute().right(px(st::historyPollAnswerPadding.right)).top(px(place.media_top)).size(px(size))
                        .child(self.viewer.picture(picture.thumb.unwrap_or(-picture.id), picture.mini.clone(), corners, true))
                }))
                .child(div().absolute().left(px(left)).top(px(place.text_top)).w(px(width)).child(self.message_text(&option.words, side, 0., view.clone(), window)))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = press.update(cx, |v, cx| v.press_option(id, own, cx));
                })
                .into_any_element()
        }).collect()
    }

    /// The circle or the square before an option, by `paintRadio`.
    fn poll_mark(&self, row: &Row, poll: &Poll, option: &PollOption, selected: bool, side: Side) -> Div {
        let radio = st::historyPollRadio;
        let size = radio.diameter;
        if option.sending {
            return div().child(spinner(st::historyPollRadialAnimation, size));
        }
        let on = option.chosen || selected;
        let radius = if poll.multiple { px(st::historyPollCheckboxRadius) } else { px(size / 2.) };
        let base = div().size(px(size)).rounded(radius).flex().items_center().justify_center();
        if on {
            let (bg, icon) = if row.outgoing {
                (st::msgFileThumbLinkOutFg, st::historyPollOutChosen)
            } else {
                (st::msgFileThumbLinkInFg, st::historyPollInChosen)
            };
            return base.bg(color(bg)).child(glyph(icon));
        }
        base.border(px(radio.thickness)).border_color(color(side.date)).opacity(st::historyPollRadioOpacity as f32)
            .hover(|s| s.opacity(st::historyPollRadioOpacityOver as f32))
    }

    /// The bar and the mark of the chosen one, by `paintFilling`.
    fn poll_bar(&self, row: &Row, poll: &Poll, option: &PollOption, side: Side, most: f32, share: f32) -> Div {
        let thick = st::historyPollFillingHeight;
        let radius = st::historyPollFillingRadius;
        let wrong = option.chosen && !option.correct;
        let right = option.chosen && option.correct && poll.quiz && !row.outgoing;
        let (fg, icon) = if wrong {
            (st::boxTextFgError, st::historyPollChoiceWrong)
        } else if right {
            (st::boxTextFgGood, st::historyPollChoiceRight)
        } else if row.outgoing {
            (side.file, st::historyPollOutChoiceRight)
        } else {
            (side.file, st::historyPollInChoiceRight)
        };
        let (wide, tall) = icon_size(icon);
        let left = st::historyPollAnswerPadding.left;
        let size = st::historyPollFillingMin + (most - st::historyPollFillingMin) * share;
        div().absolute().left_0().w(px(left + most)).h(px(thick))
            .child(div().absolute().left(px(left)).top_0().w(px(most)).h(px(thick)).rounded(px(radius))
                .bg(gpui::Hsla::from(color(fg)).opacity(st::historyPollFillingBgOpacity as f32)))
            .child(div().absolute().left(px(left)).top_0().w(px(size)).h(px(thick)).rounded(px(radius)).bg(color(fg)))
            .when(option.chosen || option.correct, |s| {
                let round = if poll.multiple { st::historyPollCheckboxRadius } else { tall / 2. };
                s.child(div().absolute().left(px(left - st::historyPollPercentSkip - wide)).top(px(-((tall - thick) / 2.).floor()))
                    .w(px(wide)).h(px(tall)).rounded(px(round)).bg(color(fg)).child(glyph(icon)))
            })
    }

    /// By `Poll::Footer`.
    #[allow(clippy::too_many_arguments)]
    fn poll_footer(
        &self,
        row: &Row,
        poll: &Poll,
        side: Side,
        inner: f32,
        shown: bool,
        info: f32,
        window: &Window,
        view: WeakEntity<Self>,
    ) -> Div {
        let p = self.preferences;
        let own = self.polls.get(&row.id);
        let picked = poll.can_vote() && own.is_some_and(|own| !own.places.is_empty());
        let results = own.is_some_and(|own| own.results);
        let author = row.outgoing && !poll.voted() && !poll.closed;
        let small = poll.anonymous && !poll.multiple && !(author && !picked && poll.total > 0);
        let timer = (!poll.closed && poll.closes > 0).then(|| closes(poll.closes - unix_now(), !poll.open, p.english)).flatten();
        if timer.is_some() {
            self.tick_poll();
        }
        let link = if row.outgoing { st::msgFileThumbLinkOutFg } else { st::msgFileThumbLinkInFg };
        let count = self.votes_text(poll, poll.total);
        // What it does, its text and whether it can be pressed.
        let passive = if poll.refusal.is_some() {
            true
        } else if poll.voted() && !shown {
            poll.anonymous
        } else if shown {
            poll.total == 0 || !poll.named
        } else {
            !poll.multiple
        };
        let (text, act) = if small {
            (count, None)
        } else if author && !results && !picked {
            if poll.total > 0 { (format!("{count} ›"), Some(Foot::Results)) } else { (count, None) }
        } else if results && author {
            (format!("‹ {}", p.text("Голосовать", "Vote")), Some(Foot::Back))
        } else if passive {
            (count, None)
        } else if shown || poll.voted() {
            let number = top_bar::spaced(poll.total);
            (if p.english { format!("View Votes ({number})") } else { format!("Результаты ({number})") }, poll.named.then_some(Foot::Voters))
        } else {
            (p.text("Голосовать", "Vote").to_owned(), Some(Foot::Send).filter(|_| picked))
        };
        let link_like = act.is_some() || !small && !passive && !author;
        let (font, fg) = if link_like && act.is_some() {
            (st::semiboldFont, link)
        } else if link_like {
            (st::semiboldFont, side.date)
        } else {
            (st::msgDateFont, side.date)
        };
        let wide = |text: &str, font: st::Font| {
            let marks = if font.bold { vec![(0..text.len(), Mark::Bold)] } else { vec![] };
            natural_width(window, text, &marks, real_size(font.size))
        };
        let step = height(st::msgDateFont);
        let clash = |width: f32| (inner + width) / 2. > inner - info;
        let folded = timer.as_ref().filter(|_| !link_like).map(|timer| format!("{text} · {timer}")).filter(|text| !clash(wide(text, st::msgDateFont)));
        let apart = timer.filter(|_| folded.is_none());
        let last = apart.as_deref().map_or_else(|| wide(folded.as_deref().unwrap_or(&text), font), |timer| wide(timer, st::msgDateFont));
        let under = if clash(last) { step } else { 0. };
        let (skip, before) = if small {
            (0., st::msgPadding.bottom)
        } else {
            (st::historyPollBottomButtonSkip, st::historyPollTotalVotesSkip + st::msgPadding.bottom + st::historyPollBottomButtonTop)
        };
        let after = if apart.is_some() { step } else { 0. };
        let id = row.id;
        div()
            .id(("poll-footer", id as u64))
            .relative()
            .flex_shrink_0()
            .w(px(inner))
            .h(px(st::historyPollTotalVotesSkip + skip + step + after + under + st::msgPadding.bottom))
            .child(
                line(font).absolute().left_0().right_0().top(px(before)).flex().justify_center().text_color(color(fg)).child(folded.unwrap_or(text)),
            )
            .children(apart.map(|timer| {
                line(st::msgDateFont).absolute().left_0().right_0().top(px(before + step)).flex().justify_center().text_color(color(side.date)).child(timer)
            }))
            .map(|s| {
                let press = act.map(|act| {
                    div()
                        .id(("poll-button", id as u64))
                        .absolute()
                        .left(px(-st::msgPadding.left))
                        .right(px(-st::msgPadding.right))
                        .top(px(st::historyPollTotalVotesSkip))
                        .bottom_0()
                        .cursor_pointer()
                        .child(div().size_full().opacity(st::historyPollRippleOpacity as f32).child(widgets::ripple(("poll-foot", id), 0., side.wave[1])))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let _ = view.update(cx, |v, cx| v.press_poll(id, act, cx));
                        })
                });
                div().relative().flex_shrink_0().child(s).children(press)
            })
    }

    /// The time before the end goes every second.
    fn tick_poll(&self) {
        thread_local!(static LAST: std::cell::Cell<i64> = const { std::cell::Cell::new(0) });
        let now = unix_now();
        if LAST.replace(now) != now {
            POLL_TICK.set(true);
        }
    }

    pub(super) fn poll_timer(&mut self, cx: &mut Context<Self>) {
        if POLL_TICK.replace(false) {
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = view.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    fn press_option(&mut self, message: i64, place: i64, cx: &mut Context<Self>) {
        let Some(row) = self.session.history.rows.get(&message).cloned() else { return };
        let Some(poll) = row.poll.as_ref() else { return };
        let p = self.preferences;
        if poll.can_vote() && !self.poll_shows(&row, poll) {
            let own = self.polls.entry(message).or_default();
            if poll.multiple {
                if !own.places.remove(&place) {
                    own.places.insert(place);
                }
                return cx.notify();
            }
            own.voted = self.session.vote(message, &[place]);
            return self.refresh(cx);
        }
        if let Some(refusal) = poll.refusal {
            let text = match refusal {
                Refusal::Later => p.text("Сейчас в этом опросе нельзя голосовать", "You can't vote in this poll now"),
                Refusal::Members => p.text("Голосовать могут только подписчики", "Only subscribers can vote in this poll"),
                Refusal::Countries => p.text("Этот опрос недоступен в вашей стране", "This poll is not available in your country"),
                Refusal::Other => p.text("Вы не можете голосовать в этом опросе", "You can't vote in this poll"),
            };
            return self.show_toast(text, cx);
        }
        if self.poll_shows(&row, poll)
            && let Some(option) = poll.options.iter().find(|option| option.place == place)
        {
            let text = self.votes_text(poll, option.votes);
            self.show_toast(text, cx);
        }
    }

    fn press_poll(&mut self, message: i64, act: Foot, cx: &mut Context<Self>) {
        let own = self.polls.entry(message).or_default();
        match act {
            Foot::Results => own.results = true,
            Foot::Back => own.results = false,
            Foot::Send => {
                let places: Vec<i64> = own.places.iter().copied().collect();
                own.voted = self.session.vote(message, &places);
            }
            Foot::Voters => {
                if self.session.open_voters(message) {
                    let title = self.preferences.text("Результаты опроса", "Poll results").into();
                    self.show_popup(Popup { title, body: Body::Voters, ..Default::default() }, cx);
                }
            }
        }
        self.refresh(cx);
    }

    pub(super) fn demo_fireworks(&mut self, id: i64) {
        self.polls.entry(id).or_default().start_fireworks(Duration::from_millis(3600));
    }

    /// Drawn over the whole bubble, by `Poll::paintBubbleFireworks`.
    pub(super) fn fireworks(&self, id: i64) -> Option<impl IntoElement + use<>> {
        let (own, since) = self.polls.get(&id)?.fireworks.clone()?;
        let draw = move |bounds: gpui::Bounds<gpui::Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
            let mut own = own.borrow_mut();
            let (width, height) = (unscaled(bounds.size.width), unscaled(bounds.size.height));
            if !own.step(since.elapsed().as_millis() as u64 + 1, width, height) {
                return;
            }
            widgets::again();
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                let at = |x: f32, y: f32| bounds.origin + gpui::point(px(x), px(y));
                let mut paths: std::collections::BTreeMap<u32, gpui::PathBuilder> = Default::default();
                for piece in own.pieces() {
                    match piece.shape {
                        Shape::Circle { radius } => {
                            let place = gpui::Bounds::new(at(piece.x - radius, piece.y - radius), gpui::size(px(2. * radius), px(2. * radius)));
                            window.paint_quad(gpui::fill(place, gpui::rgb(piece.color)).corner_radii(px(radius)));
                        }
                        Shape::Rectangle { width, height, .. } => {
                            let (sin, cos) = piece.angle.to_radians().sin_cos();
                            let corner = |x: f32, y: f32| at(piece.x + x * cos - y * sin, piece.y + x * sin + y * cos);
                            let (x, y) = (width / 2., height / 2.);
                            let path = paths.entry(piece.color).or_insert_with(gpui::PathBuilder::fill);
                            path.move_to(corner(-x, -y));
                            for (x, y) in [(x, -y), (x, y), (-x, y)] {
                                path.line_to(corner(x, y));
                            }
                            path.close();
                        }
                    }
                }
                for (fg, path) in paths {
                    if let Ok(path) = path.build() {
                        window.paint_path(path, gpui::rgb(fg));
                    }
                }
            });
        };
        Some(gpui::canvas(|_, _, _| (), draw).absolute().inset_0())
    }

    /// Forgets what was chosen when the answer has come, tells about a wrong one.
    pub(super) fn settle_polls(&mut self) {
        let still = self.preferences.no_animations;
        let rows = &self.session.history.rows;
        self.polls.retain(|message, own| {
            let Some(poll) = rows.get(message).and_then(|row| row.poll.as_ref()) else { return false };
            if poll.voted() || poll.closed {
                let wrong = own.voted && poll.quiz && poll.options.iter().any(|option| option.chosen && !option.correct);
                own.explained |= wrong && poll.explanation.is_some();
                if own.voted && !still && poll.quiz && poll.options.iter().any(|option| option.chosen && option.correct) {
                    own.start_fireworks(Duration::ZERO);
                }
                own.places.clear();
                (own.voted, own.results) = (false, false);
            }
            own.fireworks.take_if(|(_, since)| since.elapsed().as_secs() > 20);
            own.fireworks.is_some() || own.explained || own.results || own.voted || !own.places.is_empty()
        });
    }

    /// Who has voted, by `info_polls_results_inner_widget.cpp`.
    pub(super) fn voters_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let voters = &self.session.voters;
        let Some(poll) = self.session.history.rows.get(&voters.message).and_then(|row| row.poll.clone()) else {
            return div().into_any_element();
        };
        let item = st::recentPeersList.item;
        let mut list: Vec<AnyElement> = vec![];
        for own in &voters.options {
            let Some(option) = poll.options.iter().find(|option| option.place == own.place) else { continue };
            list.push(
                div().flex().flex_shrink_0().h(px(st::searchedBarHeight)).items_center().px(px(st::boxRowPadding.left))
                    .bg(color(st::searchedBarBg)).text_color(color(st::searchedBarFg))
                    .child(line(st::searchedBarFont).flex().flex_1().min_w_0().child(emoji::elided_with(&option.words.body, &[])))
                    .child(line(st::searchedBarFont).flex_shrink_0().ml(px(st::boxRowPadding.left)).child(self.votes_text(&poll, option.votes)))
                    .into_any_element(),
            );
            for peer in &own.list {
                let peer = *peer;
                let key = match peer { Peer::User(id) => id, Peer::Chat(id) => id };
                list.push(
                    div().id(gpui::SharedString::from(format!("voter-{}-{key}", own.place))).relative().flex_shrink_0().h(px(item.height))
                        .cursor_pointer().hover(|s| s.bg(color(st::windowBgOver)))
                        .child(div().absolute().left(px(item.photoPosition.x)).top(px((item.height - item.photoSize) / 2.)).child(self.userpic(peer, item.photoSize)))
                        .child(line(item.nameStyle.font).absolute().flex().left(px(item.namePosition.x)).right(px(item.photoPosition.x))
                            .top(px((item.height - height(item.nameStyle.font)) / 2.)).text_color(color(item.nameFg))
                            .child(emoji::elided(self.session.peer_name(peer))))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.close_popup(cx);
                            v.show_peer(peer, cx);
                        }))
                        .into_any_element(),
                );
            }
            let place = own.place;
            let text = if own.loading { p.text("Загрузка…", "Loading…") } else { p.text("Показать ещё", "Show more") };
            if own.loading || (own.list.len() as i64) < own.total {
                list.push(
                    div().id(("more-voters", place as u64)).flex_shrink_0().px(px(st::boxRowPadding.left)).py(px(st::defaultVerticalListSkip)).cursor_pointer()
                        .child(line(st::semiboldFont).text_color(color(st::windowActiveTextFg)).child(text))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.session.more_voters(place);
                            v.refresh(cx);
                        }))
                        .into_any_element(),
                );
            }
        }
        div().id("voters").flex().flex_col().min_h_0().overflow_y_scroll().children(list).into_any_element()
    }
}

thread_local!(static POLL_TICK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

#[derive(Clone, Copy)]
enum Foot {
    Results,
    Back,
    Send,
    Voters,
}

/// By `PollAnswerMediaSize`.
fn option_media() -> f32 {
    st::historyPollRadio.diameter * 2.
}

fn fit_picture(width: i64) -> f32 {
    (width as f32).clamp(st::historyPollMediaHeight, st::maxMediaSize)
}

fn picture_height(media: &komaru_desktop::telegram::Media, width: f32) -> f32 {
    if media.width <= 0 || media.height <= 0 {
        return st::historyPollMediaHeight;
    }
    (media.height as f32 * width / media.width as f32).round().clamp(1., st::maxMediaSize)
}

/// Checked together with the window.
pub(super) fn check() {
    let (text, choice) = (height(st::msgFont), icon_size(st::historyPollChoiceRight).1);
    let plain = place(text, 0., 0., false);
    assert_eq!((plain.text_top, plain.height), (10., 20. + text));
    let voted = place(text, 0., 0., true);
    assert_eq!((voted.height, voted.bar_top), (plain.height, 10. + text.max(height(st::historyPollPercentFont)) + 6.));
    // Two lines need a place for the bar under them.
    let long = place(2. * text, 0., 0., true);
    assert_eq!(long.height, 20. + 2. * text + 6. + ((4. + choice) / 2.).floor());
    assert!(place(text, option_media(), 0., false).height >= option_media() + 12.);
}

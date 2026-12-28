//! Messages, by `history/view/history_view_message.cpp`.

use super::original::*;
use super::*;
use gpui::{AnyElement, FontStyle, InteractiveText, StyledText, TextRun, WeakEntity};
use komaru_desktop::telegram::{Dialog, Kind, Mark, Marks, Media, Peer, Row};
use komaru_style as st;
use std::ops::Range;

/// Messages of one person with less time between them stand together.
const ATTACH: i64 = 900;

/// Colors of one side.
#[derive(Clone, Copy)]
pub(super) struct Side {
    pub bg: st::Color,
    pub text: st::Color,
    pub link: st::Color,
    pub mono: st::Color,
    pub date: st::Color,
    pub name: st::Color,
    pub file: st::Color,
    /// Played and other parts of a voice message.
    pub wave: [st::Color; 2],
}

const IN: Side = Side {
    bg: st::msgInBg,
    text: st::historyTextInFg,
    link: st::historyLinkInFg,
    mono: st::msgInMonoFg,
    date: st::msgInDateFg,
    name: st::msgInServiceFg,
    file: st::msgFileInBg,
    wave: [st::msgWaveformInActive, st::msgWaveformInInactive],
};

/// A text by itself, not in a bubble.
pub(super) const PAPER: Side = Side {
    bg: st::windowBg,
    text: st::windowFg,
    link: st::windowActiveTextFg,
    mono: st::msgInMonoFg,
    date: st::windowSubTextFg,
    name: st::windowActiveTextFg,
    file: st::windowBg,
    wave: [st::msgWaveformInActive, st::msgWaveformInInactive],
};

const OUT: Side = Side {
    bg: st::msgOutBg,
    text: st::historyTextOutFg,
    link: st::historyLinkOutFg,
    mono: st::msgOutMonoFg,
    date: st::msgOutDateFg,
    name: st::msgOutServiceFg,
    file: st::msgFileOutBg,
    wave: [st::msgWaveformOutActive, st::msgWaveformOutInactive],
};

const IN_CHOSEN: Side = Side {
    bg: st::msgInBgSelected,
    text: st::historyTextInFgSelected,
    link: st::historyLinkInFgSelected,
    mono: st::msgInMonoFgSelected,
    date: st::msgInDateFgSelected,
    name: st::msgInServiceFgSelected,
    file: st::msgFileInBgSelected,
    wave: [st::msgWaveformInActiveSelected, st::msgWaveformInInactiveSelected],
};

const OUT_CHOSEN: Side = Side {
    bg: st::msgOutBgSelected,
    text: st::historyTextOutFgSelected,
    link: st::historyLinkOutFgSelected,
    mono: st::msgOutMonoFgSelected,
    date: st::msgOutDateFgSelected,
    name: st::msgOutServiceFgSelected,
    file: st::msgFileOutBgSelected,
    wave: [st::msgWaveformOutActiveSelected, st::msgWaveformOutInactiveSelected],
};

pub(super) const NAMES: [st::Color; 8] = [
    st::historyPeer1NameFg,
    st::historyPeer2NameFg,
    st::historyPeer3NameFg,
    st::historyPeer4NameFg,
    st::historyPeer5NameFg,
    st::historyPeer6NameFg,
    st::historyPeer7NameFg,
    st::historyPeer8NameFg,
];

pub(super) fn sender(row: &Row) -> Option<Peer> {
    row.user.map(Peer::User).or(row.sender_chat.map(Peer::Chat))
}

/// Where things of the middle stand, by `recountChatWidth`.
pub(super) fn middle(width: f32) -> f32 {
    if width >= st::adaptiveChatWideWidth {
        st::msgMaxWidth + 2. * st::msgPhotoSkip + 2. * st::msgMargin.left
    } else {
        width
    }
}

fn attached(before: &Row, after: &Row) -> bool {
    !before.service
        && !after.service
        && before.outgoing == after.outgoing
        && sender(before) == sender(after)
        && (after.timestamp - before.timestamp).abs() < ATTACH
        && visuals::day(before.timestamp) == visuals::day(after.timestamp)
}

/// Only a few emoji, they are shown large without a bubble.
fn large_emoji(text: &str) -> Option<usize> {
    let mut count = 0;
    let mut joined = false;
    for c in text.chars() {
        match u32::from(c) {
            0x200d => joined = true,
            0xfe0f | 0x20e3 | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f => {}
            0x1f000..=0x1faff | 0x2600..=0x27bf | 0x2b00..=0x2bff | 0x2300..=0x23ff | 0x2190..=0x21ff
            | 0x3030 | 0x303d | 0x3297 | 0x3299 | 0xa9 | 0xae | 0x203c | 0x2049 | 0x2122 => {
                if !std::mem::take(&mut joined) {
                    count += 1;
                }
            }
            _ => return None,
        }
    }
    (1..=3).contains(&count).then_some(count)
}

/// The size of a picture that fits, by `Photo::countOptimalSize`.
pub(super) fn fit(width: i64, height: i64, limit: f32, available: f32) -> (f32, f32) {
    let (width, height) = if width > 0 && height > 0 { (width as f32, height as f32) } else { (320., 240.) };
    let scale = (limit / width).min(limit / height).min(1.);
    let (width, height) = (width * scale, height * scale);
    let shown = width.min(available).max(st::minPhotoSize.min(available));
    let height = if shown < width { height * shown / width } else { height };
    (shown.round(), height.max(st::minPhotoSize).round())
}

fn text_width(window: &Window, text: &str, font: st::Font) -> f32 {
    let size = px(real_size(font.size));
    let run = TextRun {
        len: text.len(),
        font: gpui::font(FAMILY),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(text.to_owned().into(), size, &[run], None);
    unscaled(line.width)
}

/// The width of one space in messages.
pub(super) fn space_width(window: &Window) -> f32 {
    text_width(window, "\u{a0}\u{a0}\u{a0}\u{a0}", st::msgFont) / 4.
}

/// A text as it is drawn, with its marks.
fn shown(window: &Window, text: &str, marks: &Marks, size: f32) -> (emoji::Shown, Marks) {
    let space = space_width(window) * size / real_size(st::msgFont.size);
    let shown = emoji::Shown::with_own(text, space, &custom_places(marks));
    let place = |range: &Range<usize>| shown.position(range.start)..shown.position(range.end);
    let marks = marks.iter().map(|(range, mark)| (place(range), mark.clone())).collect();
    (shown, marks)
}

fn custom_places(marks: &Marks) -> Vec<(Range<usize>, i64)> {
    marks
        .iter()
        .filter_map(|(range, mark)| match mark {
            Mark::Custom(id) => Some((range.clone(), *id)),
            _ => None,
        })
        .collect()
}

/// Runs with other colors in a range, only the usual text is recolored.
fn highlighted(runs: Vec<TextRun>, range: Range<usize>, bg: st::Color, fg: st::Color, usual: st::Color) -> Vec<TextRun> {
    let mut result = Vec::with_capacity(runs.len() + 2);
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let (from, to) = (range.start.clamp(start, end), range.end.clamp(start, end));
        for (len, inside) in [(from - start, false), (to - from, true), (end - to, false)] {
            if len == 0 {
                continue;
            }
            let mut part = TextRun { len, ..run.clone() };
            if inside {
                part.background_color = Some(color(bg).into());
                if part.color == gpui::Hsla::from(color(usual)) {
                    part.color = color(fg).into();
                }
            }
            result.push(part);
        }
        start = end;
    }
    result
}

/// A text with its runs for measuring.
pub(super) fn shown_text(window: &Window, text: &str, marks: &Marks, size: f32) -> (String, Vec<TextRun>) {
    let (shown, marks) = shown(window, text, marks, size);
    let runs = runs(&shown.text, &marks, IN, false);
    (shown.text, runs)
}

/// The width of the longest line when nothing is wrapped.
pub(super) fn natural_width(window: &Window, text: &str, marks: &Marks, size: f32) -> f32 {
    let (text, runs) = shown_text(window, text, marks, size);
    let lines = window.text_system().shape_text(text.into(), px(size), &runs, None, None);
    let widths = lines.into_iter().flatten().map(|line| unscaled(line.width()));
    widths.fold(0., f32::max).ceil()
}

/// Runs of a text by its marks, parts of the marks can cover each other.
fn runs(text: &str, marks: &Marks, side: Side, hidden: bool) -> Vec<TextRun> {
    let mut edges: Vec<usize> = marks.iter().flat_map(|(range, _)| [range.start, range.end]).collect();
    edges.extend([0, text.len()]);
    edges.retain(|edge| *edge <= text.len() && text.is_char_boundary(*edge));
    edges.sort_unstable();
    edges.dedup();
    edges
        .windows(2)
        .map(|part| {
            let mut font = gpui::font(FAMILY);
            let mut fg = color(side.text);
            let mut covered = false;
            let (mut background, mut underline, mut strike) = (None, None, None);
            for (_, mark) in marks.iter().filter(|(range, _)| range.start <= part[0] && range.end >= part[1]) {
                match mark {
                    Mark::Bold => font.weight = bold(),
                    Mark::Italic => font.style = FontStyle::Italic,
                    Mark::Underline => {
                        underline = Some(gpui::UnderlineStyle { thickness: gpui::px(1.), color: None, wavy: false });
                    }
                    Mark::Strike => {
                        strike = Some(gpui::StrikethroughStyle { thickness: gpui::px(1.), color: None });
                    }
                    Mark::Mono => {
                        font.family = "Consolas".into();
                        fg = color(side.mono);
                    }
                    Mark::Quote => background = Some(gpui::Hsla::from(color(side.link)).opacity(0.12)),
                    Mark::Spoiler if hidden => {
                        // Particles are drawn there.
                        fg = gpui::rgba(0);
                        covered = true;
                    }
                    Mark::Spoiler | Mark::Custom(_) => {}
                    Mark::Link(_) | Mark::User(_) | Mark::Hashtag => fg = color(side.link),
                }
            }
            if covered {
                fg = gpui::rgba(0);
                (background, underline, strike) = (None, None, None);
            }
            TextRun {
                len: part[1] - part[0],
                font,
                color: fg.into(),
                background_color: background,
                underline,
                strikethrough: strike,
            }
        })
        .collect()
}

/// What is told about a message in its corner.
struct Info {
    text: String,
    views: Option<String>,
    pinned: bool,
    icon: Option<[st::Icon; 2]>,
    width: f32,
}

impl Info {
    fn icons(&self) -> f32 {
        self.icon.map_or(0., |_| st::historySendStateSpace)
    }

    /// The light one is over pictures.
    fn show(&self, side: Side, light: bool) -> Div {
        let fg = if light { st::msgDateImgFg } else { side.date };
        let base = line(st::msgDateFont).relative().flex().flex_shrink_0().text_color(color(fg));
        let eye = if light { st::historyViewsInvertedIcon } else { st::historyViewsInIcon };
        let pin = if light { st::historyPinInvertedIcon } else { st::historyPinInIcon };
        base.children(self.views.clone().map(|views| {
            div()
                .relative()
                .pl(px(st::historyViewsWidth))
                .pr(px(st::historyViewsSpace))
                .child(div().absolute().left_0().top(px(height(st::msgDateFont) + st::historyViewsTop)).child(glyph(eye)))
                .child(views)
        }))
        .when(self.pinned, |s| {
            s.child(
                div()
                    .relative()
                    .w(px(st::historyPinWidth))
                    .h_full()
                    .child(div().absolute().top(px(height(st::msgDateFont) + st::historyPinTop)).child(glyph(pin))),
            )
        })
        .child(self.text.clone())
        .children(self.icon.map(|[usual, inverted]| {
            let place = st::historySendStatePosition;
            div().relative().w(px(st::historySendStateSpace)).h_full().child(
                div()
                    .absolute()
                    .left(px(st::historySendStateSpace + place.x))
                    .top(px(height(st::msgDateFont) + place.y))
                    .child(glyph(if light { inverted } else { usual })),
            )
        }))
    }

    /// In a dark place over a picture.
    fn over(&self, side: Side) -> Div {
        let padding = st::msgDateImgPadding;
        div()
            .absolute()
            .right(px(st::msgDateImgDelta))
            .bottom(px(st::msgDateImgDelta))
            .px(px(padding.x))
            .py(px(padding.y))
            .rounded_full()
            .bg(color(st::msgDateImgBg))
            .child(self.show(side, true))
    }
}

fn short_count(count: i64) -> String {
    match count {
        0..1000 => count.to_string(),
        1000..1_000_000 => format!("{:.1}K", count as f64 / 1000.).replace(".0K", "K"),
        _ => format!("{:.1}M", count as f64 / 1e6).replace(".0M", "M"),
    }
}

pub(super) fn duration(seconds: i64) -> String {
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

/// By `FormatDurationWords`.
fn call_length(seconds: i64, english: bool) -> String {
    let (minutes, rest) = (seconds / 60, seconds % 60);
    match (minutes, english) {
        (0, true) => format!("{rest} second{}", if rest == 1 { "" } else { "s" }),
        (0, false) => top_bar::plural(rest, ["секунда", "секунды", "секунд"]),
        (_, true) if rest == 0 => format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" }),
        (_, false) if rest == 0 => top_bar::plural(minutes, ["минута", "минуты", "минут"]),
        (_, true) => format!("{minutes} min {rest} sec"),
        (_, false) => format!("{minutes} мин {rest} сек"),
    }
}

/// Bars of a voice message, by `PaintWaveform`.
fn voice_wave(wave: Option<&str>, part: f32, moves: bool, [active, inactive]: [st::Color; 2]) -> impl IntoElement + use<> {
    use base64::Engine;
    thread_local! {
        static WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let bytes = wave.and_then(|wave| base64::engine::general_purpose::STANDARD.decode(wave).ok());
    let values = waveform::decode(&bytes.unwrap_or_default());
    let look = waveform::Look {
        bar: st::msgWaveformBar,
        skip: st::msgWaveformSkip,
        min: st::msgWaveformMin,
        max: st::msgWaveformMax,
        line: st::lineWidth,
    };
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let width = unscaled(bounds.size.width).floor() + look.skip;
            let edge = (width * part).round();
            let mut fill = |left: f32, top: f32, width: f32, height: f32, fg: st::Color| {
                if width > 0. {
                    let at = bounds.origin + gpui::point(px(left), px(top));
                    window.paint_quad(gpui::fill(gpui::Bounds::new(at, gpui::size(px(width), px(height))), color(fg)));
                }
            };
            for bar in waveform::bars(&values, width, &look) {
                let (played, other) = waveform::split(&bar, look.bar, edge);
                fill(bar.left, bar.top, played, bar.height, active);
                fill(bar.left + played, bar.top, other, bar.height, inactive);
            }
            if moves && !WAITING.replace(true) {
                let timer = cx.background_executor().timer(Duration::from_millis(50));
                cx.spawn(async move |_| {
                    timer.await;
                    WAITING.set(false);
                    widgets::again();
                })
                .detach();
            }
        },
    )
    .w_full()
    .h(px(st::msgWaveformMin + st::msgWaveformMax + 2. * st::lineWidth))
}

fn file_size(bytes: i64, p: komaru_desktop::preferences::Preferences) -> String {
    let [kib, mib] = if p.english { ["KB", "MB"] } else { ["КБ", "МБ"] };
    if bytes >= 1024 * 1024 {
        format!("{:.1} {mib}", bytes as f64 / 1048576.)
    } else {
        format!("{:.1} {kib}", bytes as f64 / 1024.)
    }
}

impl LiveWindow {
    fn info(&self, row: &Row, chat: &Dialog, window: &Window) -> Info {
        let p = self.preferences;
        let mut text = String::new();
        if row.edited {
            text += p.text("изменено ", "edited ");
        }
        if !row.signature.is_empty() {
            text += &format!("{}, ", row.signature);
        }
        text += &visuals::time(row.timestamp);
        if p.seconds {
            text += &format!(":{:02}", row.timestamp.rem_euclid(60));
        }
        let views = (row.interaction.views > 0).then(|| short_count(row.interaction.views));
        let icon = row.outgoing.then(|| {
            if row.status == "Отправка…" {
                [st::historySendingIcon, st::historySendingInvertedIcon]
            } else if chat.last_read_outbox >= row.id && row.id > 0 {
                [st::historyReceivedIcon, st::historyReceivedInvertedIcon]
            } else {
                [st::historySentIcon, st::historySentInvertedIcon]
            }
        });
        let mut info = Info { text, views, pinned: row.pinned, icon, width: 0. };
        info.width = text_width(window, &info.text, st::msgDateFont) + info.icons();
        if let Some(views) = &info.views {
            info.width +=
                text_width(window, views, st::msgDateFont) + st::historyViewsWidth + st::historyViewsSpace;
        }
        if info.pinned {
            info.width += st::historyPinWidth;
        }
        info
    }

    pub(super) fn text_size(&self) -> f32 {
        if self.preferences.large_text { 18. } else { real_size(st::msgFont.size) }
    }

    pub(super) fn message_text(
        &self,
        row: &Row,
        side: Side,
        reserve: f32,
        view: WeakEntity<Self>,
        window: &Window,
    ) -> AnyElement {
        self.text_block(row, side, reserve, view, window, false)
    }

    /// A text, it can be chosen with the mouse when it is in the chat.
    fn text_block(
        &self,
        row: &Row,
        side: Side,
        reserve: f32,
        view: WeakEntity<Self>,
        window: &Window,
        chosen: bool,
    ) -> AnyElement {
        let clean = settings_komaru::clean(&row.body, self.preferences);
        // Places are not known when something is removed from the text.
        let marks = if clean == row.body { row.marks.clone() } else { Marks::new() };
        let size = self.text_size();
        let own_marks = chosen.then(|| marks.clone());
        let part = self.selecting.part(row.id, &clean).filter(|_| chosen);
        let (drawn, marks) = shown(window, &clean, &marks, size);
        let mut text = drawn.text.clone();
        let hidden = !self.revealed.contains(&row.id);
        let own = text.len();
        let mut runs = runs(&text, &marks, side, hidden);
        if let Some(part) = part {
            let (bg, fg) = if side.bg == OUT.bg { (OUT_CHOSEN.bg, OUT_CHOSEN.text) } else { (IN_CHOSEN.bg, IN_CHOSEN.text) };
            runs = highlighted(runs, drawn.position(part.start)..drawn.position(part.end), bg, fg, side.text);
        }
        if reserve > 0. {
            // The place for the time, it goes to the next line when it is too wide.
            let space = space_width(window);
            let count = (reserve / space.max(1.)).ceil() as usize;
            let spaces = "\u{a0}".repeat(count);
            runs.push(TextRun {
                len: spaces.len(),
                font: gpui::font(FAMILY),
                color: gpui::transparent_black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            });
            text += &spaces;
        }
        runs.retain(|run| run.len > 0);
        let large = self.preferences.large_text;
        let styled = StyledText::new(text).with_runs(runs);
        let covers: Vec<Range<usize>> = marks
            .iter()
            .filter(|(_, mark)| hidden && matches!(mark, Mark::Spoiler))
            .map(|(range, _)| range.clone())
            .collect();
        let overlay = drawn.overlay(styled.layout().clone(), &covers);
        let covers = (!covers.is_empty()).then(|| {
            spoiler::cover(styled.layout().clone(), drawn.text.clone(), covers, side.date, self.viewer.quiet)
        });
        let watch = own_marks.map(|marks| {
            let words = emoji::Shown::with_own(&clean, space_width(window) * size / real_size(st::msgFont.size), &custom_places(&marks));
            self.watch_words(row.id, styled.layout().clone(), std::rc::Rc::new(words), &clean, &marks)
        });
        let source = drawn.text;
        let clicks: Vec<(Range<usize>, Mark)> = marks
            .into_iter()
            .filter(|(range, mark)| {
                range.end <= own
                    && match mark {
                        Mark::Spoiler => hidden,
                        Mark::Link(_) | Mark::User(_) => true,
                        _ => false,
                    }
            })
            .collect();
        let base = div()
            .relative()
            .text_size(px(size))
            .line_height(px(if large { 24. } else { height(st::msgFont) }))
            .pt(px(letters_shift(size)))
            .text_color(color(side.text))
            .when(chosen, |s| s.cursor_text());
        if clicks.is_empty() {
            return base.child(styled).children(overlay).children(covers).children(watch).into_any_element();
        }
        let id = row.id;
        let hiding: Vec<bool> = clicks
            .iter()
            .map(|(range, mark)| match mark {
                Mark::Link(url) => source.get(range.clone()).is_none_or(|text| extras::hidden_link(text, url)),
                _ => false,
            })
            .collect();
        let ranges = clicks.iter().map(|(range, _)| range.clone()).collect();
        base.when(!chosen, |s| s.cursor_pointer())
            .child(InteractiveText::new(("message-text", id as u64), styled).on_click(ranges, move |i, _, cx| {
                match &clicks[i].1 {
                    Mark::Link(url) => {
                        let (url, hidden) = (url.clone(), hiding[i]);
                        let _ = view.update(cx, |v, cx| v.open_link(&url, hidden, cx));
                    }
                    Mark::User(user) => {
                        let user = *user;
                        let _ = view.update(cx, |v, cx| v.open_user(user, cx));
                    }
                    _ => {
                        let _ = view.update(cx, |v, cx| {
                            v.revealed.insert(id);
                            cx.notify();
                        });
                    }
                }
            }))
            .children(overlay)
            .children(covers)
            .children(watch)
            .into_any_element()
    }

    pub(super) fn open_user(&mut self, user: i64, cx: &mut Context<Self>) {
        let found = self.session.dialogs.iter().find(|(_, d)| d.private && d.peer_id == Some(user));
        match found.map(|(id, _)| *id) {
            Some(chat) => self.select(chat, cx),
            None => self.show_peer(Peer::User(user), cx),
        }
    }

    /// The message that is answered, by `history_view_reply.cpp`.
    fn reply_block(&self, row: &Row, id: i64, side: Side, plate: bool, view: WeakEntity<Self>) -> AnyElement {
        let p = self.preferences;
        let padding = st::historyReplyPadding;
        let target = self.session.history.rows.get(&id);
        let author = target.and_then(|row| sender(row));
        let name = author.map(|author| self.session.peer_name(author)).filter(|name| !name.is_empty());
        let name = name.unwrap_or(p.text("Сообщение", "Message")).to_owned();
        let accent = match author {
            Some(author) if !row.outgoing && !plate => NAMES[self.session.peer_color(author)],
            _ => side.name,
        };
        let label = target.is_some_and(|row| row.label);
        let text = if row.quote.is_empty() {
            target.map_or_else(|| p.text("Перейти к сообщению", "Go to message").into(), |row| row.body.clone())
        } else {
            row.quote.clone()
        };
        let chat = self.session.history.chat;
        div()
            .id(("quoted", row.id as u64))
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .mt(px(st::historyReplyTop))
            .mb(px(st::historyReplyBottom + 2.))
            .pl(px(padding.left))
            .pr(px(padding.right))
            .pt(px(padding.top))
            .pb(px(padding.bottom))
            .rounded(px(5.))
            .overflow_hidden()
            .bg(gpui::Hsla::from(color(accent)).opacity(0.12))
            .cursor_pointer()
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(color(accent)))
            .child(line(st::msgServiceNameFont).flex().text_color(color(accent)).child(elided(name)))
            .child(
                line(st::msgFont)
                    .flex()
                    .text_color(color(if label { side.name } else { side.text }))
                    .child(elided(text.replace('\n', " "))),
            )
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |v, cx| {
                    if v.session.history.chat == chat {
                        v.jump_to(id, cx);
                    }
                });
            })
            .into_any_element()
    }

    fn reactions(&self, row: &Row, side: Side, view: WeakEntity<Self>) -> Option<Div> {
        let list = &row.interaction.reactions;
        if list.is_empty() {
            return None;
        }
        let padding = st::reactionInlinePadding;
        let id = row.id;
        Some(
            div().flex().flex_wrap().gap(px(st::reactionInlineBetween)).pt(px(6.)).children(
                list.iter().enumerate().map(|(i, reaction)| {
                    let view = view.clone();
                    let (item, chosen) = (reaction.clone(), reaction.chosen);
                    let accent = color(side.name);
                    div()
                        .id(("reaction", i))
                        .flex()
                        .items_center()
                        .gap(px(st::reactionInlineSkip))
                        .pl(px(padding.left))
                        .pr(px(padding.right))
                        .py(px(padding.top))
                        .h(px(st::reactionInlineSize + padding.top + padding.bottom))
                        .rounded_full()
                        .when(!item.paid, |s| s.cursor_pointer())
                        .bg(gpui::Hsla::from(accent).opacity(if chosen { 1. } else { 0.15 }))
                        .text_color(if chosen { color(side.bg) } else { accent })
                        .child(actions::reaction_icon(reaction, st::reactionInlineSize))
                        .child(line(st::semiboldFont).child(short_count(reaction.count)))
                        .on_click(move |_, _, cx| {
                            if item.paid { return; }
                            let _ = view.update(cx, |v, cx| {
                                v.session.react(id, &item);
                                v.refresh(cx);
                            });
                        })
                }),
            ),
        )
    }

    /// A picture, a GIF or a video, `corners` go from the top left one.
    fn visual(
        &self,
        row: &Row,
        media: &Media,
        size: (f32, f32),
        corners: [f32; 4],
        view: WeakEntity<Self>,
    ) -> gpui::Stateful<Div> {
        let key = (self.session.history.chat, row.id, media.id, false);
        let reveal = self.viewer.reveals.get(key);
        let hidden = media.spoiler && reveal.is_none();
        let base = div()
            .id(("media", row.id as u64))
            .relative()
            .flex_shrink_0()
            .w(px(size.0))
            .h(px(size.1))
            .cursor_pointer();
        if media.secret {
            let (id, file) = (row.id, media.id);
            let look = row.once.unwrap_or(komaru_desktop::telegram::Once { seconds: 0, until: None });
            let loading = self.session.attachments.origin == Some(id) && self.session.attachments.ready.is_none();
            return base
                .child(self.viewer.concealed(media, corners, None))
                .child(once::cover(id, look, self.preferences.english).opacity(if loading { 0.5 } else { 1. }))
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |v, cx| v.click_media(id, file, cx));
                });
        }
        if hidden {
            return base.child(self.viewer.concealed(media, corners, None))
                .on_click(move |event, _, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.viewer.reveals.show(key, event.position());
                        cx.notify();
                    });
                });
        }
        // Others are shown over the window.
        let playing = media.note && self.session.attachments.playing(media.id, row.id);
        let looped = self.viewer.looped(media, corners, self.preferences);
        let shown = self.viewer.loop_shown(media.id);
        let wait = looped.is_some() && !shown;
        let moving = matches!(media.kind, Kind::Animation | Kind::Video);
        let loading = wait || playing && self.viewer.current_frame().is_none();
        let (id, file) = (row.id, media.id);
        let padding = st::msgDateImgPadding;
        let tag = match media.kind {
            Kind::Animation if !shown => Some("GIF".to_owned()),
            Kind::Video if !playing => Some(duration(media.duration)),
            _ if media.note => Some(duration(media.duration)),
            _ => None,
        };
        let button = st::msgFileLayout.thumbSize;
        base.child(self.viewer.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), corners, true))
            .children(self.viewer.sharp(media, size, corners))
            .children(looped)
            .when(playing, |s| s.children(self.viewer.playing_frame(corners)))
            .when(moving && !shown && (!playing || loading), |s| {
                s.child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(button))
                            .rounded_full()
                            .bg(color(st::msgDateImgBg))
                            .map(|s| {
                                if loading {
                                    let style = st::InfiniteRadialAnimation {
                                        color: st::historyFileThumbIconFg,
                                        thickness: st::msgFileRadialLine,
                                        ..st::defaultInfiniteRadialAnimation
                                    };
                                    s.child(spinner(style, button - 6.))
                                } else {
                                    s.child(glyph(st::historyFileThumbPlay))
                                }
                            }),
                    ),
                )
            })
            .children(tag.map(|tag| {
                div()
                    .absolute()
                    .left(px(st::msgDateImgDelta))
                    // A video in a circle has it at the bottom.
                    .map(|s| {
                        let place = px(st::msgDateImgDelta);
                        if media.note { s.bottom(place) } else { s.top(place) }
                    })
                    .px(px(padding.x))
                    .py(px(padding.y))
                    .rounded_full()
                    .bg(color(st::msgDateImgBg))
                    .child(line(st::normalFont).text_color(color(st::msgDateImgFg)).child(tag))
            }))
            .when(reveal.is_some_and(|r| r.animating()), |s| s.child(self.viewer.concealed(media, corners, reveal)))
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |v, cx| v.click_media(id, file, cx));
            })
    }

    fn click_media(&mut self, row: i64, file: i64, cx: &mut Context<Self>) {
        let media = self.session.history.rows.get(&row).and_then(|row| row.media.as_ref());
        if media.is_none_or(|media| media.id != file) {
            return;
        }
        if self.session.attachments.playing(file, row) {
            return self.close_media(cx);
        }
        self.viewer.clear(cx);
        self.session.open_gallery(row);
        self.refresh(cx);
    }

    /// A document, music or a voice message, by `history_view_document.cpp`.
    fn file_block(&self, row: &Row, media: &Media, side: Side, view: WeakEntity<Self>) -> AnyElement {
        let p = self.preferences;
        let layout = st::msgFileLayout;
        let playing = self.session.attachments.playing(media.id, row.id);
        let paused = playing && self.viewer.paused();
        let audio = media.kind == Kind::Audio;
        let name = match media.kind {
            Kind::Audio if media.note => p.text("Голосовое сообщение", "Voice message").to_owned(),
            _ if media.title.is_empty() => p.text("Файл", "File").to_owned(),
            _ => media.title.clone(),
        };
        let mut status = Vec::new();
        let played = if playing { self.viewer.played().as_secs_f32().min(media.duration as f32) } else { 0. };
        if playing && audio && self.viewer.has_player() {
            status.push(format!("{} / {}", duration(played as i64), duration(media.duration)));
        } else if media.duration > 0 {
            status.push(duration(media.duration));
        }
        if media.bytes > 0 && !media.note {
            status.push(file_size(media.bytes, p));
        }
        let icon = match (audio, playing && !paused) {
            (true, true) => st::historyFileInPause,
            (true, false) => st::historyFileInPlay,
            _ => st::historyFileInDocument,
        };
        let (id, file) = (row.id, media.id);
        div()
            .id(("file", row.id as u64))
            .flex()
            .items_center()
            .min_w(px(st::msgFileMinWidth - st::msgPadding.left - st::msgPadding.right))
            .py(px(4.))
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .size(px(layout.thumbSize))
                    .rounded_full()
                    .bg(color(side.file))
                    .child(glyph(icon)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .ml(px(layout.thumbSkip))
                    .child(if audio && media.note {
                        let part = played / (media.duration as f32).max(1.);
                        voice_wave(media.wave.as_deref(), part, playing && !paused, side.wave).into_any_element()
                    } else {
                        line(st::semiboldFont).flex().text_color(color(side.text)).child(elided(name)).into_any_element()
                    })
                    .child(line(st::normalFont).text_color(color(side.date)).child(status.join(", "))),
            )
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |v, cx| {
                    if v.session.attachments.playing(file, id) && v.viewer.has_player() {
                        v.viewer.toggle();
                        cx.notify();
                    } else {
                        v.click_media(id, file, cx);
                    }
                });
            })
            .into_any_element()
    }

    fn call_texts(&self, row: &Row, call: komaru_desktop::telegram::CallNote) -> (String, String) {
        let p = self.preferences;
        let title = match (row.outgoing, call.missed, call.declined, call.video) {
            (true, true, _, false) => p.text("Отменённый звонок", "Canceled call"),
            (true, true, _, true) => p.text("Отменённый видеозвонок", "Canceled video call"),
            (true, _, _, false) => p.text("Исходящий звонок", "Outgoing call"),
            (true, _, _, true) => p.text("Исходящий видеозвонок", "Outgoing video call"),
            (false, true, _, false) => p.text("Пропущенный звонок", "Missed call"),
            (false, true, _, true) => p.text("Пропущенный видеозвонок", "Missed video call"),
            (false, _, true, false) => p.text("Отклонённый звонок", "Declined call"),
            (false, _, true, true) => p.text("Отклонённый видеозвонок", "Declined video call"),
            (false, _, _, false) => p.text("Входящий звонок", "Incoming call"),
            (false, _, _, true) => p.text("Входящий видеозвонок", "Incoming video call"),
        };
        let mut status = visuals::time(row.timestamp);
        if call.duration > 0 {
            status += ", ";
            status += &call_length(call.duration, p.english);
        }
        (title.to_owned(), status)
    }

    /// A call in the chat, by `history_view_call.cpp`.
    fn call_block(
        &self,
        row: &Row,
        call: komaru_desktop::telegram::CallNote,
        chat: &Dialog,
        side: Side,
        headed: bool,
        view: WeakEntity<Self>,
    ) -> impl IntoElement + use<> {
        let (title, status) = self.call_texts(row, call);
        let up = if headed { st::msgFileTopMinus } else { 0. };
        let icon = match (call.video, row.outgoing) {
            (false, false) => st::historyCallInIcon,
            (false, true) => st::historyCallOutIcon,
            (true, false) => st::historyCallCameraInIcon,
            (true, true) => st::historyCallCameraOutIcon,
        };
        let arrow = match (call.missed || call.declined, row.outgoing) {
            (true, _) => st::historyCallArrowMissedIn,
            (false, true) => st::historyCallArrowOut,
            (false, false) => st::historyCallArrowIn,
        };
        let shift = st::historyCallArrowPosition;
        let place = st::historyCallIconPosition;
        let user = chat.peer_id.filter(|_| chat.private);
        div()
            .id(("call", row.id as u64))
            .relative()
            .flex_shrink_0()
            .h(px(st::historyCallHeight - up))
            .cursor_pointer()
            .child(
                line(st::semiboldFont)
                    .absolute()
                    .flex()
                    .left(px(st::historyCallLeft))
                    .right(px(st::historyCallIconSkip + icon_size(icon).0 + place.x))
                    .top(px(st::historyCallTop - up))
                    .text_color(color(side.text))
                    .child(elided(title)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(st::historyCallLeft + shift.x))
                    .top(px(st::historyCallStatusTop - up + shift.y))
                    .child(glyph(arrow)),
            )
            .child(
                line(st::normalFont)
                    .absolute()
                    .left(px(st::historyCallLeft + icon_size(arrow).0 + st::historyCallStatusSkip))
                    .top(px(st::historyCallStatusTop - up))
                    .text_color(color(side.date))
                    .child(status),
            )
            .child(div().absolute().right(px(place.x)).top(px(place.y - up)).child(glyph(icon)))
            .on_click(move |_, window, cx| {
                let _ = view.update(cx, |v, cx| {
                    if let Some(user) = user.filter(|user| v.session.can_dial(*user)) {
                        v.dial_peer(user, call.video, window, cx);
                    }
                });
            })
    }

    /// Where it was forwarded from, `HistoryMessageForwarded::create`.
    fn forward_parts(&self, forward: &komaru_desktop::telegram::Forward, window: &Window) -> (emoji::Shown, f32) {
        let name = self.forward_name(forward);
        let start = self.preferences.text("Переслано от ", "Forwarded from ");
        let text = format!("{start}{name}");
        let photo = forward.peer.and_then(|peer| self.session.face(peer)).and_then(|face| face.photo);
        let size = real_size(st::semiboldFont.size);
        let space = space_width(window) * size / real_size(st::msgFont.size);
        let shown = match photo {
            Some(file) => emoji::Shown::with_face(&text, space, start.len(), file),
            None => emoji::Shown::new(&text, space),
        };
        let marks = vec![(0..shown.text.len(), Mark::Bold)];
        let runs = runs(&shown.text, &marks, IN, false);
        let lines = window.text_system().shape_text(shown.text.clone().into(), px(size), &runs, None, None);
        let width = lines.into_iter().flatten().map(|line| unscaled(line.width())).fold(0., f32::max);
        (shown, width.ceil())
    }

    pub(super) fn forward_name(&self, forward: &komaru_desktop::telegram::Forward) -> String {
        match forward.peer.map(|peer| self.session.peer_name(peer)).unwrap_or_default() {
            "" if forward.name.is_empty() => self.preferences.text("скрытого источника", "a hidden source").to_owned(),
            "" => forward.name.clone(),
            name => name.to_owned(),
        }
    }

    fn forward_line(&self, forward: &komaru_desktop::telegram::Forward, fg: st::Color, window: &Window) -> Div {
        let size = real_size(st::semiboldFont.size);
        let shown = self.forward_parts(forward, window).0;
        let styled = StyledText::new(shown.text.clone());
        let overlay = shown.overlay(styled.layout().clone(), &[]);
        div()
            .relative()
            .w_full()
            .pt(px(letters_shift(size)))
            .text_size(px(size))
            .line_height(px(height(st::semiboldFont)))
            .font_weight(bold())
            .text_color(color(fg))
            .child(styled)
            .children(overlay)
    }

    /// Something in the middle of the chat, by `history_view_service_message.cpp`.
    pub(super) fn service_pill(text: impl Into<gpui::SharedString>) -> Div {
        let padding = st::msgServicePadding;
        div()
            .max_w_full()
            .pl(px(padding.left))
            .pr(px(padding.right))
            .pt(px(padding.top))
            .pb(px(padding.bottom))
            .rounded(px(12.))
            .bg(color(st::msgServiceBg))
            .text_size(px(real_size(st::msgServiceFont.size)))
            .line_height(px(height(st::msgServiceFont)))
            .font_weight(bold())
            .text_color(color(st::msgServiceFg))
            .text_center()
            .child(text.into())
    }

    /// A date that opens the calendar.
    pub(super) fn date_pill(&self, timestamp: i64, id: (&'static str, u64), view: WeakEntity<Self>) -> gpui::Stateful<Div> {
        Self::service_pill(self.date_text(timestamp)).id(id).when(self.session.history.topic == 0, |s| {
            s.cursor_pointer().on_click(move |_, _, cx| {
                let _ = view.update(cx, |v, cx| v.open_calendar(timestamp, cx));
            })
        })
    }

    pub(super) fn date_text(&self, timestamp: i64) -> String {
        const MONTHS: [[&str; 2]; 12] = [
            ["января", "January"], ["февраля", "February"], ["марта", "March"], ["апреля", "April"],
            ["мая", "May"], ["июня", "June"], ["июля", "July"], ["августа", "August"],
            ["сентября", "September"], ["октября", "October"], ["ноября", "November"], ["декабря", "December"],
        ];
        let p = self.preferences;
        let (date, now) = (visuals::day(timestamp), visuals::day(visuals::unix_now()));
        let mut parts = date.split('.').map(|part| part.parse::<usize>().unwrap_or(1));
        let (day, month) = (parts.next().unwrap_or(1), parts.next().unwrap_or(1).clamp(1, 12));
        let year = parts.next().unwrap_or(0);
        let [ru, en] = MONTHS[month - 1];
        let same = now.ends_with(&format!(".{year}"));
        match (p.english, same) {
            (false, true) => format!("{day} {ru}"),
            (false, false) => format!("{day} {ru} {year}"),
            (true, true) => format!("{en} {day}"),
            (true, false) => format!("{en} {day}, {year}"),
        }
    }

    /// Something without a bubble, with its time and what it answers at the side,
    /// by `UnwrappedMedia::drawSurrounding`.
    fn unwrapped(
        &self,
        row: &Row,
        (content, own): (Div, f32),
        (info, right, limit): (&Info, bool, f32),
        view: WeakEntity<Self>,
        window: &Window,
    ) -> AnyElement {
        const PLATE: Side = Side { text: st::msgServiceFg, name: st::msgServiceFg, ..IN };
        let padding = st::msgReplyPadding;
        let plate = (row.reply.is_some() || row.forward.is_some()).then(|| {
            let mut wanted: f32 = st::msgMinWidth / 2.;
            if let Some(forward) = &row.forward {
                wanted = wanted.max(self.forward_parts(forward, window).1 + padding.left + padding.right + 2.);
            }
            if row.reply.is_some() {
                wanted = wanted.max(200.);
            }
            let beside = limit - own - padding.left;
            let above = beside < wanted.min(st::msgMinWidth / 2. + padding.left);
            let width = wanted.min(if above { limit } else { beside });
            let shown = div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(px(width))
                .pl(px(padding.left))
                .pr(px(padding.right))
                .pt(px(padding.top))
                .pb(px(padding.bottom))
                .rounded(px(st::bubbleRadiusSmall))
                .bg(color(st::msgServiceBg))
                .children(row.forward.as_ref().map(|forward| self.forward_line(forward, st::msgServiceFg, window)))
                .children(row.reply.map(|id| self.reply_block(row, id, PLATE, true, view.clone())));
            (shown, above)
        });
        let (above, beside) = match plate {
            Some((plate, true)) => (Some(plate.mb(px(st::msgMargin.bottom))), None),
            Some((plate, false)) => (None, Some(plate)),
            None => (None, None),
        };
        let time = |inside: bool| {
            let place = st::msgDateImgPadding;
            div()
                .when(inside, |s| s.absolute().right_0().bottom_0())
                .flex_shrink_0()
                .px(px(place.x))
                .py(px(place.y))
                .rounded_full()
                .bg(color(st::msgServiceBg))
                .child(info.show(IN, true))
        };
        let content = content.flex_shrink_0().when(right, |s| s.child(time(true)));
        let side = div()
            .flex()
            .flex_col()
            .justify_between()
            .children(beside)
            .when(!right, |s| s.child(div().flex_1()).child(div().flex().child(time(false))));
        let gap = px(padding.left);
        let body = div().flex().gap(gap);
        let body = if right { body.child(side).child(content) } else { body.child(content).child(side) };
        div()
            .flex()
            .flex_col()
            .when(right, |s| s.items_end())
            .children(above)
            .child(body)
            .into_any_element()
    }

    /// Messages that are shown together with this one.
    pub(super) fn album(&self, index: usize) -> Range<usize> {
        /// `kMaxSize` of `history_view_media_grouped.cpp`.
        const MOST: usize = 10;
        let one = index..index + 1;
        let Some(row) = self.visible.get(index).filter(|row| row.in_grid() && !self.preferences.disable_previews)
        else {
            return one;
        };
        let same = |i: &usize| {
            let other = &self.visible[*i];
            other.in_grid() && other.album == row.album && other.outgoing == row.outgoing
        };
        let before = (0..index).rev().take(MOST).take_while(same).last().unwrap_or(index);
        // Longer ones are split at the same places for each of their parts.
        let start = index - (index - before) % MOST;
        let end = (index..self.visible.len().min(start + MOST)).take_while(same).last().unwrap_or(index);
        start..end + 1
    }

    /// Photos and videos of an album at their places.
    fn grid(&self, rows: &[Arc<Row>], width: f32, corners: [f32; 4], view: WeakEntity<Self>) -> (Div, f32) {
        let ratio = |row: &Arc<Row>| match &row.media {
            Some(media) if media.width > 0 && media.height > 0 => media.width as f32 / media.height as f32,
            _ => 1.,
        };
        let ratios: Vec<f32> = rows.iter().map(ratio).collect();
        let full = st::historyGroupWidthMax;
        let (tiles, height) = album::layout(&ratios, full, st::historyGroupWidthMin, st::historyGroupSkip);
        let scale = width / full;
        let height = (height * scale).round();
        let grid = div().relative().flex_shrink_0().w(px(width)).h(px(height)).children(
            rows.iter().zip(tiles).filter_map(|(row, tile)| {
                let media = row.media.as_ref()?;
                let (x, y) = ((tile.x * scale).round(), (tile.y * scale).round());
                let right = ((tile.x + tile.width) * scale).round();
                let bottom = ((tile.y + tile.height) * scale).round();
                let (id, menu) = (row.id, view.clone());
                let picture =
                    self.visual(row, media, (right - x, bottom - y), tile.corners(corners), view.clone());
                Some(div().absolute().left(px(x)).top(px(y)).child(picture).when(id > 0, |s| {
                    s.on_mouse_down(gpui::MouseButton::Right, move |event: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let _ = menu.update(cx, |v, cx| v.open_message_menu(id, event.position, cx));
                    })
                }))
            }),
        );
        (grid, height)
    }

    pub(super) fn message(
        &self,
        index: usize,
        chat: &Dialog,
        width: f32,
        view: WeakEntity<Self>,
        window: &Window,
    ) -> Div {
        let Some(row) = self.visible.get(index) else {
            return div();
        };
        let place = self.album(index);
        if place.start != index {
            // It is drawn with the first one.
            return div();
        }
        let parts = &self.visible[place.clone()];
        let grouped = parts.len() > 1;
        let last_part = &parts[parts.len() - 1];
        let previous = index.checked_sub(1).and_then(|i| self.visible.get(i));
        let next = self.visible.get(place.end);
        let new_day =
            previous.is_none_or(|before| visuals::day(before.timestamp) != visuals::day(row.timestamp));
        let unread_from = self.session.history.unread_from;
        let unread = unread_from.is_some_and(|last| {
            last_part.id > last && !row.outgoing && previous.is_some_and(|before| before.id <= last)
        });
        let above = !new_day && !unread && previous.is_some_and(|before| attached(before, row));
        let below = next.is_some_and(|after| attached(last_part, after));
        let margin = st::msgMargin;
        // By `recountChatWidth`, everything stands at the left side of a wide chat.
        let wide = width >= st::adaptiveChatWideWidth;
        let middle = middle(width);
        let mut item = div().flex().flex_col().w_full();
        if new_day && row.timestamp > 0 {
            item = item.child(
                div()
                    .flex()
                    .justify_center()
                    .w(px(middle))
                    .pt(px(st::msgServiceMargin.top))
                    .pb(px(st::msgServiceMargin.bottom))
                    .when(self.date_floats(index), |s| s.opacity(0.))
                    .child(self.date_pill(row.timestamp, ("day", row.id as u64), view.clone())),
            );
        }
        if unread {
            item = item.child(
                line(st::historyUnreadBarFont)
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .h(px(st::historyUnreadBarHeight - 6.))
                    .my(px(st::historyUnreadBarMargin))
                    .bg(color(st::historyUnreadBarBg))
                    .text_color(color(st::historyUnreadBarFg))
                    .child(
                        div()
                            .w(px(middle))
                            .flex()
                            .justify_center()
                            .child(self.preferences.text("Непрочитанные сообщения", "Unread messages")),
                    ),
            );
        }
        if row.service {
            return item.child(
                div()
                    .flex()
                    .justify_center()
                    .w(px(middle))
                    .px(px(st::msgServiceMargin.left))
                    .pt(px(st::msgServiceMargin.top))
                    .pb(px(st::msgServiceMargin.bottom))
                    .child(Self::service_pill(self.service_text(row))),
            );
        }
        let chosen = self.selecting.has(row.id);
        let side = match (row.outgoing, chosen) {
            (true, false) => OUT,
            (true, true) => OUT_CHOSEN,
            (false, false) => IN,
            (false, true) => IN_CHOSEN,
        };
        let group = !chat.private && !chat.channel && !row.outgoing;
        let right = row.outgoing && !wide;
        let faced = group || wide && !chat.channel;
        let photo_skip = if faced { st::msgPhotoSkip } else { 0. };
        let available = (width - margin.left - margin.right - photo_skip).max(st::msgMinWidth);
        let limit = available.min(st::msgMaxWidth);
        let info = self.info(row, chat, window);
        let author = sender(row);
        let named = group && !above;

        let value = f32::from(self.preferences.bubbles.unwrap_or(16).min(16)) / 16.;
        let (large, small) = ((st::bubbleRadiusLarge * value).round(), (st::bubbleRadiusSmall * value).round());
        let visual = row.media.as_ref().filter(|media| {
            matches!(media.kind, Kind::Photo | Kind::Animation | Kind::Video)
                && !self.preferences.disable_previews
        });
        let sticker = row.media.as_ref().filter(|media| media.kind == Kind::Sticker && (media.lottie || media.thumb.is_some()));
        let file = row.media.as_ref().filter(|media| {
            matches!(media.kind, Kind::Audio | Kind::Document)
                || (visual.is_none() && sticker.is_none() && media.kind != Kind::Sticker)
        });
        // An album has a text only when just one of its parts has it.
        let mut captions = parts.iter().filter(|part| !part.label && !part.body.is_empty());
        let words = match (captions.next(), captions.next()) {
            (Some(one), None) => one,
            _ => row,
        };
        let special = row.call.is_some() || row.poll.is_some() || row.contact.is_some() || row.place.is_some();
        let text = !special && !words.body.is_empty() && !(words.label && (visual.is_some() || sticker.is_some() || file.is_some()));
        let emoji = large_emoji(&row.body).filter(|_| {
            row.media.is_none() && row.marks.iter().all(|(_, mark)| matches!(mark, Mark::Custom(_)))
        });
        let headed = named || row.reply.is_some() || row.forward.is_some();
        let tailed = !below && (text || file.is_some() || special) && emoji.is_none();
        // From the top left one, as in `countMessageRounding`.
        let mut corners = [large; 4];
        let (top, bottom) = if right { (1, 2) } else { (0, 3) };
        if above {
            corners[top] = small;
        }
        if below {
            corners[bottom] = small;
        }

        // Everything in a bubble is as wide as its widest part.
        let sides = st::msgPadding.left + st::msgPadding.right;
        let mut wanted = info.width + sides;
        if text {
            let shown = settings_komaru::clean(&words.body, self.preferences);
            let marks = if shown == words.body { words.marks.clone() } else { Marks::new() };
            let own = natural_width(window, &shown, &marks, self.text_size());
            // One line has the time after it.
            let after = if shown.contains('\n') || row.page.is_some() || !row.interaction.reactions.is_empty() {
                0.
            } else {
                info.width + st::msgDateSpace + 5.
            };
            wanted = wanted.max(own + after + 2. + sides);
        }
        let place_words = row.place.as_ref().map(|place| self.place_words(row, place));
        if let Some(poll) = &row.poll {
            wanted = wanted.max(self.poll_width(poll, window) + sides);
        }
        if let Some(contact) = &row.contact {
            wanted = wanted.max(self.contact_width(contact, window) + sides);
        }
        if let Some(call) = row.call {
            let (title, status) = self.call_texts(row, call);
            let title = natural_width(window, &title, &vec![(0..title.len(), Mark::Bold)], 14.);
            let icon = icon_size(st::historyCallInIcon).0 + st::historyCallIconSkip + st::historyCallIconPosition.x;
            let status = icon_size(st::historyCallArrowIn).0 + st::historyCallStatusSkip + text_width(window, &status, st::normalFont);
            wanted = wanted.max(st::historyCallWidth).max(st::historyCallLeft + title.max(status) + icon + 2.);
        }
        if file.is_some() {
            wanted = wanted.max(st::msgFileMinWidth);
        }
        let bold_width = |text: &str| natural_width(window, text, &vec![(0..text.len(), Mark::Bold)], 14.);
        if named && let Some(author) = author {
            let badges = 50. * f32::from(u8::from(!self.preferences.hide_badges));
            let known = matches!(author, Peer::User(id) if self.badges.known(id));
            wanted = wanted.max(
                bold_width(self.session.peer_name(author)) + sides
                    + if known { badges } else { 2. }
                    + if self.status_mark(author, Look::Usual).is_some() { 26. } else { 0. },
            );
        }
        if let Some(forward) = &row.forward {
            wanted = wanted.max(self.forward_parts(forward, window).1 + sides + 2.);
        }
        if let Some(id) = row.reply {
            let target = self.session.history.rows.get(&id);
            let name = target.and_then(|row| sender(row)).map(|peer| self.session.peer_name(peer));
            let quote = if row.quote.is_empty() { target.map_or("", |row| &row.body) } else { &row.quote };
            let quote: String = quote.chars().take(60).filter(|c| *c != '\n').collect();
            let own = bold_width(name.unwrap_or("Сообщение")).max(bold_width(&quote));
            wanted = wanted.max(own + sides + 20.);
        }
        if !row.interaction.reactions.is_empty() {
            let chips = 48. * row.interaction.reactions.len() as f32;
            wanted = wanted.max(chips + info.width + st::msgDateSpace + sides);
        }

        let page = row.page.as_deref().filter(|_| text && row.media.is_none());
        if let Some(page) = page {
            wanted = wanted.max(self.page_width(page, window) + sides);
        }
        if !row.buttons.is_empty() {
            wanted = wanted.max(Self::buttons_width(row, window));
        }
        let group_width = limit.min(st::historyGroupWidthMax);

        let bare = if let Some(media) = sticker {
            let size = fit(media.width, media.height, st::maxStickerSize, limit);
            let place = div().relative().w(px(size.0)).h(px(size.1));
            let shown = if media.lottie {
                place.child(self.viewer.sticker(media, komaru_desktop::playback::Repeat::Forever, self.preferences))
            } else {
                place.children(self.viewer.sharp(media, size, [0.; 4]))
            };
            Some(self.unwrapped(
                row,
                (shown, size.0),
                (&info, right, limit),
                view.clone(),
                window,
            ))
        } else if let Some(count) = emoji {
            let size = [40., 36., 32.][count - 1];
            let own = count as f32 * size;
            let shown = div()
                    .relative()
                    .flex()
                    .h(px(size))
                    .children(emoji::find(&row.body).into_iter().map(|(range, _)| {
                        let own = row.marks.iter().find_map(|(place, mark)| match mark {
                            Mark::Custom(id) if place.start == range.start => Some(*id),
                            _ => None,
                        });
                        match own {
                            Some(id) => emoji::custom(id, &row.body[range], size),
                            None => emoji::view(&row.body[range], size),
                        }
                    }));
            Some(self.unwrapped(row, (shown, own), (&info, right, limit), view.clone(), window))
        } else if let Some(media) = visual.filter(|media| media.note) {
            let size = fit(media.width, media.height, st::maxVideoMessageSize, limit);
            let shown = self.visual(row, media, size, [size.0 / 2.; 4], view.clone());
            let shown = div().relative().child(shown);
            Some(self.unwrapped(row, (shown, size.0), (&info, right, limit), view.clone(), window))
        } else if grouped && !text && !headed {
            let (grid, _) = self.grid(parts, group_width, corners, view.clone());
            Some(grid.child(info.over(side)).into_any_element())
        } else if let Some(media) = visual.filter(|_| !text && !headed) {
            let limit_side = if media.kind == Kind::Photo { st::maxMediaSize } else { st::maxGifSize };
            let size = fit(media.width, media.height, limit_side, limit);
            Some(self.visual(row, media, size, corners, view.clone()).child(info.over(side)).into_any_element())
        } else if let Some(place) = row.place.as_ref().filter(|_| !headed && place_words.as_ref().is_some_and(|words| words.is_empty())) {
            let map = self.place_map(row, place, place::map_size(limit), corners, view.clone());
            Some(map.child(info.over(side)).into_any_element())
        } else {
            None
        };
        let content = if let Some(bare) = bare {
            let reactions = self.reactions(row, side, view.clone());
            let own = visual.map_or(st::msgMinWidth, |media| {
                let most = if media.kind == Kind::Photo { st::maxMediaSize } else { st::maxGifSize };
                fit(media.width, media.height, most, limit).0
            });
            let own = if grouped { group_width } else { own };
            let buttons = self.buttons(row, own.max(wanted.min(limit)), corners, small, view.clone());
            div()
                .flex()
                .flex_col()
                .when(right, |s| s.items_end())
                .child(bare)
                .children(reactions)
                .children(buttons)
                .into_any_element()
        } else {
            let padding = st::msgPadding;
            let grid = grouped.then(|| {
                let edges = [
                    if headed { 0. } else { corners[0] },
                    if headed { 0. } else { corners[1] },
                    if text { 0. } else { corners[2] },
                    if text { 0. } else { corners[3] },
                ];
                self.grid(parts, group_width, edges, view.clone())
            });
            let shape = visual.filter(|_| !grouped).map(|media| {
                let limit_side = if media.kind == Kind::Photo { st::maxMediaSize } else { st::maxGifSize };
                fit(media.width, media.height, limit_side, limit)
            });
            let shape = shape.or(row.place.as_ref().map(|_| place::map_size(limit)));
            // Pictures do not follow the tail.
            let shape = shape.or(grid.as_ref().map(|(_, height)| (group_width, *height)));
            if tailed {
                corners[bottom] = 0.;
            }
            let mut bubble = div()
                .relative()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(px(shape.map_or(wanted.min(limit), |size| size.0)))
                .bg(color(side.bg))
                .rounded_tl(px(corners[0]))
                .rounded_tr(px(corners[1]))
                .rounded_br(px(corners[2]))
                .rounded_bl(px(corners[3]));
            if tailed {
                let icon = match (row.outgoing, right) {
                    (true, true) => st::historyBubbleTailOutRight,
                    (true, false) => st::historyBubbleTailOutLeft,
                    _ => st::historyBubbleTailInLeft,
                };
                let shift = px(-icon_size(icon).0);
                bubble = bubble.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .map(|s| if right { s.right(shift) } else { s.left(shift) })
                        .child(glyph(icon)),
                );
            }
            // The width is given, a text is measured by it.
            let full = shape.map_or(wanted.min(limit), |size| size.0);
            let part = || {
                div().flex().flex_col().flex_shrink_0().w(px(full)).pl(px(padding.left)).pr(px(padding.right))
            };
            if headed {
                let mut head = part().pt(px(padding.top));
                if named && let Some(author) = author {
                    let peer = match author {
                        Peer::User(id) => Some(id),
                        Peer::Chat(id) => self.session.dialogs.get(&id).and_then(|chat| chat.peer_id),
                    };
                    let fg = NAMES[self.session.peer_color(author)];
                    let open = view.clone();
                    head = head.child(
                        line(st::msgNameFont)
                            .id(("author", row.id as u64))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = open.update(cx, |v, cx| v.show_peer(author, cx));
                            })
                            .flex()
                            .text_color(color(fg))
                            .child(self.badges.name_with(
                                ("sender-name", row.id as usize),
                                self.session.peer_name(author),
                                peer,
                                self.status_mark(author, Look::Usual),
                            )),
                    );
                }
                if let Some(forward) = &row.forward {
                    head = head.child(self.forward_line(forward, side.name, window));
                }
                if let Some(id) = row.reply {
                    head = head.child(self.reply_block(row, id, side, false, view.clone()));
                }
                bubble = bubble.child(head.when(visual.is_some(), |s| s.pb(px(st::mediaInBubbleSkip))));
            }
            if let Some((grid, _)) = grid {
                bubble = bubble.child(grid.when(!text, |s| s.child(info.over(side))));
            } else if let (Some(media), Some(size)) = (visual, shape) {
                let edges = [
                    if headed { 0. } else { corners[0] },
                    if headed { 0. } else { corners[1] },
                    if text { 0. } else { corners[2] },
                    if text { 0. } else { corners[3] },
                ];
                let picture = self.visual(row, media, size, edges, view.clone());
                bubble = bubble.child(picture.when(!text, |s| s.child(info.over(side))));
            }
            if let Some(media) = file {
                bubble = bubble.child(
                    part()
                        .when(!headed, |s| s.pt(px(padding.top)))
                        .when(!text, |s| s.pb(px(padding.bottom)).pr(px(padding.right + info.width / 2.)))
                        .child(self.file_block(row, media, side, view.clone())),
                );
            }
            if let Some(call) = row.call {
                bubble = bubble.child(self.call_block(row, call, chat, side, headed, view.clone()));
            }
            if let Some(poll) = &row.poll {
                let inner = full - padding.left - padding.right;
                let block = self.poll_block(row, poll, side, inner, headed, info.width + st::msgDateSpace, window, view.clone());
                bubble = bubble.child(part().child(block));
            }
            if let Some(contact) = &row.contact {
                let inner = full - padding.left - padding.right;
                let block = self.contact_block(row, contact, side, inner, window, view.clone());
                bubble = bubble.child(
                    part().pt(px(if headed { st::mediaInBubbleSkip } else { padding.top })).pb(px(padding.bottom + height(st::msgDateFont))).child(block),
                );
            }
            if let (Some(place), Some(words)) = (&row.place, &place_words) {
                let edge = |i: usize, bare: bool| if bare { corners[i] } else { 0. };
                let edges = [edge(0, !headed), edge(1, !headed), edge(2, words.is_empty()), edge(3, words.is_empty())];
                let map = self.place_map(row, place, place::map_size(limit), edges, view.clone());
                if words.is_empty() {
                    bubble = bubble.child(map.child(info.over(side)));
                } else {
                    let inner = full - padding.left - padding.right;
                    let text = self.place_text(words, side, inner, info.width + st::msgDateSpace, window);
                    bubble = bubble.child(map).child(part().pt(px(st::mediaInBubbleSkip)).pb(px(padding.bottom)).child(text));
                }
            }
            let reactions = self.reactions(row, side, view.clone());
            if text || reactions.is_some() {
                let apart = reactions.is_some() || page.is_some_and(|page| !page.above);
                let reserve = if apart { 0. } else { info.width + st::msgDateSpace };
                let mut body = part()
                    .pb(px(padding.bottom))
                    .when(!headed || visual.is_some(), |s| s.pt(px(padding.top)))
                    .when(file.is_some(), |s| s.pt_0());
                let inner = full - padding.left - padding.right;
                let preview = page.map(|page| {
                    let block = self.page_block(row, page, side, inner, window, view.clone());
                    // The time stands under the preview.
                    let under = !page.above && reactions.is_none();
                    div()
                        .flex_shrink_0()
                        .map(|s| if page.above { s.pb(px(st::mediaInBubbleSkip)) } else { s.pt(px(st::mediaInBubbleSkip)) })
                        .when(under, |s| s.pb(px(height(st::msgDateFont))))
                        .child(block)
                });
                let (over, under) = if page.is_some_and(|page| page.above) { (preview, None) } else { (None, preview) };
                body = body.children(over);
                if text {
                    body = body.child(
                        div()
                            .flex_shrink_0()
                            .w(px(full - padding.left - padding.right))
                            .child(self.text_block(words, side, reserve, view.clone(), window, true)),
                    );
                }
                body = body.children(under);
                if let Some(reactions) = reactions {
                    // The time stands after the last of them.
                    let place = div().w(px(info.width + st::msgDateSpace)).h(px(20.));
                    body = body.child(reactions.child(place));
                }
                bubble = bubble.child(body);
            }
            let named_place = place_words.as_ref().is_some_and(|words| !words.is_empty() && !words.is_live());
            if text || file.is_some() || row.poll.is_some() || row.contact.is_some() || named_place {
                bubble = bubble.child(
                    div()
                        .absolute()
                        .right(px(padding.right - st::msgDateDelta.x))
                        .bottom(px(padding.bottom - st::msgDateDelta.y))
                        .child(info.show(side, false)),
                );
            }
            bubble = bubble.children(row.poll.as_ref().and_then(|_| self.fireworks(row.id)));
            let mut under = corners;
            under[bottom] = if below { small } else { large };
            match self.buttons(row, full, under, small, view.clone()) {
                Some(buttons) => div().flex().flex_col().child(bubble).child(buttons).into_any_element(),
                None => bubble.into_any_element(),
            }
        };

        let id = row.id;
        let (menu, photo_view) = (view.clone(), view.clone());
        let cover = self.selection_cover(id, view.clone());
        let ready = row.id > 0 && row.status.is_empty();
        let shift = if right { self.selection_shift() } else { 0. };
        let mut place = div()
            .id(("message", row.id as u64))
            .relative()
            .left(px(-shift))
            .flex()
            .items_end()
            .pt(px(if above { st::msgMarginTopAttached } else { margin.top }))
            .pb(px(margin.bottom))
            .map(|s| {
                if right {
                    s.justify_end().pl(px(margin.right)).pr(px(margin.left))
                } else {
                    s.pl(px(margin.left)).pr(px(margin.right))
                }
            });
        if ready {
            place = place
                .on_mouse_down(gpui::MouseButton::Right, move |event: &gpui::MouseDownEvent, _, cx| {
                    let _ = menu.update(cx, |v, cx| v.open_message_menu(id, event.position, cx));
                })
                .on_click(move |event, window, cx| {
                    if event.click_count() == 2 {
                        let _ = view.update(cx, |v, cx| {
                            if v.selecting.text.is_some() || v.selecting.on() {
                                return;
                            }
                            v.focus.focus(window);
                            v.set_reply(Some(id), cx);
                        });
                    }
                });
        }
        if faced {
            place = place.child(
                div()
                    .flex_shrink_0()
                    .w(px(st::msgPhotoSkip))
                    .children(author.filter(|_| !below).map(|author| {
                        let view = photo_view.clone();
                        div()
                            .id(("author-photo", row.id as u64))
                            .cursor_pointer()
                            .child(self.userpic(author, st::msgPhotoSize))
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |v, cx| v.show_peer(author, cx));
                            })
                    })),
            );
        }
        let mut whole = div().relative().flex_shrink_0().w_full().child(self.watch_row(id)).child(place.child(content));
        if ready {
            whole = whole.children(self.selection_check(id, width, wide)).children(cover);
        }
        item.child(whole)
    }

    fn service_text(&self, row: &Row) -> String {
        let who = sender(row).map(|peer| self.session.peer_name(peer)).unwrap_or_default();
        if who.is_empty() || row.body.contains('«') { row.body.clone() } else { format!("{who}: {}", lower(&row.body)) }
    }
}

fn lower(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// Checked together with the window.
pub(super) fn check() {
    album::check();
    forum::check();
    widgets::check();
    extras::check();
    poll::check();
    assert_eq!(call_length(65, false), "1 мин 5 сек");
    assert_eq!((call_length(120, true).as_str(), call_length(21, false).as_str()), ("2 minutes", "21 секунда"));
    assert_eq!(large_emoji("👍"), Some(1));
    assert_eq!(large_emoji("👨‍👩‍👧❤️"), Some(2));
    assert_eq!(large_emoji("👍👍👍👍"), None);
    assert_eq!(large_emoji("12"), None);
    assert_eq!(fit(1000, 500, 430., 430.), (430., 215.));
    assert_eq!(fit(1000, 500, 430., 200.), (200., 100.));
    assert_eq!(fit(200, 100, 430., 430.), (200., 100.));
    let text = "жир код";
    let marks = vec![(0..6, Mark::Bold), (0..13, Mark::Italic), (7..13, Mark::Mono)];
    let parts = runs(text, &marks, IN, true);
    assert_eq!(parts.iter().map(|run| run.len).collect::<Vec<_>>(), [6, 1, 6]);
    assert_eq!(parts[2].font.family.as_ref(), "Consolas");
    assert_eq!((short_count(999), short_count(1200), short_count(3_000_000)), ("999".into(), "1.2K".into(), "3M".into()));
    assert_eq!(duration(3725), "1:02:05");
}

//! Topics of a group, by `dialogs_topics_view.cpp` and `data_forum_topic.cpp`.

use super::original::*;
use super::*;
use komaru_desktop::telegram::{Peer, Topic};
use komaru_style as st;

/// The width of the list of chats while topics are at its side.
pub(super) fn narrow_width() -> f32 {
    st::defaultDialogRow.padding.left * 2. + st::defaultDialogRow.photoSize
}

/// The row of a topic is as high as the one of a chat.
pub(super) fn topic_row() -> st::DialogRow {
    st::DialogRow { height: st::dialogsRowHeight, ..st::forumTopicRow }
}

/// Bubbles by `ForumTopicIcon`, the window takes blue for red in such images.
fn bubble(color: i64) -> Arc<gpui::Image> {
    macro_rules! art {
        ($name:literal) => {
            include_str!(concat!("../../../../Resources/art/topic_icons/", $name, ".svg"))
        };
    }
    static BUBBLES: LazyLock<Vec<(i64, Arc<gpui::Image>)>> = LazyLock::new(|| {
        [
            (0x6FB9F0, art!("blue")),
            (0xFFD67E, art!("yellow")),
            (0xCB86DB, art!("violet")),
            (0x8EEE98, art!("green")),
            (0xFF93B2, art!("rose")),
            (0xFB6F5F, art!("red")),
            (0, art!("gray")),
        ]
        .into_iter()
        .map(|(color, source)| {
            let mut parts = source.split('#');
            let mut swapped = parts.next().unwrap_or_default().to_owned();
            for part in parts {
                swapped.push('#');
                let digits = part.bytes().take_while(u8::is_ascii_hexdigit).count();
                match digits {
                    6 => swapped += &format!("{}{}{}{}", &part[4..6], &part[2..4], &part[..2], &part[6..]),
                    3 => swapped += &format!("{}{}{}{}", &part[2..3], &part[1..2], &part[..1], &part[3..]),
                    _ => swapped += part,
                }
            }
            let bytes = swapped.into_bytes();
            (color, Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, bytes)))
        })
        .collect()
    });
    let found = BUBBLES.iter().find(|(own, _)| *own == color).unwrap_or(&BUBBLES[BUBBLES.len() - 1]);
    found.1.clone()
}

/// The first letter that is not an emoji.
fn letter(name: &str) -> String {
    let found = emoji::find(name);
    let inside = |at: usize| found.iter().any(|(range, _)| range.contains(&at));
    let mut letters = name.char_indices().filter(|(at, c)| c.is_alphanumeric() && !inside(*at));
    letters.next().map(|(_, c)| c.to_string()).unwrap_or_default()
}

pub(super) fn topic_icon(topic: &Topic, size: f32, fg: gpui::Rgba) -> Div {
    let base = div().relative().flex_shrink_0().size(px(size));
    if topic.general {
        return base.child(gpui::svg().path("topic_general").size_full().text_color(fg));
    }
    if let Some(id) = topic.icon {
        return base.text_color(fg).child(emoji::custom(id, "", size));
    }
    let style = st::defaultForumTopicIcon;
    let part = size / style.size;
    base.child(gpui::img(bubble(topic.color)).size_full()).child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(style.textTop * part))
            .text_center()
            .text_size(px(real_size(style.font.size) * part))
            .line_height(px(height(style.font) * part))
            .font_weight(bold())
            .text_color(gpui::white())
            .child(letter(&topic.dialog.title)),
    )
}

impl LiveWindow {
    /// Names of topics in the row of their group, the ones with something new are bold.
    pub(super) fn topics_line(&self, chat: i64, look: Look) -> Div {
        let row = st::forumDialogRow;
        let fg = color(look.pick(st::dialogsTextFg, st::dialogsTextFgOver, st::dialogsTextFgActive));
        let strong = color(look.pick(st::dialogsNameFg, st::dialogsNameFgOver, st::dialogsNameFgActive));
        let base = line(st::dialogsTextFont)
            .flex()
            .w_full()
            .h(px(row.topicsHeight))
            .overflow_hidden()
            .gap(px(row.topicsSkip))
            .text_color(fg);
        let forum = self.session.forums.get(&chat);
        let topics: Vec<_> = forum.into_iter().flat_map(|forum| forum.shown()).take(12).collect();
        if topics.is_empty() {
            let done = forum.is_some_and(|forum| !forum.loading);
            let p = self.preferences;
            return base.child(if done { p.text("Нет тем", "No topics") } else { p.text("Загрузка…", "Loading…") });
        }
        base.children(topics.into_iter().map(|topic| {
            let fresh = topic.dialog.unread > 0;
            let fg = if fresh { strong } else { fg };
            div()
                .flex()
                .flex_shrink_0()
                .when(fresh, |s| s.font_weight(bold()).text_color(fg))
                .map(|s| {
                    if topic.general {
                        s.child("# ")
                    } else if topic.icon.is_some() {
                        s.child(topic_icon(topic, emoji::TEXT_SIZE, fg)).child(div().w(px(4.)).flex_shrink_0())
                    } else {
                        s
                    }
                })
                .child(topic.dialog.title.clone())
        }))
    }

    pub(super) fn close_forum(&mut self, cx: &mut Context<Self>) {
        if self.open_forum.take().is_some() {
            self.chats.reset(0);
            self.refresh(cx);
        }
    }

    /// Only userpics while topics are open.
    pub(super) fn narrow_row(&self, id: i64, now: i64) -> gpui::Stateful<Div> {
        let row = st::defaultDialogRow;
        let chat = &self.session.dialogs[&id];
        let look = if Some(id) == self.open_forum {
            Look::Active
        } else if self.hovered_chat == Some(id) {
            Look::Over
        } else {
            Look::Usual
        };
        let back = look.pick(st::dialogsBg, st::dialogsBgOver, st::dialogsBgActive);
        div()
            .id(("chat", id as usize))
            .relative()
            .w_full()
            .h(px(row.height))
            .cursor_pointer()
            .bg(color(back))
            .child(widgets::ripple(("chat", id), 0., st::dialogsRippleBg))
            .child(
                div()
                    .absolute()
                    .left(px(row.padding.left))
                    .top(px(row.padding.top))
                    .child(self.row_userpic(id, chat, back, now)),
            )
            .children(dialogs::counter(chat, look).map(|counter| {
                div()
                    .absolute()
                    .right(px(row.padding.left - 4.))
                    .bottom(px(row.padding.top - 2.))
                    .rounded_full()
                    .p(px(st::dialogsOnlineBadgeStroke))
                    .bg(color(back))
                    .child(counter)
            }))
    }

    /// Topics with the name of their group over them.
    pub(super) fn forum_panel(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let Some(dialog) = self.session.dialogs.get(&chat) else {
            return div();
        };
        let padding = st::topBarArrowPadding;
        let (status, active) = self.chat_status(chat, dialog);
        let skip = st::topBarHeight
            - padding.top
            - padding.bottom
            - height(st::dialogsTextFont)
            - height(st::semiboldFont);
        let header = div()
            .flex()
            .flex_shrink_0()
            .h(px(st::topBarHeight))
            .bg(color(st::topBarBg))
            .border_b(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .child(
                icon_button("close-forum", st::historyTopBarBack)
                    .on_click(cx.listener(|v, _, _, cx| v.close_forum(cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .pt(px(padding.top))
                    .pr(px(st::topBarNameRightPadding))
                    .child(
                        line(st::semiboldFont).flex().text_color(color(st::dialogsNameFg)).child(
                            self.badges.name_with(
                                ("forum-name", chat as usize),
                                self.chat_name(dialog),
                                dialog.peer_id,
                                self.status_mark(Peer::Chat(chat), Look::Usual),
                            ),
                        ),
                    )
                    .child(
                        line(st::dialogsTextFont)
                            .flex()
                            .mt(px(skip))
                            .text_color(color(if active { st::historyStatusFgActive } else { st::historyStatusFg }))
                            .child(elided(status)),
                    ),
            );
        let now = visuals::unix_now();
        let forum = self.session.forums.get(&chat);
        let complete = forum.is_some_and(|forum| forum.complete());
        let topics = forum.into_iter().flat_map(|forum| forum.shown());
        let rows: Vec<_> = topics
            .map(|topic| {
                let id = topic.id;
                self.thread_row(chat, &topic.dialog, Some(topic), now)
                    .on_hover(cx.listener(move |v, over: &bool, _, cx| {
                        if *over {
                            v.hovered_topic = Some(id);
                        } else if v.hovered_topic == Some(id) {
                            v.hovered_topic = None;
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |v, _, _, cx| v.open_chat(chat, id, cx)))
            })
            .collect();
        let view = cx.weak_entity();
        // More of them are asked for when the end is seen.
        let more = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                if bounds.intersects(&window.content_mask().bounds) {
                    let view = view.clone();
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |v, cx| {
                            v.session.load_topics(chat);
                            v.flush_requests(cx);
                        });
                    });
                }
            },
        )
        .w_full()
        .h(px(20.))
        .flex_shrink_0();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .border_l(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .child(header)
            .child(
                div()
                    .id("topics")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .when(!complete, |s| s.child(more)),
            )
    }
}

/// Checked together with the window.
pub(super) fn check() {
    assert_eq!((letter("🐱 кот"), letter("#3 а"), letter("👍")), ("к".into(), "3".into(), String::new()));
}

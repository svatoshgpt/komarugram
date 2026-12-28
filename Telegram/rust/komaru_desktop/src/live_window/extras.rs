//! Previews of links and buttons of bots, by `history_view_web_page.cpp` and
//! `ReplyKeyboard`, and everything about opening links.

use super::message::{NAMES, Side, fit, natural_width, sender, shown_text};
use super::original::*;
use super::popups::Popup;
use super::*;
use gpui::{AnyElement, ClipboardItem, WeakEntity};
use komaru_desktop::telegram::{Kind, LinkPage, Mark, Press, Row, username};
use komaru_style as st;
use std::rc::Rc;

/// Lines of a preview with the name of the site and the title.
const LINES: usize = 5;

fn line_height() -> f32 {
    height(st::webPageTitleFont).max(height(st::webPageDescriptionFont))
}

/// An address without parts that say nothing.
fn plain(url: &str) -> String {
    let url = url.trim().to_lowercase();
    let short = ["https://", "http://", "mailto:"].iter().find_map(|start| url.strip_prefix(start));
    short.unwrap_or(&url).trim_end_matches('/').to_owned()
}

/// Whether the text does not say where the link goes.
pub(super) fn hidden_link(text: &str, url: &str) -> bool {
    !text.starts_with('@') && plain(text) != plain(url)
}

fn text_size(font: st::Font) -> f32 {
    real_size(font.size)
}

/// How many lines a text takes.
fn count_lines(window: &Window, text: &str, bold_text: bool, width: f32) -> usize {
    if text.is_empty() {
        return 0;
    }
    let marks = if bold_text { vec![(0..text.len(), Mark::Bold)] } else { vec![] };
    let size = text_size(st::webPageTitleFont);
    let (text, runs) = shown_text(window, text, &marks, size);
    let lines = window.text_system().shape_text(text.into(), px(size), &runs, Some(px(width)), None);
    lines.into_iter().flatten().map(|line| line.wrap_boundaries().len() + 1).sum()
}

impl LiveWindow {
    fn page_picture<'a>(&self, page: &'a LinkPage) -> Option<&'a komaru_desktop::telegram::Media> {
        page.picture.as_ref().filter(|_| !self.preferences.disable_previews)
    }

    /// The width of a preview when nothing limits it.
    pub(super) fn page_width(&self, page: &LinkPage, window: &Window) -> f32 {
        let size = text_size(st::webPageTitleFont);
        let bold = |text: &str| natural_width(window, text, &vec![(0..text.len(), Mark::Bold)], size);
        let mut width = bold(&page.site).max(bold(&page.title));
        width = width.max(natural_width(window, &page.about, &vec![], size));
        if let Some(picture) = self.page_picture(page) {
            if page.large {
                width = width.max(fit(picture.width, picture.height, st::maxMediaSize, st::msgMaxWidth).0);
            } else {
                width += st::webPagePhotoDelta + LINES as f32 * line_height();
            }
        }
        width + st::historyPagePreview.padding.left + st::historyPagePreview.padding.right + 2.
    }

    pub(super) fn page_block(
        &self,
        row: &Row,
        page: &LinkPage,
        side: Side,
        full: f32,
        window: &Window,
        view: WeakEntity<Self>,
    ) -> AnyElement {
        let padding = st::historyPagePreview.padding;
        let accent = match sender(row) {
            Some(author) if !row.outgoing => NAMES[self.session.peer_color(author)],
            _ => side.name,
        };
        let inner = full - padding.left - padding.right;
        let step = line_height();
        let site = usize::from(!page.site.is_empty());
        let picture = self.page_picture(page);
        let small = picture.filter(|_| !page.large);
        // The small picture is as high as the text at its side.
        let (mut size, mut width, mut title, mut about);
        let mut lines = LINES;
        loop {
            size = small.map(|picture| {
                let high = lines as f32 * step;
                let ratio = picture.width.max(1) as f32 / picture.height.max(1) as f32;
                ((high * ratio).min(high).max(step).round(), high)
            });
            width = inner - size.map_or(0., |(w, _)| w + st::webPagePhotoDelta);
            title = count_lines(window, &page.title, true, width).min(2);
            about = count_lines(window, &page.about, false, width).min(LINES - site - title);
            if size.is_none() || site + title + about >= lines || lines <= 2 {
                break;
            }
            lines -= 1;
        }
        let large = picture.filter(|_| page.large);
        let any = site + title + about > 0;
        let part = |text: &str, lines: usize| {
            div()
                .w(px(width))
                .text_size(px(text_size(st::webPageTitleFont)))
                .line_height(px(step))
                .line_clamp(lines)
                .text_ellipsis()
                .child(text.to_owned())
        };
        let texts = div()
            .flex()
            .flex_col()
            .w(px(width))
            .when(site > 0, |s| {
                s.child(part(&page.site, 1).font_weight(bold()).text_color(color(accent)))
            })
            .when(title > 0, |s| {
                let fg = if site > 0 { side.text } else { accent };
                s.child(part(&page.title, title).font_weight(bold()).text_color(color(fg)))
            })
            .when(about > 0, |s| s.child(part(&page.about, about).text_color(color(side.text))));
        let url = page.url.clone();
        let hidden = !row.marks.iter().any(|(range, _)| {
            row.body.get(range.clone()).is_some_and(|text| !hidden_link(text, &url))
        });
        div()
            .id(("link-preview", row.id as u64))
            .relative()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(full))
            .pl(px(padding.left))
            .pr(px(padding.right))
            .pt(px(padding.top))
            .pb(px(padding.bottom))
            .rounded(px(5.))
            .overflow_hidden()
            .bg(gpui::Hsla::from(color(accent)).opacity(0.12))
            .cursor_pointer()
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(color(accent)))
            .child(
                div().flex().justify_between().child(texts).children(small.zip(size).map(|(picture, (w, h))| {
                    let corners = [st::roundRadiusSmall; 4];
                    let id = picture.thumb.unwrap_or(-picture.id);
                    div()
                        .relative()
                        .flex_shrink_0()
                        .w(px(w))
                        .h(px(h))
                        .child(self.viewer.picture(id, picture.mini.clone(), corners, true))
                        .children(self.viewer.sharp(picture, (w, h), corners))
                })),
            )
            .children(large.map(|picture| {
                let (w, h) = fit(picture.width, picture.height, st::maxMediaSize, inner);
                let moving = matches!(picture.kind, Kind::Animation | Kind::Video);
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(w))
                    .h(px(h))
                    .when(any, |s| s.mt(px(st::mediaInBubbleSkip)))
                    .child(self.viewer.picture(
                        picture.thumb.unwrap_or(-picture.id),
                        picture.mini.clone(),
                        [st::roundRadiusSmall; 4],
                        true,
                    ))
                    .children(self.viewer.sharp(picture, (w, h), [st::roundRadiusSmall; 4]))
                    .when(moving, |s| {
                        s.child(
                            div().absolute().inset_0().flex().items_center().justify_center().child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(st::msgFileLayout.thumbSize))
                                    .rounded_full()
                                    .bg(color(st::msgDateImgBg))
                                    .child(glyph(st::historyFileThumbPlay)),
                            ),
                        )
                    })
            }))
            .on_click(move |_, _, cx| {
                let url = url.clone();
                let _ = view.update(cx, |v, cx| v.open_link(&url, hidden, cx));
            })
            .into_any_element()
    }

    /// The width that all buttons need.
    pub(super) fn buttons_width(row: &Row, window: &Window) -> f32 {
        let size = real_size(st::msgServiceFont.size);
        let widths = row.buttons.iter().map(|line| {
            let own = line
                .iter()
                .map(|(text, _)| natural_width(window, text, &vec![(0..text.len(), Mark::Bold)], size))
                .fold(0., f32::max);
            let count = line.len() as f32;
            count * (own + 2. * st::msgBotKbButton.padding + 8.) + (count - 1.) * st::msgBotKbButton.margin
        });
        widths.fold(0., f32::max)
    }

    /// Buttons under a message, `corners` are the ones of the message.
    pub(super) fn buttons(
        &self,
        row: &Row,
        width: f32,
        corners: [f32; 4],
        small: f32,
        view: WeakEntity<Self>,
    ) -> Option<Div> {
        if row.buttons.is_empty() {
            return None;
        }
        let style = st::msgBotKbButton;
        let last = row.buttons.len() - 1;
        let id = row.id;
        let lines = row.buttons.iter().enumerate().map(|(i, line)| {
            let count = line.len();
            let own = (width - (count as f32 - 1.) * style.margin) / count as f32;
            let buttons = line.iter().enumerate().map(|(j, (text, press))| {
                let left = if i == last && j == 0 { corners[3].max(small) } else { small };
                let right = if i == last && j + 1 == count { corners[2].max(small) } else { small };
                let icon = match press {
                    Press::Url(_) => Some(st::msgBotKbUrlIcon),
                    Press::Copy(_) => Some(st::msgBotKbCopyIcon),
                    _ => None,
                };
                let waiting = self.session.pressed.contains(&(id, i, j));
                let (press, view) = (press.clone(), view.clone());
                div()
                    .id(("bot-button", (i * 100 + j) as u64))
                    .relative()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .w(px(own))
                    .h(px(style.height))
                    .px(px(style.padding))
                    .rounded(px(small))
                    .rounded_bl(px(left))
                    .rounded_br(px(right))
                    .overflow_hidden()
                    .cursor_pointer()
                    .bg(color(st::msgServiceBg))
                    .hover(|s| s.bg(gpui::Hsla::from(color(st::msgServiceBg)).blend(color(st::msgBotKbOverBgAdd).into())))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(real_size(st::msgServiceFont.size)))
                            .line_height(px(height(st::msgServiceFont)))
                            .font_weight(bold())
                            .text_color(color(st::msgServiceFg))
                            .child(text.clone()),
                    )
                    .children(icon.map(|icon| {
                        let skip = px(st::msgBotKbIconPadding);
                        div().absolute().top(skip).right(skip).child(glyph(icon))
                    }))
                    .when(waiting, |s| {
                        let skip = px(st::msgBotKbIconPadding);
                        s.child(div().absolute().bottom(skip).right(skip).child(glyph(st::historySendingInvertedIcon)))
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = view.update(cx, |v, cx| v.press_button(id, (i, j), &press, cx));
                    })
            });
            div().id(("bot-line", i)).flex().gap(px(style.margin)).children(buttons)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .w(px(width))
                .pt(px(style.margin))
                .gap(px(style.margin))
                .children(lines),
        )
    }

    fn press_button(&mut self, message: i64, (row, column): (usize, usize), press: &Press, cx: &mut Context<Self>) {
        match press {
            Press::Url(url) => self.open_link(url, true, cx),
            Press::User(user) => self.open_user(*user, cx),
            Press::Copy(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.show_toast(self.preferences.text("Скопировано", "Copied"), cx);
            }
            Press::Callback(_) => {
                self.session.press(message, row, column);
                self.refresh(cx);
            }
            Press::Unknown => self.missing(cx),
        }
    }

    /// Opens a link, chats of Telegram stay in this window. An address that is
    /// not seen in the text is shown at first.
    pub(super) fn open_link(&mut self, url: &str, hidden: bool, cx: &mut Context<Self>) {
        const SAFE: [&str; 4] = ["http://", "https://", "tg://", "mailto:"];
        let lower = url.to_lowercase();
        if !SAFE.iter().any(|start| lower.starts_with(start)) {
            return;
        }
        if let Some((name, post)) = username(url) {
            self.session.open_username(name, post);
            return self.refresh(cx);
        }
        if !hidden {
            return cx.open_url(url);
        }
        let (p, own) = (self.preferences, url.to_owned());
        let popup = Popup {
            title: p.text("Открыть ссылку", "Open link").into(),
            about: url.chars().take(600).collect::<String>().into(),
            ok: Some((
                p.text("Открыть", "Open").into(),
                Rc::new(move |_, _, cx| {
                    cx.open_url(&own);
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    /// Answers of bots and chats that were found by links.
    pub(super) fn sync_links(&mut self, cx: &mut Context<Self>) {
        if let Some((chat, post)) = self.session.opened.take() {
            if self.settings {
                self.close_settings(cx);
            }
            if post.is_some() {
                self.open_chat(chat, 0, cx);
            } else {
                self.select(chat, cx);
            }
            if let Some(post) = post {
                self.jump_to(post, cx);
            }
        }
        if let Some(answer) = self.session.bot_answer.take() {
            if !answer.url.is_empty() {
                self.open_link(&answer.url, true, cx);
            } else if answer.alert {
                let popup = Popup {
                    about: answer.text.into(),
                    ok: Some(("OK".into(), Rc::new(|_, _, _| true))),
                    ..Default::default()
                };
                self.show_popup(popup, cx);
            } else {
                self.show_toast(answer.text, cx);
            }
        }
    }
}

/// Checked together with the window.
pub(super) fn check() {
    assert!(!hidden_link("t.me/komaru", "https://t.me/komaru/"));
    assert!(!hidden_link("@komaru", "https://t.me/komaru"));
    assert!(!hidden_link("a@b.c", "mailto:a@b.c"));
    assert!(hidden_link("bank.example", "https://evil.example"));
}

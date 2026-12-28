use super::original::*;
use super::visuals::*;
use super::*;
use komaru_style as st;

/// The name and the text of a chat at their places.
pub(super) fn row_lines(row: st::DialogRow, name: Div, text: Div) -> Div {
    let between = row.textTop - row.nameTop - height(st::semiboldFont);
    div()
        .flex()
        .flex_col()
        .size_full()
        .pl(px(row.nameLeft))
        .pr(px(row.padding.right))
        .pt(px(row.nameTop))
        .child(name.w_full())
        .child(text.w_full().mt(px(between)))
}

/// The userpic of a chat that is not of a person.
pub(super) fn special_userpic(icon: impl IntoElement, size: f32) -> Div {
    div()
        .size(px(size))
        .rounded(userpic_radius(size))
        .flex()
        .items_center()
        .justify_center()
        .bg(color(st::sideBarBg))
        .child(icon)
}

/// A bookmark, by `PaintSavedMessagesInner` of `empty_userpic.cpp`.
pub(super) fn saved_icon(size: f32) -> impl IntoElement {
    let line = (size * 0.045).round();
    let more = line % 2. + size % 2.;
    let width = (size * 0.15).round() * 2. + more;
    let height = (size * 0.19).round() * 2. + more;
    let add = (size * 0.064).round();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + gpui::point(px(x), px(y));
            let (left, top) = (((size - width) / 2.).floor(), ((size - height) / 2.).floor());
            let (right, bottom) = (left + width, top + height);
            let (middle, half) = (((left + right) / 2.).floor(), ((top + bottom) / 2.).floor());
            for points in [
                vec![at(left, half), at(left, top), at(right, top), at(right, half)],
                vec![at(left, half), at(left, bottom), at(middle, bottom - add), at(right, bottom), at(right, half)],
            ] {
                let mut path = gpui::PathBuilder::stroke(px(line));
                path.move_to(points[0]);
                points[1..].iter().for_each(|point| path.line_to(*point));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color(st::windowBgActive));
                }
            }
        },
    )
    .size(px(size))
    .flex_shrink_0()
}

/// How many messages are new.
pub(super) fn counter(d: &komaru_desktop::telegram::Dialog, look: Look) -> Option<Div> {
    if d.unread == 0 && !d.marked {
        return None;
    }
    let size = st::dialogsUnreadHeight;
    let count = if d.unread > 0 { d.unread.to_string() } else { String::new() };
    let background = if d.muted {
        look.pick(st::dialogsUnreadBgMuted, st::dialogsUnreadBgMutedOver, st::dialogsUnreadBgMutedActive)
    } else {
        look.pick(st::dialogsUnreadBg, st::dialogsUnreadBgOver, st::dialogsUnreadBgActive)
    };
    let fg = look.pick(st::dialogsUnreadFg, st::dialogsUnreadFgOver, st::dialogsUnreadFgActive);
    Some(
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .px(px(st::dialogsUnreadPadding))
            .h(px(size))
            .min_w(px(size))
            .rounded(px(size / 2.))
            .bg(color(background))
            .text_color(color(fg))
            .child(line(st::dialogsUnreadFont).child(count)),
    )
}

impl LiveWindow {
    pub(super) fn switch_panel(&self, ids: &[i64], index: usize, cx: &mut Context<Self>) -> Div {
        let rows = ids.iter().enumerate().filter_map(|(i, &id)| {
            let d = self.session.dialogs.get(&id)?;
            Some(
                div()
                    .id(("switch-chat", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .rounded_lg()
                    .when(i == index, |s| s.bg(rgb(colors::out_bubble())))
                    .hover(|s| s.bg(rgb(colors::field())))
                    .child(avatar(id, d, 34.))
                    .child(div().min_w_0().truncate().child(d.title.clone()))
                    .on_click(cx.listener(move |v, _, _, cx| v.select(id, cx))),
            )
        });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(gpui::rgba(0x00000066))
            .child(
                div()
                    .bg(rgb(colors::panel()))
                    .shadow_lg()
                    .rounded_xl()
                    .p_2()
                    .w(px(340.))
                    .max_w_full()
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .text_sm()
                            .text_color(rgb(colors::accent()))
                            .child(self.preferences.text("Недавние чаты", "Recent chats")),
                    )
                    .children(rows),
            )
    }

    pub(super) fn switch_chats(&mut self, cx: &mut Context<Self>) {
        self.menu = false;
        self.confirm_logout = false;
        if self.search_mode {
            self.toggle_search(cx);
        }
        self.open_forum = None;
        self.session.switch_list();
        self.chats.reset(0);
        self.refresh(cx);
    }

    fn menu_panel(&self, cx: &mut Context<Self>) -> Div {
        if self.session.calls.open {
            return self.call_panel(cx);
        }
        div()
    }

    pub(super) fn chat_row(&self, id: i64, now: i64) -> gpui::Stateful<Div> {
        self.thread_row(id, &self.session.dialogs[&id], None, now)
    }

    /// A chat or a topic of a forum.
    pub(super) fn thread_row(
        &self,
        id: i64,
        d: &komaru_desktop::telegram::Dialog,
        topic: Option<&komaru_desktop::telegram::Topic>,
        now: i64,
    ) -> gpui::Stateful<Div> {
        let key = id ^ topic.map_or(0, |topic| topic.id << 40);
        let forum = topic.is_none() && self.session.is_forum(id);
        let open = &self.session.history;
        let active = id == open.chat && topic.map_or(0, |topic| topic.id) == open.topic && !forum;
        let hovered = match topic {
            Some(topic) => self.hovered_topic == Some(topic.id),
            None => self.hovered_chat == Some(id),
        };
        let look = if active {
            Look::Active
        } else if hovered {
            Look::Over
        } else {
            Look::Usual
        };
        let row = match topic {
            Some(_) => forum::topic_row(),
            None if forum => st::forumDialogRow,
            None => st::defaultDialogRow,
        };
        let paint = |usual, over, active| color(look.pick(usual, over, active));

        // The name line from the right: the date, then the state of sending.
        let mut top = line(st::semiboldFont)
            .flex()
            .text_color(paint(st::dialogsNameFg, st::dialogsNameFgOver, st::dialogsNameFgActive));
        if topic.is_none() && (d.channel || !d.private) {
            let icons = if forum {
                st::dialogsForumIcon
            } else if d.channel {
                st::dialogsChannelIcon
            } else {
                st::dialogsChatIcon
            };
            top = top.child(glyph(look.icon(icons)).mr(px(st::dialogsChatTypeSkip)));
        }
        let mine = topic.is_none() && d.private && d.peer_id == Some(self.session.my_user());
        let title = if topic.is_some() { &d.title } else { self.chat_name(d) };
        let verified = d.face.verified
            || d.peer_id.filter(|_| d.private).is_some_and(|user| {
                self.session.faces.get(&user).is_some_and(|face| face.verified)
            });
        top = top.child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .child(self.badges.name_with(
                    ("dialog-name", key as usize),
                    title,
                    d.peer_id.filter(|_| !mine),
                    self.status_mark(komaru_desktop::telegram::Peer::Chat(id), look).filter(|_| !mine && topic.is_none()),
                ))
                .when(verified, |s| s.child(glyph(st::dialogsVerifiedIcon).ml(px(2.)))),
        );
        if topic.is_some_and(|topic| topic.closed) {
            top = top.child(glyph(look.icon(st::dialogsLockIcon)));
        }
        if d.last_outgoing && !mine && topic.is_none_or(|topic| !topic.closed) {
            let icons = if d.last_read() { st::dialogsReceivedIcon } else { st::dialogsSentIcon };
            top = top.child(
                div()
                    .flex_shrink_0()
                    .w(px(st::dialogsSendStateSkip))
                    .child(glyph(look.icon(icons))),
            );
        }
        let russian = self.preferences.text("ru", "en") == "ru";
        let mut date = dialog_date(d.last_date, now, russian);
        if self.preferences.seconds && date.contains(':') {
            date += &format!(":{:02}", d.last_date.rem_euclid(60));
        }
        if !date.is_empty() {
            // The date stands on the line of the name.
            let shift = height(st::semiboldFont) - descent(st::normalFont) - ascent(st::dialogsDateFont);
            top = top.child(
                line(st::dialogsDateFont)
                    .flex_shrink_0()
                    .ml(px(st::dialogsDateSkip))
                    .mt(px(shift))
                    .text_color(paint(
                        st::dialogsDateFg,
                        st::dialogsDateFgOver,
                        st::dialogsDateFgActive,
                    ))
                    .child(date),
            );
        }

        let draft = d.draft();
        let mut bottom = line(st::dialogsTextFont)
            .flex()
            .text_color(paint(st::dialogsTextFg, st::dialogsTextFgOver, st::dialogsTextFgActive));
        let service = paint(st::dialogsTextFgService, st::dialogsTextFgServiceOver, st::dialogsTextFgServiceActive);
        if let Some(doing) = self.session.doing(id).filter(|_| topic.is_none()) {
            let what = self.preferences.text(doing.what[0], doing.what[1]);
            let who = doing.who.filter(|_| !d.private).map(|who| self.session.peer_name(who));
            let who = who.and_then(|name| name.split_whitespace().next()).unwrap_or_default();
            bottom = bottom.text_color(service).child(elided(format!("{who} {what}…").trim_start().to_owned()));
        } else if !active
            && !forum
            && d.unread == 0
            && (!draft.text.is_empty() || draft.reply.is_some() || d.protected_draft())
        {
            let label = self.preferences.text("Черновик:\u{a0}", "Draft:\u{a0}");
            let fg = paint(st::dialogsDraftFg, st::dialogsDraftFgOver, st::dialogsDraftFgActive);
            bottom = bottom
                .child(div().flex_shrink_0().text_color(fg).child(label))
                .child(emoji::elided(&draft.text.replace('\n', " ")));
        } else {
            // Who has written, then a small picture, then the text.
            let writer = d.last_sender.filter(|_| !d.private && !d.channel && !d.service);
            let writer = writer.map(|peer| {
                if d.last_outgoing {
                    return self.preferences.text("Вы", "You").to_owned();
                }
                let name = self.session.peer_name(peer);
                name.split_whitespace().next().unwrap_or(name).to_owned()
            });
            if let Some(writer) = writer.filter(|writer| !writer.is_empty()) {
                bottom = bottom.child(
                    div().flex_shrink_0().max_w(px(140.)).truncate().text_color(service).child(format!("{writer}:\u{a0}")),
                );
            }
            if d.forwarded {
                bottom = bottom.child(
                    glyph(look.icon(st::dialogsMiniForward.icon)).mr(px(st::dialogsMiniForward.skipText)),
                );
            }
            let picture = d.media.as_ref().filter(|media| {
                use komaru_desktop::telegram::Kind;
                matches!(media.kind, Kind::Photo | Kind::Animation | Kind::Video)
                    && (media.thumb.is_some() || media.mini.is_some())
                    && !self.preferences.disable_previews
            });
            if let Some(media) = picture {
                let radius = if media.note { st::dialogsMiniPreview / 2. } else { st::dialogsMiniPreviewRadius };
                bottom = bottom.child(
                    div()
                        .flex_shrink_0()
                        .mt(px(st::dialogsMiniPreviewTop))
                        .mr(px(st::dialogsMiniPreviewSkip + st::dialogsMiniPreviewRight))
                        .size(px(st::dialogsMiniPreview))
                        .relative()
                        .child(if media.spoiler {
                            self.viewer.concealed(media, [radius; 4], None)
                        } else {
                            self.viewer.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), [radius; 4], true)
                        }),
                );
            }
            // Codes for signing in are not for everybody around.
            let service_chat = d.private && d.peer_id == Some(777_000);
            let hidden = |c: char| if service_chat && c.is_ascii_digit() { '•' } else { c };
            let shown: String = d.preview.chars().map(hidden).collect();
            bottom = bottom.child(
                emoji::elided_with(&shown, if service_chat { &[] } else { &d.custom }).when(d.label || d.service, |s| s.text_color(service)),
            );
        }
        let mut badge = None;
        if let Some(counter) = counter(d, look) {
            let (font, size) = (st::dialogsUnreadFont, st::dialogsUnreadHeight);
            let shift = ascent(st::dialogsTextFont)
                - ascent(font)
                - ((size - height(font)) / 2.).floor();
            badge = Some(counter.ml(px(st::dialogsUnreadPadding)).mt(px(shift)));
        } else if topic.map_or_else(|| d.pinned(self.session.list()), |topic| topic.pinned) && !self.search_mode {
            badge = Some(glyph(look.icon(st::dialogsPinnedIcon)).ml(px(st::dialogsUnreadPadding)));
        }
        for (count, icon) in [(d.mentions, st::dialogsUnreadMention), (d.reactions, st::dialogsUnreadReaction)] {
            if count > 0 {
                bottom = bottom.child(glyph(look.icon(icon)).ml(px(st::dialogsUnreadPadding)));
            }
        }
        bottom = bottom.children(badge);
        div()
            .id(("chat", key as usize))
            .relative()
            .w_full()
            .h(px(row.height))
            .cursor_pointer()
            .overflow_hidden()
            .bg(paint(st::dialogsBg, st::dialogsBgOver, st::dialogsBgActive))
            .child(widgets::ripple(("chat", key), 0., if look == Look::Active { st::dialogsRippleBgActive } else { st::dialogsRippleBg }))
            .child(
                div()
                    .absolute()
                    .left(px(row.padding.left))
                    .top(px(row.padding.top))
                    .child(match topic {
                        Some(topic) => {
                            let place = st::forumTopicIconPosition;
                            forum::topic_icon(topic, row.photoSize, paint(st::dialogsTextFg, st::dialogsTextFgOver, st::dialogsTextFgActive))
                                .ml(px(place.x))
                                .mt(px(place.y))
                        }
                        None => self.row_userpic(id, d, look.pick(st::dialogsBg, st::dialogsBgOver, st::dialogsBgActive), now),
                    }),
            )
            .map(|s| {
                if !forum {
                    return s.child(row_lines(row, top, bottom));
                }
                let between = row.textTop - row.nameTop - height(st::semiboldFont);
                s.child(
                    div()
                        .flex()
                        .flex_col()
                        .size_full()
                        .pl(px(row.nameLeft))
                        .pr(px(row.padding.right))
                        .pt(px(row.nameTop))
                        .child(top.w_full())
                        .child(self.topics_line(id, look).mt(px(between)))
                        .child(bottom.w_full()),
                )
            })
    }

    /// The userpic of a chat with its mark of being online.
    pub(super) fn row_userpic(
        &self,
        id: i64,
        d: &komaru_desktop::telegram::Dialog,
        back: st::Color,
        now: i64,
    ) -> Div {
        let size = st::defaultDialogRow.photoSize;
        let user = d.peer_id.filter(|_| d.private);
        let mine = user == Some(self.session.my_user());
        let deleted = user.and_then(|user| self.session.faces.get(&user)).is_some_and(|face| face.deleted);
        let online = !mine && user.is_some_and(|user| self.session.presence(user).online(now));
        let tinted = |icon: &'static [st::Part]| special_userpic(glyph(st::Icon(icon)), size);
        let picture = if mine {
            special_userpic(saved_icon(size), size)
        } else if user == Some(komaru_desktop::telegram::REPLIES) {
            tinted(const { &[st::Part { color: st::windowBgActive, ..st::dialogsRepliesUserpic.0[0] }] })
        } else if deleted {
            tinted(const { &[st::Part { color: st::windowBgActive, ..st::dialogsInaccessibleUserpic.0[0] }] })
        } else if self.session.is_forum(id) {
            // By `ForumUserpicRadiusMultiplier`.
            avatar_rounded(d, size, px(size * 0.3))
        } else {
            avatar(id, d, size)
        };
        div().relative().size(px(size)).child(picture).when(online, |s| {
            let (badge, stroke) = (st::dialogsOnlineBadgeSize, st::dialogsOnlineBadgeStroke);
            let diagonal = std::f32::consts::FRAC_1_SQRT_2;
            let radius = unscaled(userpic_radius(size));
            let inset = (radius * (1. - diagonal)).max((badge + stroke) * diagonal / 2.);
            let start = ((size - inset - badge / 2.) * ui_scale()).round() / ui_scale() - stroke / 2.;
            let fg = if self.session.history.chat == id {
                st::dialogsOnlineBadgeFgActive
            } else {
                st::dialogsOnlineBadgeFg
            };
            s.child(
                div()
                    .absolute()
                    .left(px(start))
                    .top(px(start))
                    .size(px(badge + stroke))
                    .rounded_full()
                    .bg(color(back))
                    .child(div().absolute().inset(px(stroke)).rounded_full().bg(color(fg))),
            )
        })
    }

    /// The archive is one more chat with the names of its chats.
    fn archive_row(&self, cx: &gpui::App) -> gpui::Stateful<Div> {
        let (row, archived) = (st::defaultDialogRow, self.session.archived);
        let name = if archived {
            self.preferences.text("Все чаты", "All chats")
        } else {
            self.preferences.text("Архив", "Archive")
        };
        let icon = if archived { st::topBarBack } else { st::dialogsArchiveUserpic };
        div()
            .id("archive")
            .relative()
            .flex_shrink_0()
            .w_full()
            .h(px(row.height))
            .cursor_pointer()
            .hover(|s| s.bg(color(st::dialogsBgOver)))
            .child(widgets::ripple("archive", 0., st::dialogsRippleBg))
            .child(
                div()
                    .absolute()
                    .left(px(row.padding.left))
                    .top(px(row.padding.top))
                    .child(special_userpic(glyph(icon), row.photoSize)),
            )
            .child(row_lines(
                row,
                line(st::semiboldFont).text_color(color(st::dialogsNameFg)).child(name),
                self.archive_text(archived, cx),
            ))
    }

    /// Chats with something new are bold.
    fn archive_text(&self, archived: bool, cx: &gpui::App) -> Div {
        let base = line(st::dialogsTextFont).flex().text_color(color(st::dialogsTextFg));
        if archived {
            return base;
        }
        let mut text = String::new();
        let mut marks = Vec::new();
        for (name, unread) in self.session.archived_names() {
            if !text.is_empty() {
                text += ", ";
            }
            let from = text.len();
            text += name;
            let (fg, weight) = if unread {
                (st::dialogsNameFg, bold())
            } else {
                (st::dialogsTextFg, gpui::FontWeight::NORMAL)
            };
            marks.push((
                from..text.len(),
                gpui::HighlightStyle {
                    color: Some(color(fg).into()),
                    font_weight: Some(weight),
                    ..Default::default()
                },
            ));
        }
        let count = self.session.archived_unread();
        let size = st::dialogsUnreadHeight;
        let row = st::defaultDialogRow;
        let digits = count.to_string().len() as f32 * real_size(st::dialogsUnreadFont.size) * 0.62;
        let badge = if count > 0 { (digits + st::dialogsUnreadPadding * 2.).max(size) + st::dialogsUnreadPadding } else { 0. };
        let width = self.list_width - row.nameLeft - row.padding.right - badge - 2.;
        // Names can be bold, so all of them are measured as bold ones.
        let mut font = gpui::font(FAMILY);
        font.weight = bold();
        let mut wrapper = cx.text_system().line_wrapper(font, px(real_size(st::dialogsTextFont.size)));
        let shown = wrapper.truncate_line(text.into(), px(width.max(0.)), "…", &mut Vec::new());
        let end = shown.len();
        marks.retain(|(range, _)| range.start < end);
        if let Some((range, _)) = marks.last_mut() {
            range.end = range.end.min(end);
            if shown.ends_with('…') {
                range.end = end;
            }
        }
        base.child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(gpui::StyledText::new(shown).with_highlights(marks)),
        )
        .when(count > 0, |s| {
            s.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .ml(px(st::dialogsUnreadPadding))
                    .px(px(st::dialogsUnreadPadding))
                    .h(px(size))
                    .min_w(px(size))
                    .rounded_full()
                    .bg(color(st::dialogsUnreadBgMuted))
                    .text_color(color(st::dialogsUnreadFg))
                    .child(line(st::dialogsUnreadFont).child(count.to_string())),
            )
        })
    }

    pub(super) fn dialogs(&self, cx: &mut Context<Self>) -> Div {
        let mut panel = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(st::dialogsBg))
            .text_size(px(real_size(st::normalFont.size)))
            .border_r_1()
            .border_color(color(st::shadowFg));
        if self.menu && self.session.calls.open {
            return panel.child(self.menu_panel(cx));
        }
        let forum = self.open_forum.filter(|_| !self.search_mode);
        let mut bar = div()
            .h(px(HEADER))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl(px(st::dialogsFilterPadding.x))
            .pr(px(st::dialogsFilterSkip + st::dialogsFilterPadding.x))
            .gap(px(st::dialogsFilterPadding.x));
        if self.search_mode {
            let field = st::dialogsFilter;
            bar = bar
                .when(self.strip_width() == 0., |s| {
                    s.child(
                        icon_button("open-menu", st::dialogsMenuToggle)
                            .on_click(cx.listener(|v, _, _, cx| v.toggle_menu(cx))),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .map(at_top)
                        .mt(px(((HEADER - field.heightMin) / 2.).floor()))
                        .h(px(field.heightMin))
                        .pl(px(field.textMargins.left))
                        .rounded(px(field.heightMin / 2.))
                        .bg(color(field.textBgActive))
                        .overflow_hidden()
                        .child(
                            self.covered_input(self.preferences.text("Поиск", "Search"))
                                .unwrap_or_else(|| self.input(cx)),
                        )
                        .child(
                            div()
                                .id("cancel-search")
                                .flex_shrink_0()
                                .cursor_pointer()
                                .child(search::cross(st::dialogsCancelSearch))
                                .on_click(cx.listener(|v, _, _, cx| v.toggle_search(cx))),
                        ),
                );
        } else if forum.is_some() {
            bar = bar.when(self.strip_width() == 0., |s| {
                s.child(
                    icon_button("open-menu", st::dialogsMenuToggle)
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_menu(cx))),
                )
            });
        } else {
            bar = bar
                .when(self.strip_width() == 0., |s| {
                    s.child(
                        icon_button("open-menu", st::dialogsMenuToggle)
                            .on_click(cx.listener(|v, _, _, cx| v.toggle_menu(cx))),
                    )
                })
                .child({
                    let field = st::dialogsFilter;
                    div()
                        .id("search")
                        .flex_1()
                        .map(at_top)
                        .mt(px(((HEADER - field.heightMin) / 2.).floor()))
                        .h(px(field.heightMin))
                        .pl(px(field.textMargins.left + field.placeholderMargins.left))
                        .pt(px(field.textMargins.top))
                        .rounded(px(field.heightMin / 2.))
                        .bg(color(field.textBg))
                        .text_color(color(field.placeholderFg))
                        .cursor_text()
                        .child(
                            line(field.placeholderFont)
                                .child(self.preferences.text("Поиск", "Search")),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_search(cx)))
                });
        }
        panel = panel.child(bar);
        if self.search_mode {
            return panel.child(self.search_panel(cx));
        }
        if !self.search_mode && (self.session.archived || self.session.folder == komaru_desktop::telegram::MAIN) {
            panel = panel.child(
                self.archive_row(cx).on_click(cx.listener(|v, _, _, cx| v.switch_chats(cx))),
            );
        }
        let view = cx.weak_entity();
        let now = unix_now();
        let items = list(self.chats.clone(), move |index, _, cx| {
            let weak = view.clone();
            view.read_with(cx, |shell, _| {
                let Some(&id) = shell.session.order.get(index) else {
                    return div().into_any_element();
                };
                let hover = weak.clone();
                let row = if forum.is_some() { shell.narrow_row(id, now) } else { shell.chat_row(id, now) };
                row
                    .on_hover(move |over, _, cx| {
                        let _ = hover.update(cx, |v, cx| {
                            if *over {
                                v.hovered_chat = Some(id);
                            } else if v.hovered_chat == Some(id) {
                                v.hovered_chat = None;
                            }
                            cx.notify();
                        });
                    })
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |v, cx| v.select(id, cx));
                    })
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        });
        if self.session.order.is_empty() {
            let status = if self.session.searching {
                self.preferences.text("Поиск…", "Searching…")
            } else if self.search_mode {
                self.preferences.text("Ничего не найдено", "No results")
            } else if self.session.loading_chats() {
                self.preferences.text("Загрузка…", "Loading…")
            } else if self.session.archived {
                self.preferences.text("Архив пуст", "Archive is empty")
            } else {
                self.preferences.text("Нет чатов", "No chats")
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .text_color(rgb(colors::muted()))
                    .child(status),
            );
        } else {
            panel = panel.child(div().flex().min_h_0().flex_1().child(items.size_full())).child({
                let view = cx.weak_entity();
                let chats = scrollbar::Scrolled::Rows(self.chats.clone());
                scrollbar::scrollbar_with("chats", st::defaultScrollArea, chats, 0., move |cx| {
                    let view = view.clone();
                    cx.defer(move |cx| {
                        let _ = view.update(cx, |v, cx| {
                            let end = v.chats.logical_scroll_top().item_ix + v.viewport_rows;
                            v.chats_scrolled(end, cx);
                        });
                    });
                })
            });
        }
        if !self.search_mode
            && self.session.more_available()
            && self.session.order.len() < self.viewport_rows
        {
            panel = panel.child(
                auth_link("more", "Загрузить ещё")
                    .py_2()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.session.load_more();
                        v.refresh(cx);
                    })),
            );
        }
        match forum {
            Some(id) => div()
                .flex()
                .size_full()
                .bg(color(st::dialogsBg))
                .child(div().h_full().flex_shrink_0().w(px(forum::narrow_width())).child(panel))
                .child(self.forum_panel(id, cx)),
            None => panel,
        }
    }
}

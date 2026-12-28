//! What is over the messages, by `history/view/history_view_top_bar_widget.cpp`
//! and the bars that `HistoryWidget::updateControlsGeometry` puts under it.

use super::original::*;
use super::popups::{menu_box, menu_item};
use super::*;
use gpui::{AnyElement, Corner, Pixels, Point, anchored, deferred};
use komaru_desktop::preferences::Preferences;
use komaru_desktop::telegram::{Dialog, Peer, Presence};
use komaru_style as st;

/// Menus that hang on a button.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Chat(Point<Pixels>),
    Bot(Point<Pixels>),
}

/// "1 минуту", "2 минуты", "5 минут".
pub(super) fn plural(count: i64, forms: [&str; 3]) -> String {
    let (tens, ones) = (count.unsigned_abs() % 100, count.unsigned_abs() % 10);
    let form = match (tens, ones) {
        (11..=14, _) => 2,
        (_, 1) => 0,
        (_, 2..=4) => 1,
        _ => 2,
    };
    format!("{} {}", spaced(count), forms[form])
}

/// 12 345 with spaces.
pub(super) fn spaced(count: i64) -> String {
    let digits = count.to_string();
    let mut result = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) && c.is_ascii_digit() {
            result.push('\u{a0}');
        }
        result.push(c);
    }
    result
}

/// By `Data::OnlineText`.
pub(super) fn online_text(presence: Presence, now: i64, p: Preferences) -> String {
    status_text(presence, now, p, false)
}

pub(super) fn status_text(presence: Presence, now: i64, p: Preferences, full: bool) -> String {
    let seen = match presence {
        Presence::Bot => return p.text("бот", "bot").into(),
        Presence::Service(true) => return p.text("сервисные уведомления", "service notifications").into(),
        Presence::Service(false) => return p.text("поддержка", "support").into(),
        Presence::Online(_) if presence.online(now) => return p.text("в сети", "online").into(),
        Presence::Recently => return p.text("был(а) недавно", "last seen recently").into(),
        Presence::Week => return p.text("был(а) на этой неделе", "last seen within a week").into(),
        Presence::Month => return p.text("был(а) в этом месяце", "last seen within a month").into(),
        Presence::Online(till) | Presence::Seen(till) if till > 0 => till,
        _ => return p.text("был(а) давно", "last seen a long time ago").into(),
    };
    let minutes = (now - seen).max(0) / 60;
    let hours = minutes / 60;
    if !full && minutes == 0 {
        return p.text("был(а) только что", "last seen just now").into();
    } else if !full && hours < 12 {
        let (count, ru, en) = if hours == 0 {
            (minutes, ["минуту", "минуты", "минут"], "minute")
        } else {
            (hours, ["час", "часа", "часов"], "hour")
        };
        return if p.english {
            format!("last seen {count} {en}{} ago", if count == 1 { "" } else { "s" })
        } else {
            format!("был(а) {} назад", plural(count, ru))
        };
    }
    let (day, mut time) = (visuals::day(seen), visuals::time(seen));
    if full && p.seconds {
        time += &format!(":{:02}", seen.rem_euclid(60));
    }
    if day == visuals::day(now) {
        format!("{} {time}", p.text("был(а) сегодня в", "last seen today at"))
    } else if day == visuals::day(now - 86400) {
        format!("{} {time}", p.text("был(а) вчера в", "last seen yesterday at"))
    } else if full {
        format!("{} {day} {} {time}", p.text("был(а)", "last seen"), p.text("в", "at"))
    } else {
        format!("{} {day}", p.text("был(а)", "last seen"))
    }
}

impl LiveWindow {
    /// The second line of the title and whether it is highlighted.
    pub(super) fn chat_status(&self, id: i64, chat: &Dialog) -> (String, bool) {
        let p = self.preferences;
        if let Some(doing) = self.session.doing(id) {
            let what = p.text(doing.what[0], doing.what[1]);
            let who = doing.who.filter(|_| !chat.private).map(|who| self.session.peer_name(who));
            let who = who.and_then(|name| name.split_whitespace().next());
            return (who.map_or(format!("{what}…"), |who| format!("{who} {what}…")), true);
        }
        let connection = self.session.connection;
        if !connection.is_empty() && connection != "В сети" {
            let text = match connection {
                "Синхронизация…" => p.text("обновление…", "updating…"),
                "Нет сети" => p.text("ожидание сети…", "waiting for network…"),
                _ => p.text("подключение…", "connecting…"),
            };
            return (text.into(), false);
        }
        if chat.private {
            let user = chat.peer_id.unwrap_or(0);
            if user == self.session.my_user() || user == komaru_desktop::telegram::REPLIES {
                return (String::new(), false);
            }
            let (presence, now) = (self.session.presence(user), visuals::unix_now());
            return (online_text(presence, now, p), presence.online(now));
        }
        let (all, online) = self.session.members(id);
        let text = match (chat.channel, all) {
            (true, 0) => p.text("канал", "channel").into(),
            (false, 0) => p.text("группа", "group").into(),
            (true, _) if p.english => format!("{} subscribers", spaced(all)),
            (true, _) => plural(all, ["подписчик", "подписчика", "подписчиков"]),
            (false, _) => {
                let members = if p.english {
                    format!("{} members", spaced(all))
                } else {
                    plural(all, ["участник", "участника", "участников"])
                };
                if online > 1 {
                    format!("{members}, {} {}", spaced(online), p.text("в сети", "online"))
                } else {
                    members
                }
            }
        };
        (text, false)
    }

    /// The bar with buttons for chosen messages that slide over it.
    pub(super) fn chat_bar(&self, id: i64, chat: &Dialog, narrow: bool, cx: &mut Context<Self>) -> Div {
        let bar = self.top_bar(id, chat, narrow, cx);
        let Some((part, buttons)) = self.selection_bar(narrow, cx) else { return bar };
        div()
            .relative()
            .flex_shrink_0()
            .h(px(st::topBarHeight))
            .overflow_hidden()
            .when(part < 1., |s| s.child(div().absolute().left_0().right_0().top(px(part * st::topBarHeight)).child(bar)))
            .child(buttons)
    }

    pub(super) fn top_bar(&self, id: i64, chat: &Dialog, narrow: bool, cx: &mut Context<Self>) -> Div {
        let padding = st::topBarArrowPadding;
        let (status, active) = self.chat_status(id, chat);
        let mine = chat.private && chat.peer_id == Some(self.session.my_user());
        let topic = self.session.open_topic();
        let name = topic.map_or_else(|| self.chat_name(chat), |topic| &topic.dialog.title);
        let user = chat.peer_id.filter(|&user| chat.private && self.session.can_dial(user));
        let info = st::topBarInfo;
        let column = self.profile_open || self.selector.column;
        div()
            .flex()
            .flex_shrink_0()
            .h(px(st::topBarHeight))
            .bg(color(st::topBarBg))
            .border_b(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .when(narrow, |s| {
                s.child(
                    icon_button("back-to-chats", st::historyTopBarBack)
                        .on_click(cx.listener(|v, _, _, cx| v.close_chat(cx))),
                )
            })
            .child(
                div()
                    .id("peer")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(if narrow { 0. } else { padding.right }))
                    .pr(px(st::topBarNameRightPadding))
                    .pt(px(padding.top))
                    .cursor_pointer()
                    .when(status.is_empty(), |s| s.pt_0().justify_center())
                    .child(
                        line(st::semiboldFont)
                            .flex()
                            .text_color(color(st::dialogsNameFg))
                            .children(topic.map(|topic| {
                                forum::topic_icon(topic, emoji::TEXT_SIZE, color(st::dialogsNameFg)).mr(px(4.))
                            }))
                            .child(self.badges.name_with(
                                ("header-name", id as usize),
                                name,
                                chat.peer_id.filter(|_| !mine && topic.is_none()),
                                self.status_mark(Peer::Chat(id), Look::Usual).filter(|_| !mine && topic.is_none()),
                            )),
                    )
                    // By `TopBarWidget::paintTopBar`.
                    .when(!status.is_empty(), |s| {
                        let skip = st::topBarHeight
                            - padding.bottom
                            - height(st::dialogsTextFont)
                            - padding.top
                            - height(st::semiboldFont);
                        let fg = if active { st::historyStatusFgActive } else { st::historyStatusFg };
                        s.child(
                            line(st::dialogsTextFont).flex().mt(px(skip)).text_color(color(fg)).child(elided(status)),
                        )
                    })
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_profile(cx))),
            )
            .child(
                icon_button("chat-search", st::topBarSearch)
                    .on_click(cx.listener(|v, _, window, cx| v.search_in_chat(window, cx))),
            )
            .children(user.map(|user| {
                icon_button("dial-voice", st::topBarCall)
                    .mr(px(st::topBarCallSkip))
                    .on_click(cx.listener(move |v, _, window, cx| v.dial_peer(user, false, window, cx)))
            }))
            .child(
                icon_button(
                    "info",
                    st::IconButton { icon: if column { st::topBarInfoActive } else { info.icon }, ..info },
                )
                .on_click(cx.listener(|v, _, _, cx| v.toggle_column(cx))),
            )
            .child(
                icon_button("chat-menu", st::topBarMenuToggle).ml(px(st::topBarSkip)).on_click(cx.listener(
                    |v, event: &gpui::ClickEvent, _, cx| {
                        v.chat_menu = Some(Menu::Chat(event.position()));
                        cx.notify();
                    },
                )),
            )
    }

    fn search_in_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window);
        if !self.search_mode {
            self.toggle_search(cx);
        }
        self.in_chat_search = true;
        self.submit(cx);
    }

    pub(super) fn pinned_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, preview) = self.session.pinned.clone()?;
        let style = st::defaultMessageBar;
        let p = self.preferences;
        Some(
            div()
                .id("pinned-message")
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(px(st::historyReplyHeight))
                .pl(px(st::msgReplyPadding.left + st::msgReplyBarPos.x))
                .bg(color(st::historyPinnedBg))
                .border_b(px(st::lineWidth))
                .border_color(color(st::shadowFg))
                .cursor_pointer()
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(st::msgReplyBarSize.width))
                        .h(px(st::msgReplyBarSize.height))
                        .rounded(px(st::msgReplyBarSize.width / 2.))
                        .bg(color(style.titleFg)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .pl(px(st::msgReplyBarSkip - st::msgReplyBarSize.width))
                        .child(
                            line(style.title.font)
                                .text_color(color(style.titleFg))
                                .child(p.text("Закреплённое сообщение", "Pinned message")),
                        )
                        .child(
                            line(style.text.font).flex().text_color(color(style.textFg)).child(elided(preview)),
                        ),
                )
                .child(icon_button("pinned-list", st::historyPinnedShowAll))
                .on_click(cx.listener(move |v, _, _, cx| v.jump_to(id, cx)))
                .into_any_element(),
        )
    }

    /// The bar of a bot that manages the chat, by `BusinessBotStatus::Bar`.
    pub(super) fn bot_bar(&self, id: i64, chat: &Dialog, cx: &mut Context<Self>) -> Option<Div> {
        let bot = chat.bot.clone()?;
        let p = self.preferences;
        let item = st::defaultPeerList.item;
        let button = st::historyBusinessBotToggle;
        let status = if bot.paused {
            p.text("бот приостановлен", "bot paused")
        } else if bot.can_reply {
            p.text("бот управляет этим чатом", "bot manages this chat")
        } else {
            p.text("бот видит этот чат", "bot has access to this chat")
        };
        let photo = st::historyBusinessBotPhoto.photoSize;
        let peer = Peer::User(bot.user);
        let paused = bot.paused;
        Some(
            div()
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(px(item.height))
                .bg(color(st::historyContactStatusButton.bgColor))
                .border_b(px(st::lineWidth))
                .border_color(color(st::shadowFg))
                .child(
                    div()
                        .absolute()
                        .left(px(item.photoPosition.x))
                        .top(px(item.photoPosition.y))
                        .child(self.userpic(peer, photo)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .pl(px(item.namePosition.x))
                        .child(
                            line(st::historyBusinessBotName.style.font)
                                .flex()
                                .text_color(color(st::historyBusinessBotName.textFg))
                                .child(elided(self.session.peer_name(peer).to_owned())),
                        )
                        .child(
                            line(st::historyBusinessBotStatus.style.font)
                                .flex()
                                .text_color(color(st::historyBusinessBotStatus.textFg))
                                .child(elided(status)),
                        ),
                )
                .when(bot.can_reply || paused, |s| {
                    s.child(
                        div()
                            .id("bot-pause")
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .h(px(button.height))
                            .px(px(-button.width / 2.))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(color(button.textBg))
                            .text_color(color(button.textFg))
                            .hover(|s| s.bg(color(button.textBgOver)))
                            .child(line(button.style.font).child(if paused {
                                p.text("Старт", "Start")
                            } else {
                                p.text("Стоп", "Stop")
                            }))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.session.pause_bot(id, !paused);
                                v.refresh(cx);
                            })),
                    )
                })
                .child(icon_button("bot-settings", st::historyBusinessBotSettings).on_click(cx.listener(
                    |v, event: &gpui::ClickEvent, _, cx| {
                        v.chat_menu = Some(Menu::Bot(event.position()));
                        cx.notify();
                    },
                ))),
        )
    }

    pub(super) fn chat_menu_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.chat_menu?;
        let p = self.preferences;
        let id = self.session.history.chat;
        let chat = self.session.dialogs.get(&id)?;
        type Act = Box<dyn Fn(&mut LiveWindow, &mut Window, &mut Context<LiveWindow>)>;
        let mut items: Vec<(&'static str, st::Icon, &'static str, bool, Act)> = Vec::new();
        let at = match menu {
            Menu::Chat(at) => {
                let info = if chat.private {
                    p.text("Показать профиль", "View profile")
                } else if chat.channel {
                    p.text("Информация о канале", "View channel info")
                } else {
                    p.text("Информация о группе", "View group info")
                };
                if !self.profile_open {
                    items.push(("menu-info", st::menuIconProfile, info, false, Box::new(|v, _, cx| v.toggle_profile(cx))));
                }
                if let Some(user) = chat.peer_id.filter(|&user| chat.private && self.session.can_dial(user)) {
                    items.push((
                        "menu-video",
                        st::menuIconVideoChat,
                        p.text("Видеозвонок", "Video call"),
                        false,
                        Box::new(move |v, window, cx| v.dial_peer(user, true, window, cx)),
                    ));
                }
                let muted = chat.muted;
                let (icon, text) = if muted {
                    (st::menuIconUnmute, p.text("Включить уведомления", "Unmute"))
                } else {
                    (st::menuIconMute, p.text("Отключить уведомления", "Mute"))
                };
                items.push((
                    "menu-mute",
                    icon,
                    text,
                    false,
                    Box::new(move |v, _, cx| {
                        v.session.mute_chat(id, !muted);
                        v.refresh(cx);
                    }),
                ));
                if self.session.access(id).visible {
                    let label = if chat.channel { p.text("Управление каналом", "Manage channel") }
                        else { p.text("Управление группой", "Manage group") };
                    items.push(("menu-manage", st::menuIconManage, label, false,
                        Box::new(|v, _, cx| v.open_management(cx))));
                }
                if chat.unread > 0 {
                    items.push((
                        "menu-read",
                        st::menuIconMarkRead,
                        p.text("Пометить как прочитанное", "Mark as read"),
                        false,
                        Box::new(|v, _, cx| {
                            v.session.read_history(true);
                            v.refresh(cx);
                        }),
                    ));
                }
                at
            }
            Menu::Bot(at) => {
                let url = chat.bot.as_ref().map(|bot| bot.url.clone()).unwrap_or_default();
                if !url.is_empty() {
                    items.push((
                        "bot-manage",
                        st::menuIconSettings,
                        p.text("Управление ботом", "Manage bot"),
                        false,
                        Box::new(move |_, _, cx| cx.open_url(&url)),
                    ));
                }
                items.push((
                    "bot-remove",
                    st::menuIconDisableAttention,
                    p.text("Убрать бота из этого чата", "Remove bot from this chat"),
                    true,
                    Box::new(move |v, _, cx| {
                        v.session.remove_bot(id);
                        v.refresh(cx);
                    }),
                ));
                at
            }
        };
        let list = items.into_iter().map(|(id, icon, text, attention, act)| {
            menu_item(id, icon, text, attention).on_click(cx.listener(move |v, _, window, cx| {
                v.chat_menu = None;
                act(v, window, cx);
                cx.notify();
            }))
        });
        let content = widgets::opening("chat-popup", (true, false), menu_box("chat-popup").children(list));
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().id("chat-menu-fade").occlude().size_full().on_click(cx.listener(|v, _, _, cx| {
                    v.chat_menu = None;
                    cx.notify();
                })))
                .child(deferred(
                    anchored().position(at).anchor(Corner::TopRight).snap_to_window().child(content),
                )),
        )
    }

    /// An emoji after the name or the star of Premium.
    pub(super) fn status_mark(&self, peer: Peer, look: Look) -> Option<Div> {
        let face = self.session.face(peer)?;
        let fg = look.pick(st::dialogsVerifiedIconBg, st::dialogsVerifiedIconBgOver, st::dialogsVerifiedIconBgActive);
        if matches!(peer, Peer::User(_)) && face.verified {
            let style = st::infoPeerBadge;
            return Some(glyph(style.verified).relative().child(glyph(style.verifiedCheck).absolute().inset_0()));
        }
        match face.status {
            Some(id) => {
                let side = (st::emojiSize * 1.12).round();
                Some(emoji::custom(id, "", side).my(px(-st::emojiPadding)).text_color(color(fg)))
            }
            None => face.premium.then(|| glyph(look.icon(st::dialogsPremiumIcon))),
        }
    }

    /// The small photo of somebody.
    pub(super) fn userpic(&self, peer: Peer, size: f32) -> AnyElement {
        let face = match peer {
            Peer::User(id) => self.session.faces.get(&id),
            Peer::Chat(id) => self.session.dialogs.get(&id).map(|chat| &chat.face),
        };
        let base = if self.session.face(peer).is_some_and(|face| face.deleted) {
            dialogs::special_userpic(
                glyph(st::Icon(const { &[st::Part {
                    color: st::windowBgActive,
                    ..st::dialogsInaccessibleUserpic.0[0]
                }] })),
                size,
            )
            .relative()
        } else {
            empty_userpic(self.session.peer_name(peer), size)
        };
        let Some(photo) = face.and_then(|face| face.photo) else {
            return base.into_any_element();
        };
        let mini = face.and_then(|face| face.mini.clone());
        let radius = unscaled(userpic_radius(size));
        let base = if self.viewer.image(photo).is_some() {
            div().relative().flex_shrink_0().size(px(size))
        } else { base };
        base.child(div().absolute().inset_0().child(self.viewer.picture(photo, mini, [radius; 4], false)))
            .into_any_element()
    }
}

/// Checked together with the window.
pub(super) fn check() {
    let p = Preferences::default();
    let now = 1_798_200_000;
    let text = |ago: i64| online_text(Presence::Seen(now - ago), now, p);
    let seen = Presence::Seen(now - 61);
    let exact = status_text(seen, now, p, true);
    assert!(exact.ends_with(&visuals::time(now - 61)));
    let seconds = status_text(seen, now, Preferences { seconds: true, ..p }, true);
    assert_eq!(seconds, format!("{exact}:{:02}", (now - 61) % 60));
    assert_eq!(text(20), "был(а) только что");
    assert_eq!(text(60), "был(а) 1 минуту назад");
    assert_eq!(text(22 * 60), "был(а) 22 минуты назад");
    assert_eq!(text(12 * 60), "был(а) 12 минут назад");
    assert_eq!(text(5 * 3600), "был(а) 5 часов назад");
    assert!(text(24 * 3600).starts_with("был(а) вчера в "));
    assert!(text(90 * 86400).contains(&visuals::day(now - 90 * 86400)));
    assert_eq!(online_text(Presence::Online(now + 5), now, p), "в сети");
    assert_eq!(online_text(Presence::Online(now - 5), now, p), "был(а) только что");
    assert_eq!(plural(12_345, ["участник", "участника", "участников"]), "12\u{a0}345 участников");
}

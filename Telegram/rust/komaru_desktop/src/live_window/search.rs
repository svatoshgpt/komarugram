//! Results of the search, by `dialogs_inner_widget.cpp`.

use super::original::*;
use super::*;
use komaru_desktop::telegram::{Hit, Peer, REPLIES, SearchTab};
use komaru_style as st;

/// A cross of two lines, by `CrossAnimation`.
pub(super) fn cross(button: st::CrossButton) -> impl IntoElement {
    let cross = button.cross;
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + gpui::point(px(x), px(y));
            let (from, to) = (cross.skip + 0.5, cross.size - cross.skip - 0.5);
            for (a, b) in [(at(from, from), at(to, to)), (at(to, from), at(from, to))] {
                let mut path = gpui::PathBuilder::stroke(px(cross.stroke as f32));
                path.move_to(a);
                path.line_to(b);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color(button.crossFg));
                }
            }
        },
    )
    .size(px(cross.size))
}

/// A gray line with the name of a part.
fn part(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .flex_shrink_0()
        .w_full()
        .h(px(st::searchedBarHeight))
        .pl(px(st::searchedBarPosition.x))
        .pt(px(st::searchedBarPosition.y))
        .bg(color(st::searchedBarBg))
        .text_color(color(st::searchedBarFg))
        .child(line(st::searchedBarFont).child(text.into()))
}

impl LiveWindow {
    /// How a chat is called here.
    pub(super) fn chat_name<'a>(&self, chat: &'a komaru_desktop::telegram::Dialog) -> &'a str {
        let p = self.preferences;
        let user = chat.peer_id.filter(|_| chat.private);
        match user {
            Some(user) if user == self.session.my_user() => p.text("Избранное", "Saved Messages"),
            Some(REPLIES) => p.text("Ответы", "Replies"),
            Some(user) if self.session.faces.get(&user).is_some_and(|face| face.deleted) => {
                p.text("Удалённый аккаунт", "Deleted Account")
            }
            _ => &chat.title,
        }
    }

    fn tab_name(&self, tab: SearchTab) -> &'static str {
        let p = self.preferences;
        match tab {
            SearchTab::Chats => p.text("Чаты", "Chats"),
            SearchTab::Channels => p.text("Каналы", "Channels"),
            SearchTab::Apps => p.text("Приложения", "Apps"),
            SearchTab::Posts => p.text("Посты", "Posts"),
            SearchTab::Photos => p.text("Фото", "Photos"),
            SearchTab::Videos => p.text("Видео", "Videos"),
            SearchTab::Links => p.text("Ссылки", "Links"),
            SearchTab::Files => p.text("Файлы", "Files"),
            SearchTab::Music => p.text("Музыка", "Music"),
            SearchTab::Voice => p.text("Голосовые", "Voice"),
        }
    }

    fn search_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let style = st::dialogsSearchTabs;
        let tabs = SearchTab::ALL.into_iter().enumerate().map(|(i, tab)| {
            let active = tab == self.session.search.tab;
            div()
                .id(("search-tab", i))
                .relative()
                .flex_shrink_0()
                .h(px(style.height))
                .px(px(style.strictSkip / 2.))
                .pt(px(style.labelTop))
                .cursor_pointer()
                .text_color(color(if active { style.labelFgActive } else { style.labelFg }))
                .child(widgets::ripple(("search-tab", i), 0., style.ripple.color))
                .child(line(style.labelStyle.font).child(self.tab_name(tab)))
                .when(active, |s| {
                    // The lower half of a line with round corners.
                    s.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left(px(style.strictSkip / 2.))
                            .right(px(style.strictSkip / 2.))
                            .h(px(style.barStroke / 2.))
                            .rounded_t(px(style.barRadius))
                            .bg(color(style.labelFgActive)),
                    )
                })
                .on_click(cx.listener(move |v, _, _, cx| {
                    if v.session.search.tab == tab { return; }
                    v.session.search.tab = tab;
                    v.submit(cx);
                }))
        });
        div()
            .id("search-tabs")
            .flex()
            .flex_shrink_0()
            .w_full()
            .px(px(style.padding))
            .overflow_x_scroll()
            .border_b(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .children(tabs.collect::<Vec<_>>())
    }

    /// A text with what was searched for in another color.
    fn marked(&self, text: &str) -> Div {
        let query = self.session.search.query.to_lowercase();
        let lower = text.to_lowercase();
        // Letters can change their length, then places are not the same.
        let at = lower.find(&query).filter(|_| lower.len() == text.len() && !query.is_empty());
        let Some(at) = at.filter(|at| text.is_char_boundary(*at) && text.is_char_boundary(at + query.len())) else {
            return emoji::elided(text);
        };
        // Long texts begin near the found place.
        let start = text[..at].char_indices().rev().nth(24).map_or(0, |(i, _)| i);
        let (before, found, after) = (&text[start..at], &text[at..at + query.len()], &text[at + query.len()..]);
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(div().flex_shrink_0().child(format!("{}{before}", if start > 0 { "…" } else { "" })))
            .child(div().flex_shrink_0().text_color(color(st::dialogsTextFgService)).child(found.to_owned()))
            .child(elided(after.to_owned()))
    }

    fn hit_row(&self, i: usize, hit: &Hit, inside: bool, now: i64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = st::defaultDialogRow;
        let chat = self.session.dialogs.get(&hit.chat);
        let own = chat.map(|chat| self.chat_name(chat)).unwrap_or_default();
        let sender = hit.sender.map(|sender| self.session.peer_name(sender)).unwrap_or_default();
        let (peer, name) = match hit.sender {
            Some(peer) if inside => (peer, sender),
            _ => (Peer::Chat(hit.chat), own),
        };
        let russian = !self.preferences.english;
        let writer = !inside && chat.is_some_and(|chat| !chat.private && !chat.channel) && !sender.is_empty();
        let first = sender.split_whitespace().next().unwrap_or_default().to_owned();
        let top = line(st::semiboldFont)
            .flex()
            .when(!inside && chat.is_some_and(|d| d.channel), |s| {
                s.child(glyph(st::dialogsChannelIcon.icon).mr(px(st::dialogsChatTypeSkip)))
            })
            .text_color(color(st::dialogsNameFg))
            .child(elided(name.to_owned()))
            .child(
                line(st::dialogsDateFont)
                    .flex_shrink_0()
                    .ml(px(st::dialogsDateSkip))
                    .text_color(color(st::dialogsDateFg))
                    .child(dialog_date(hit.date, now, russian)),
            );
        let bottom = line(st::dialogsTextFont)
            .flex()
            .text_color(color(if hit.label { st::dialogsTextFgService } else { st::dialogsTextFg }))
            .when(writer, |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_color(color(st::dialogsTextFgService))
                        .child(format!("{first}:\u{a0}")),
                )
            })
            .child(self.marked(&hit.body));
        let (id, chat) = (hit.id, hit.chat);
        div()
            .id(("message-hit", i))
            .relative()
            .flex_shrink_0()
            .w_full()
            .h(px(row.height))
            .cursor_pointer()
            .hover(|s| s.bg(color(st::dialogsBgOver)))
            .child(widgets::ripple(("message-hit", i), 0., st::dialogsRippleBg))
            .child(
                div()
                    .absolute()
                    .left(px(row.padding.left))
                    .top(px(row.padding.top))
                    .child(self.userpic(peer, row.photoSize)),
            )
            .child(dialogs::row_lines(row, top, bottom))
            .on_click(cx.listener(move |v, _, _, cx| {
                if v.session.history.chat != chat {
                    v.open_chat(chat, 0, cx);
                }
                v.jump_to(id, cx);
            }))
    }

    fn peer_row(&self, id: i64, compact: bool, global: bool, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let s = &self.session;
        let d = &s.dialogs[&id];
        let user = s.chat_username(id);
        let peer = Peer::Chat(id);
        let verified = d.face.verified || (d.private && d.peer_id.is_some_and(|p| s.faces.get(&p).is_some_and(|f| f.verified)));
        let name = self.badges.name_with(("found-name", id as usize), self.chat_name(d), d.peer_id,
            self.status_mark(peer, Look::Usual));
        let icon = if compact { None }
            else if d.channel { Some(st::dialogsChannelIcon) }
            else if !d.private { Some(st::dialogsChatIcon) }
            else if d.peer_id.is_some_and(|p| s.presence(p) == komaru_desktop::telegram::Presence::Bot) {
                Some(st::dialogsBotIcon)
            } else { None };
        let row = st::defaultDialogRow;
        let item = st::recentPeersList.item;
        let mut top = line(if compact { item.nameStyle.font } else { st::semiboldFont })
            .flex().items_center().text_color(color(if compact { item.nameFg } else { st::dialogsNameFg }))
            .children(icon.map(|i| glyph(i.icon).mr(px(st::dialogsChatTypeSkip))))
            .child(name).when(verified, |v| v.child(glyph(st::dialogsVerifiedIcon)));
        let mut result = div().id(("found-peer", id as usize)).relative().flex_shrink_0().w_full()
            .cursor_pointer().hover(|v| v.bg(color(st::dialogsBgOver)))
            .child(widgets::ripple(("found-peer", id as usize), 0., st::dialogsRippleBg))
            .on_click(cx.listener(move |v, _, _, cx| v.select(id, cx)));
        if compact {
            let count = if d.channel { s.members(id).0 } else { s.app_users(id).unwrap_or_default() };
            let mut status = Vec::new();
            if global && !user.is_empty() { status.push(format!("@{user}")); }
            if count > 0 {
                status.push(if self.preferences.english {
                    format!("{} {}", top_bar::spaced(count), if d.channel { "subscribers" } else { "users" })
                } else if d.channel {
                    top_bar::plural(count, ["подписчик","подписчика","подписчиков"])
                } else {
                    top_bar::plural(count, ["пользователь","пользователя","пользователей"])
                });
            }
            let y = if status.is_empty() { (item.height - height(item.nameStyle.font)) / 2. } else { item.namePosition.y };
            top = top.absolute().left(px(item.namePosition.x)).right(px(item.photoPosition.x)).top(px(y));
            result = result.h(px(item.height))
                .child(div().absolute().left(px(item.photoPosition.x)).top(px(item.photoPosition.y))
                    .child(self.userpic(peer, item.photoSize)))
                .child(top)
                .child(line(st::normalFont).absolute().flex().left(px(item.statusPosition.x))
                    .right(px(item.photoPosition.x)).top(px(item.statusPosition.y)).text_color(color(item.statusFg))
                    .child(elided(status.join(", "))));
        } else {
            let query = s.search.query.trim_start_matches('@');
            let mut bottom = line(st::dialogsTextFont).flex().text_color(color(st::dialogsTextFgService));
            bottom = if !global || user.is_empty() {
                bottom.child(elided(format!("ID: {}", d.peer_id.unwrap_or(id).unsigned_abs())))
            } else if !query.is_empty() && user.get(..query.len()).is_some_and(|a| a.eq_ignore_ascii_case(query)) {
                bottom.child(div().flex_shrink_0().child(format!("@{}", &user[..query.len()])))
                    .child(elided(user[query.len()..].to_owned()).text_color(color(st::dialogsTextFg)))
            } else {
                bottom.child(elided(format!("@{user}")))
            };
            result = result.h(px(row.height))
                .child(div().absolute().left(px(row.padding.left)).top(px(row.padding.top))
                    .child(self.userpic(peer, row.photoSize)))
                .child(dialogs::row_lines(row, top, bottom));
        }
        result
    }

    fn peer_section(&self, title: &'static str, ids: &[i64], index: usize, cx: &mut Context<Self>) -> Div {
        const COLLAPSED: usize = 5;
        let p = self.preferences;
        let expanded = self.session.search.expanded[index];
        let padding = st::recentPeersList.padding;
        let link = st::searchedBarLink;
        let bar = part(title).relative().when(ids.len() > COLLAPSED, |bar| {
            bar.child(line(link.font).id(("more-peers", index)).absolute().cursor_pointer()
                .right(px(st::searchedBarPosition.x)).top(px(st::searchedBarPosition.y)).text_color(color(link.color))
                .child(if expanded { p.text("Свернуть","Collapse") } else { p.text("Все","All") })
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.session.search.expanded[index] = !expanded;
                    cx.notify();
                })))
        });
        let count = if expanded { ids.len() } else { ids.len().min(COLLAPSED) };
        div().flex().flex_col().flex_shrink_0().child(bar)
            .child(div().flex().flex_col().pt(px(padding.top)).pb(px(padding.bottom))
                .children(ids[..count].iter().map(|&id| self.peer_row(id, true, index == 1, cx))))
    }

    fn posts_intro(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let search = &self.session.search;
        let title = st::postsSearchIntroTitle;
        let sub = st::postsSearchIntroSubtitle;
        let margin = st::postsSearchIntroSubtitleMargin;
        let button = st::postsSearchIntroButton;
        let error = search.posts_error.as_deref();
        let premium = error.is_some_and(|e| e.contains("PREMIUM"));
        let limit = error.is_some_and(|e| e.contains("STARS") || e.contains("FLOOD") || e.contains("LIMIT"));
        let info = if premium {
            p.text("Глобальный поиск доступен с подпиской Premium.", "Global search is a Premium feature.")
        } else if error.is_some() && !limit {
            p.text("Не удалось выполнить поиск", "Search failed")
        } else {
            p.text("Введите ключевое слово для поиска по всем постам публичных каналов.",
                "Type a keyword to search all posts from public channels.")
        };
        div().flex().flex_col().flex_1().items_center().justify_center().px(px(margin.left))
            .child(line(title.style.font).text_color(color(title.textFg))
                .child(if limit { p.text("Лимит исчерпан","Limit Reached") } else { p.text("Глобальный поиск","Global Search") }))
            .child(div().text_size(px(sub.style.font.size)).text_color(color(sub.textFg)).text_center()
                .mt(px(margin.top + st::postsSearchIntroTitleMargin.bottom)).mb(px(margin.bottom)).child(info))
            .when(!search.query.is_empty() && error.is_none(), |s| s.child(
                div().id("search-posts").flex().justify_center().items_center().cursor_pointer()
                    .w(px(button.width)).h(px(button.height)).rounded(px(button.height / 2.))
                    .bg(color(button.textBg)).hover(|v| v.bg(color(button.textBgOver))).text_color(color(button.textFg))
                    .child(line(button.style.font).overflow_hidden().child(format!("{} {}", p.text("Искать","Search"), search.query)))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.search_revision += 1;
                        v.session.start_posts();
                        v.refresh(cx);
                    }))))
    }

    /// Where it is searched when it is only one chat.
    fn search_place(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let id = self.session.history.chat;
        let chat = self.session.dialogs.get(&id);
        let name = match chat {
            Some(chat) if chat.channel => p.text("Этот канал", "This Channel"),
            Some(chat) if !chat.private => p.text("Эта группа", "This Group"),
            _ => p.text("Этот чат", "This Chat"),
        };
        let skip = st::dialogsSearchInPhotoPadding;
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(part(p.text("Область поиска", "Search in")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(st::dialogsSearchInHeight))
                    .pl(px(skip))
                    .child(self.userpic(Peer::Chat(id), st::dialogsSearchInPhotoSize))
                    .child(
                        line(st::semiboldFont)
                            .flex_1()
                            .ml(px(st::dialogsSearchInSkip))
                            .text_color(color(st::dialogsNameFg))
                            .child(name),
                    )
                    .child(
                        div()
                            .id("search-everywhere")
                            .cursor_pointer()
                            .child(cross(st::dialogsCancelSearch))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.in_chat_search = false;
                                v.submit(cx);
                            })),
                    ),
            )
    }

    pub(super) fn search_panel(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let now = visuals::unix_now();
        let s = &self.session;
        let empty = self.editor.value.trim().is_empty();
        let tab = s.search.tab;
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        let compact = matches!(tab, SearchTab::Channels | SearchTab::Apps);
        if !self.in_chat_search && (compact || (tab == SearchTab::Chats && !empty)) {
            let fits = |id: &i64| s.dialogs.get(id).is_some_and(|d| match tab {
                SearchTab::Channels => d.channel,
                SearchTab::Apps => d.private && s.app_users(*id).is_some(),
                _ => true,
            });
            let by_id = s.search.by_id.filter(fits);
            let local: Vec<_> = s.order.iter().copied().filter(fits)
                .filter(|&id| Some(id) != by_id && (!s.search.public.contains(&id) || empty || s.dialogs[&id].in_chat_list()))
                .collect();
            let public: Vec<_> = s.search.public.iter().copied().filter(fits)
                .filter(|&id| Some(id) != by_id && !local.contains(&id) && (empty || !s.dialogs[&id].in_chat_list())).collect();
            let global = p.text("Результаты общего поиска", "Global search results");
            if compact {
                if !local.is_empty() {
                    let title = if tab == SearchTab::Channels {
                        p.text("Каналы в списке чатов", "Channels in your chats")
                    } else { p.text("Ваши приложения", "Apps you use") };
                    rows.push(self.peer_section(title, &local, 0, cx).into_any_element());
                }
                if !public.is_empty() {
                    let title = if empty { p.text("Популярные приложения", "Grossing apps") } else { global };
                    rows.push(self.peer_section(title, &public, 1, cx).into_any_element());
                }
            } else {
                for id in local {
                    rows.push(self.chat_row(id, now).flex_shrink_0()
                        .on_click(cx.listener(move |v, _, _, cx| v.select(id, cx))).into_any_element());
                }
                if let Some(id) = by_id {
                    rows.push(part(p.text("Найдено по ID", "Found by ID")).into_any_element());
                    rows.push(self.peer_row(id, false, false, cx).into_any_element());
                }
                if !public.is_empty() {
                    rows.push(part(global).into_any_element());
                }
                for id in public {
                    rows.push(self.peer_row(id, false, true, cx).into_any_element());
                }
            }
        }
        if !self.in_chat_search && tab == SearchTab::Posts && (!s.search.posts_started || s.search.posts_error.is_some()) {
            rows.push(self.posts_intro(cx).into_any_element());
        }
        if !s.message_hits.is_empty() && !empty {
            let total = s.search.total;
            let text = if !self.in_chat_search && tab == SearchTab::Posts {
                p.text("Публичные посты","Public posts").to_owned()
            } else if p.english {
                format!("Found {total} messages")
            } else {
                format!("Найдено {}", top_bar::plural(total, ["сообщение", "сообщения", "сообщений"]))
            };
            rows.push(part(text).into_any_element());
            for (i, hit) in s.message_hits.iter().enumerate() {
                rows.push(self.hit_row(i, hit, self.in_chat_search, now, cx).into_any_element());
            }
        }
        let view = cx.weak_entity();
        let revision = self.search_revision;
        let nothing = rows.is_empty();
        let status = if empty {
            p.text("Введите запрос", "Enter a request")
        } else if s.searching {
            p.text("Поиск…", "Searching…")
        } else {
            p.text("Ничего не найдено", "No results")
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .map(|s| if self.in_chat_search { s.child(self.search_place(cx)) } else { s.child(self.search_tabs(cx)) })
            .child(
                div()
                    .id(("search-results", revision as usize))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .when(s.has_more_hits(), |s| s.child(gpui::canvas(|_, _, _| (), move |bounds, _, window, _| {
                        if bounds.intersects(&window.content_mask().bounds) {
                            window.on_next_frame(move |_, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    if v.search_mode && v.search_revision == revision && v.session.more_hits() {
                                        v.flush_requests(cx);
                                    }
                                });
                            });
                        }
                    }).flex_shrink_0().h(px(st::lineWidth)).w_full()))
                    .when(nothing, |s| {
                        s.child(
                            line(st::normalFont)
                                .flex()
                                .justify_center()
                                .mt(px(st::recentPeersEmptyMargin.top))
                                .text_color(color(st::windowSubTextFg))
                                .child(status),
                        )
                    }),
            )
    }
}

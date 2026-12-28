use super::forms::*;
use super::original::*;
use super::popups::{check_mark, menu_box, menu_item};
use super::settings::{self, Right};
use super::*;
use komaru_desktop::telegram::{Peer, create::*};
use komaru_style as st;

pub(super) enum Form {
    Poll(Poll),
    Chat(NewChat),
}

pub(super) struct NewChat {
    channel: bool,
    pub(super) name: Field,
    description: Field,
    users: Vec<i64>,
    pub(super) photo: Option<String>,
}

pub(super) struct Poll {
    question: Field,
    options: Vec<(Field, bool)>,
    anonymous: bool,
    multiple: bool,
    quiz: bool,
    solution: Field,
}

fn counter(field: &Field, limit: usize, warning: usize, cx: &gpui::App) -> Div {
    let n = field.read(cx).value().encode_utf16().count();
    let remaining = limit as isize - n as isize;
    div()
        .flex_shrink_0()
        .text_color(color(if remaining < 0 { st::attentionBoxButton.textFg } else { st::windowSubTextFg }))
        .when(remaining < warning as isize, |s| s.child(remaining.to_string()))
}

impl LiveWindow {
    pub(super) fn attach_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        let at = self.attach_at?;
        let p = self.preferences;
        let mut menu = menu_box("attach-menu");
        for (id, icon, label, documents) in [
            ("photos", st::menuIconPhoto, p.text("Фото или видео", "Photo or video"), false),
            ("files", st::menuIconFile, p.text("Файл", "File"), true),
        ] {
            menu = menu.child(menu_item(id, icon, label, false).on_click(cx.listener(move |v, _, _, cx| {
                v.attach_at = None;
                v.choose_files(documents, cx);
                cx.notify();
            })));
        }
        if self.session.can_poll() {
            menu =
                menu.child(menu_item("new-poll", st::menuIconCreatePoll, p.text("Опрос", "Poll"), false).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.attach_at = None;
                        v.open_poll(false, cx);
                    }),
                ));
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().id("attach-fade").occlude().size_full().on_click(cx.listener(|v, _, _, cx| {
                    v.attach_at = None;
                    cx.notify()
                })))
                .child(gpui::deferred(
                    gpui::anchored().position(at).anchor(gpui::Corner::BottomLeft).snap_to_window().child(menu),
                )),
        )
    }

    pub(super) fn open_poll(&mut self, demo: bool, cx: &mut Context<Self>) {
        if !demo && !self.session.can_poll() {
            return;
        }
        self.session.reset_creation();
        let p = self.preferences;
        let mut poll = Poll {
            question: self.new_field(
                p.text("Задайте вопрос", "Ask a question"),
                if demo { "Когда встречаемся?" } else { "" },
                cx,
            ),
            options: Vec::new(),
            anonymous: true,
            multiple: false,
            quiz: demo,
            solution: self.new_field(
                p.text("Добавьте пояснение", "Add an explanation"),
                if demo { "В субботу свободны все участники." } else { "" },
                cx,
            ),
        };
        if demo {
            for (s, correct) in [("В пятницу", false), ("В субботу", true), ("В воскресенье", false)]
            {
                poll.options.push((self.new_field(p.text("Вариант ответа", "Option"), s, cx), correct));
            }
        }
        self.creating = Some(Form::Poll(poll));
        self.grow_options(cx);
        cx.notify();
    }

    pub(super) fn grow_options(&mut self, cx: &mut Context<Self>) {
        let Some(Form::Poll(poll)) = &mut self.creating else { return };
        for (field, correct) in &mut poll.options {
            if field.read(cx).value().trim().is_empty() {
                *correct = false;
            }
        }
        while poll.options.len() > 1
            && poll.options.iter().rev().take(2).all(|(f, _)| f.read(cx).value().is_empty())
        {
            poll.options.pop();
        }
        if poll.options.len() < MAX_OPTIONS
            && poll.options.last().is_none_or(|(f, _)| !f.read(cx).value().trim().is_empty())
        {
            let field = self.new_field(self.preferences.text("Добавить вариант", "Add an option"), "", cx);
            if let Some(Form::Poll(poll)) = &mut self.creating {
                poll.options.push((field, false));
            }
        }
    }

    pub(super) fn open_creation(&mut self, channel: bool, cx: &mut Context<Self>) {
        self.menu = false;
        self.session.reset_creation();
        let p = self.preferences;
        let hint = if channel {
            p.text("Название канала", "Channel name")
        } else {
            p.text("Название группы", "Group name")
        };
        self.creating = Some(Form::Chat(NewChat {
            channel,
            name: self.new_field(hint, "", cx),
            description: self.new_field(p.text("Описание (необязательно)", "Description (optional)"), "", cx),
            users: Vec::new(),
            photo: None,
        }));
        cx.notify();
    }

    pub(super) fn send_creation(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.creating else { return };
        if self.session.creation.busy {
            return;
        }
        let p = self.preferences;
        let error = match form {
            Form::Poll(q) => {
                let draft = PollDraft {
                    question: q.question.read(cx).value().into(),
                    options: q.options.iter().map(|(f, on)| (f.read(cx).value().into(), *on)).collect(),
                    anonymous: q.anonymous,
                    multiple: q.multiple,
                    quiz: q.quiz,
                    explanation: q.solution.read(cx).value().into(),
                };
                if self.session.create_poll(draft) {
                    None
                } else {
                    Some(p.text(
                        "Проверьте вопрос, варианты и правильный ответ.",
                        "Check the question, options and correct answer.",
                    ))
                }
            }
            Form::Chat(c) => {
                if self.session.create_chat(
                    c.channel,
                    c.name.read(cx).value(),
                    c.description.read(cx).value(),
                    c.users.clone(),
                ) {
                    None
                } else if !c.channel && c.users.is_empty() {
                    Some(p.text("Выберите участников", "Select members"))
                } else {
                    Some(p.text("Проверьте название и описание", "Check the name and description"))
                }
            }
        };
        if let Some(error) = error {
            self.session.creation.error = Some(error.into());
        }
        if self.connection.is_none() && self.session.creation.busy {
            self.session.reset_creation();
            self.show_toast(p.text("Режим предпросмотра", "Preview mode"), cx);
        }
        self.flush_requests(cx);
        cx.notify();
    }

    pub(super) fn sync_creation(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.creating else { return };
        if self.session.stage != Stage::Ready || self.session.creation.sent {
            self.creating = None;
            self.session.reset_creation();
        } else if let Some(id) = self.session.creation.created
            && let Form::Chat(chat) = form
        {
            let channel = chat.channel;
            let photo = chat.photo.clone();
            let missing = self.session.creation.missing;
            self.creating = None;
            self.session.reset_creation();
            self.open_chat(id, 0, cx);
            if let Some(path) = photo {
                self.session.created_photo(id, path);
                self.flush_requests(cx);
            }
            if channel && self.session.access(id).owner {
                self.setup_channel(cx);
            }
            if missing > 0 {
                self.show_toast(
                    self.preferences.text("Не все участники добавлены", "Some people could not be added"),
                    cx,
                );
            }
        }
        cx.notify();
    }

    fn poll_body(&self, q: &Poll, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let pad = st::createPollFieldPadding;
        let field = |f: &Field, limit, warn| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .px(px(pad.left))
                .py(px(pad.top))
                .min_h(px(st::createPollField.heightMin))
                .child(div().flex_1().min_w_0().child(f.clone()))
                .child(counter(f, limit, warn, cx))
        };
        let mut body = column()
            .child(heading(p.text("Вопрос", "Question")))
            .child(field(&q.question, QUESTION, 80))
            .child(settings::divider())
            .child(heading(p.text("Варианты ответа", "Poll options")));
        for (i, (f, on)) in q.options.iter().enumerate() {
            let filled = !f.read(cx).value().trim().is_empty();
            let mut r = div()
                .flex()
                .items_center()
                .flex_shrink_0()
                .px(px(pad.left))
                .gap(px(st::createPollOptionRemovePosition.x))
                .min_h(px(st::createPollOptionField.heightMin));
            if q.quiz {
                r = r.child(
                    div()
                        .id(("correct", i))
                        .child(if q.multiple {
                            check_mark(*on && filled)
                        } else {
                            settings::radio(
                                *on && filled,
                                color(st::defaultRadio.toggledFg),
                                color(st::defaultRadio.untoggledFg),
                            )
                        })
                        .when(!filled, |s| s.opacity(0.35))
                        .when(filled, |s| {
                            s.cursor_pointer().on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(Form::Poll(q)) = &mut v.creating {
                                    let next = !q.options[i].1;
                                    if !q.multiple {
                                        for (_, on) in &mut q.options {
                                            *on = false;
                                        }
                                    }
                                    q.options[i].1 = next;
                                    cx.notify();
                                }
                            }))
                        }),
                );
            }
            r = r.child(div().flex_1().min_w_0().child(f.clone())).child(counter(f, OPTION, 30, cx));
            if filled || i + 1 < q.options.len() {
                r = r.child(
                    div().id(("remove-option", i)).cursor_pointer().child(glyph(st::menuIconDelete)).on_click(
                        cx.listener(move |v, _, w, cx| {
                            v.focus.focus(w);
                            if let Some(Form::Poll(q)) = &mut v.creating {
                                q.options.remove(i);
                            }
                            v.grow_options(cx);
                            cx.notify();
                        }),
                    ),
                );
            }
            body = body.child(r);
        }
        let left = MAX_OPTIONS - q.options.iter().filter(|(f, _)| !f.read(cx).value().trim().is_empty()).count();
        let channel = self.session.dialogs.get(&self.session.history.chat).is_some_and(|d| d.channel);
        body = body
            .child(note(format!("{} {left}", p.text("Можно добавить ещё", "Options remaining"))))
            .child(settings::divider())
            .child(heading(p.text("Настройки", "Settings")));
        for (i, (label, on)) in [
            (p.text("Анонимное голосование", "Anonymous voting"), q.anonymous),
            (p.text("Выбор нескольких ответов", "Multiple answers"), q.multiple),
            (p.text("Режим викторины", "Quiz mode"), q.quiz),
        ]
        .into_iter()
        .enumerate()
        {
            let enabled = i != 0 || !channel;
            body = body.child(toggle(("poll-setting", i), label, on, enabled).when(enabled, |s| {
                s.on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(Form::Poll(q)) = &mut v.creating {
                        match i {
                            0 => q.anonymous = !on,
                            1 => {
                                q.multiple = !on;
                                if on {
                                    let mut seen = false;
                                    for (_, correct) in &mut q.options {
                                        *correct &= !seen;
                                        seen |= *correct;
                                    }
                                }
                            }
                            _ => q.quiz = !on,
                        }
                        cx.notify();
                    }
                }))
            }));
        }
        if q.quiz {
            body = body
                .child(settings::divider())
                .child(heading(p.text("Пояснение", "Explanation")))
                .child(field(&q.solution, SOLUTION, 60))
                .child(note(p.text("Отметьте правильный ответ выше.", "Select the correct answer above.")));
        }
        body
    }

    fn chat_body(&self, c: &NewChat, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let pad = st::editPeerPhotoMargins;
        let size = st::defaultUserpicButton.size.width;
        let mut body = column()
            .child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(pad.left))
                    .py(px(pad.top))
                    .child(
                        div()
                            .id("new-photo")
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .size(px(size))
                            .flex_shrink_0()
                            .bg(color(st::windowBgOver))
                            .child(glyph(st::menuIconPhotoSet))
                            .cursor_pointer()
                            .on_click(cx.listener(|v, _, _, cx| v.pick_group_photo(cx))),
                    )
                    .child(div().flex_1().min_w_0().child(field_line(&c.name, true, cx))),
            )
            .when_some(c.photo.as_ref(), |s, path| {
                s.child(note(
                    std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned(),
                ))
            });
        if c.channel {
            body = body.child(field_line(&c.description, true, cx)).child(note(p.text(
                "Вы можете добавить описание канала.",
                "You can provide an optional description for your channel.",
            )));
        } else {
            body = body.child(separator()).child(
                settings::row_button(
                    "add-people",
                    st::settingsButton,
                    Some(glyph(st::menuIconGroups).into_any_element()),
                    p.text("Добавить участников", "Add members"),
                    Right::Text(c.users.len().to_string().into()),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.focus.focus(w);
                    if let Some(Form::Chat(c)) = &v.creating {
                        v.choose_chats(
                            p.text("Добавить участников", "Add members"),
                            c.users.clone(),
                            true,
                            |v, users, cx| {
                                if let Some(Form::Chat(c)) = &mut v.creating {
                                    c.users = users;
                                    cx.notify();
                                }
                            },
                            cx,
                        );
                    }
                })),
            );
            for &id in &c.users {
                let name = self
                    .session
                    .dialogs
                    .values()
                    .find(|d| d.private && d.peer_id == Some(id))
                    .map(|d| d.title.clone())
                    .unwrap_or_default();
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(pad.left))
                        .px(px(pad.left))
                        .py(px(pad.top))
                        .child(self.userpic(Peer::User(id), st::peerListBox.item.photoSize))
                        .child(elided(name)),
                );
            }
        }
        body
    }

    pub(super) fn creation_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.preferences;
        let (title, body) = match self.creating.as_ref()? {
            Form::Poll(q) => (p.text("Создание опроса", "Create poll"), self.poll_body(q, cx)),
            Form::Chat(c) => (
                if c.channel {
                    p.text("Создание канала", "New channel")
                } else {
                    p.text("Создание группы", "New group")
                },
                self.chat_body(c, cx),
            ),
        };
        let request = &self.session.creation;
        Some(self.form_shell(
            title,
            body,
            Some(p.text("Создать", "Create")),
            request.error.as_deref(),
            request.busy,
            window,
            cx,
        ))
    }
}

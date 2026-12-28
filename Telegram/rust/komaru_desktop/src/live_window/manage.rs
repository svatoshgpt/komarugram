use super::forms::*;
use super::original::*;
use super::settings::{self, Right};
use super::*;
use komaru_desktop::telegram::{
    Peer,
    manage::{ADMIN, Access, Change, DELAYS, List},
};
use komaru_style as st;
use serde_json::{Value, json};

const PERMISSIONS: &[(&str, &str, &str)] = &[
    ("can_send_basic_messages", "Отправка сообщений", "Send messages"),
    ("can_send_photos", "Фотографии", "Photos"),
    ("can_send_videos", "Видео", "Videos"),
    ("can_send_other_messages", "Стикеры и GIF", "Stickers and GIFs"),
    ("can_send_audios", "Музыка", "Music"),
    ("can_send_documents", "Файлы", "Files"),
    ("can_send_voice_notes", "Голосовые сообщения", "Voice messages"),
    ("can_send_video_notes", "Видеосообщения", "Video messages"),
    ("can_add_link_previews", "Предпросмотр ссылок", "Embed links"),
    ("can_send_polls", "Опросы", "Polls"),
    ("can_invite_users", "Добавление участников", "Add members"),
    ("can_pin_messages", "Закрепление сообщений", "Pin messages"),
    ("can_change_info", "Изменение профиля группы", "Change group info"),
    ("can_edit_tag", "Изменение тега", "Edit tag"),
    ("can_create_topics", "Создание тем", "Create topics"),
];

const LABELS: &[(&str, &str)] = &[
    ("Изменение профиля", "Change info"),
    ("Публикация сообщений", "Post messages"),
    ("Изменение сообщений", "Edit messages"),
    ("Удаление сообщений", "Delete messages"),
    ("Личные сообщения", "Direct messages"),
    ("Пригласительные ссылки", "Invite users"),
    ("Блокировка участников", "Ban users"),
    ("Закрепление сообщений", "Pin messages"),
    ("Управление темами", "Manage topics"),
    ("Управление видеочатами", "Manage video chats"),
    ("Добавление администраторов", "Add admins"),
    ("Анонимность", "Remain anonymous"),
    ("Публикация историй", "Post stories"),
    ("Изменение историй", "Edit stories"),
    ("Удаление историй", "Delete stories"),
    ("Управление тегами", "Manage tags"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    Kind,
    History,
    Permissions,
    People(List),
    Admin(usize),
}

pub(super) struct EditorBox {
    page: Page,
    name: Field,
    about: Field,
    username: Field,
    photo: Option<String>,
    public: bool,
    history: bool,
    rights: Value,
    slow: i64,
    loaded: bool,
    saving: bool,
}

fn row(
    id: &'static str,
    icon: st::Icon,
    title: &'static str,
    detail: String,
    enabled: bool,
) -> gpui::Stateful<Div> {
    let right = if detail.is_empty() { Right::Nothing } else { Right::Text(detail.into()) };
    settings::row_button(id, st::settingsButton, Some(glyph(icon).into_any_element()), title, right)
        .when(!enabled, |s| s.opacity(0.42).cursor_default())
}

impl LiveWindow {
    pub(super) fn open_management(&mut self, cx: &mut Context<Self>) {
        self.session.open_manage();
        let chat = self.session.manage.chat;
        if chat == 0 {
            return;
        }
        let p = self.preferences;
        self.management = Some(EditorBox {
            page: Page::Main,
            name: self.new_field(p.text("Название", "Name"), &self.session.dialogs[&chat].title, cx),
            about: self.new_field(p.text("Описание", "Description"), "", cx),
            username: self.new_field(p.text("Ссылка", "Link"), self.session.chat_username(chat), cx),
            photo: None,
            public: false,
            history: false,
            rights: Value::Null,
            slow: 0,
            loaded: false,
            saving: false,
        });
        self.flush_requests(cx);
        cx.notify();
    }

    pub(super) fn manage_back(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.management else { return };
        if b.saving {
            return;
        }
        let page = match b.page {
            Page::Main => {
                self.management = None;
                self.session.close_manage();
                cx.notify();
                return;
            }
            Page::Admin(_) => Page::People(self.session.manage.list),
            _ => Page::Main,
        };
        self.manage_page(page, cx);
    }

    fn manage_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(b) = &mut self.management else { return };
        let m = &mut self.session.manage;
        if m.busy {
            return;
        }
        m.error = None;
        b.page = page;
        let chat = m.chat;
        match page {
            Page::Main => (),
            Page::Kind => {
                let name = self.session.chat_username(chat);
                b.public = !name.is_empty();
                b.username.update(cx, |v, cx| v.set_text(name, cx));
            }
            Page::History => b.history = m.full["is_all_history_available"] == true,
            Page::Permissions => {
                b.rights = self.session.dialogs[&chat].permissions.clone();
                b.slow = m.full["slow_mode_delay"].as_i64().unwrap_or_default();
            }
            Page::People(list) => {
                self.session.manage_list(list, false);
                self.flush_requests(cx);
                #[cfg(debug_assertions)]
                if self.connection.is_none() {
                    self.demo_people(list);
                }
            }
            Page::Admin(i) => {
                b.rights = m.items[i]["status"]["rights"].as_object().cloned().unwrap_or_default().into()
            }
        }
        cx.notify();
    }

    fn send_change(&mut self, change: Change, cx: &mut Context<Self>) {
        if let Some(b) = &mut self.management
            && !b.saving
            && !self.session.manage.busy
        {
            if self.connection.is_none() {
                self.show_toast(self.preferences.text("Режим предпросмотра", "Preview mode"), cx);
                return;
            }
            self.session.save_manage(change);
            b.saving = true;
            self.flush_requests(cx);
            self.sync_management(cx);
            cx.notify();
        }
    }

    pub(super) fn save_management(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.management else { return };
        let change = match b.page {
            Page::Main => Change::Info(
                b.name.read(cx).value().trim().into(),
                b.about.read(cx).value().trim().into(),
                b.photo.clone(),
            ),
            Page::Kind => {
                let name = b.username.read(cx).value().trim().trim_start_matches('@');
                if b.public
                    && (!(5..=32).contains(&name.len())
                        || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
                {
                    self.session.manage.error =
                        Some(self.preferences.text("Проверьте ссылку", "Invalid link").into());
                    cx.notify();
                    return;
                }
                Change::Username(if b.public { name.into() } else { String::new() })
            }
            Page::History => Change::History(b.history),
            Page::Permissions => Change::Permissions(b.rights.clone(), b.slow),
            Page::Admin(i) => Change::Admin(
                self.session.manage.items[i]["member_id"]["user_id"].as_i64().unwrap_or_default(),
                b.rights.clone(),
            ),
            Page::People(_) => return,
        };
        self.send_change(change, cx);
    }

    pub(super) fn sync_management(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &mut self.management else { return };
        let chat = self.session.manage.chat;
        if chat == 0
            || chat != self.session.history.chat
            || self.session.stage != Stage::Ready
            || !self.session.access(chat).visible
        {
            self.management = None;
            self.session.close_manage();
            return;
        }
        let m = &mut self.session.manage;
        if m.busy {
            return;
        }
        if !b.loaded && !m.full.is_null() {
            b.about.update(cx, |v, cx| v.set_text(m.full["description"].as_str().unwrap_or_default(), cx));
            b.loaded = true;
        }
        if b.saving {
            b.saving = false;
            let page = b.page;
            if std::mem::take(&mut m.saved) {
                if page == Page::People(List::Links) { self.manage_page(page, cx) } else { self.manage_back(cx) }
            } else if let Some(error) = m.error.take() {
                if page == Page::Main {
                    b.name.update(cx, |v, cx| v.set_text(&self.session.dialogs[&chat].title, cx));
                    b.about.update(cx, |v, cx| v.set_text(m.full["description"].as_str().unwrap_or_default(), cx));
                    b.photo = None;
                } else if !matches!(page, Page::People(_)) {
                    self.manage_page(page, cx);
                }
                self.session.manage.error = Some(error);
            }
        }
        cx.notify();
    }

    pub(super) fn pick_group_photo(&mut self, cx: &mut Context<Self>) {
        let token = match &self.creating {
            Some(super::create::Form::Chat(c)) => c.name.clone(),
            _ => {
                let Some(b) = &self.management else { return };
                b.name.clone()
            }
        };
        let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(files))) = prompt.await
                && let Some(file) = files.first()
            {
                let _ = view.update(cx, |v, cx| {
                    if let Some(super::create::Form::Chat(c)) = &mut v.creating
                        && c.name == token
                        && !v.session.creation.busy
                    {
                        c.photo = Some(file.to_string_lossy().into_owned());
                        cx.notify();
                    }
                    if let Some(b) = &mut v.management
                        && b.name == token
                        && !b.saving
                    {
                        b.photo = Some(file.to_string_lossy().into_owned());
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn management_main(&self, b: &EditorBox, a: Access, cx: &mut Context<Self>) -> Div {
        let m = &self.session.manage;
        let d = &self.session.dialogs[&m.chat];
        let p = self.preferences;
        let pad = st::editPeerPhotoMargins;
        let size = st::defaultUserpicButton.size.width;
        let mut body = column();
        if a.info {
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .pl(px(pad.left))
                        .py(px(pad.top))
                        .child(
                            div()
                                .id("edit-photo")
                                .cursor_pointer()
                                .relative()
                                .child(visuals::avatar(m.chat, d, size))
                                .child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .right_0()
                                        .rounded_full()
                                        .bg(color(st::boxBg))
                                        .child(glyph(st::menuIconPhotoSet)),
                                )
                                .on_click(cx.listener(|v, _, _, cx| v.pick_group_photo(cx))),
                        )
                        .child(div().flex_1().min_w_0().child(field_line(&b.name, true, cx))),
                )
                .when_some(b.photo.as_ref(), |s, path| {
                    s.child(note(
                        std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    ))
                })
                .child(field_line(&b.about, b.loaded, cx))
                .child(separator());
        }
        let kind = if a.channel {
            p.text("Тип канала", "Channel type")
        } else {
            p.text("Тип группы", "Group type")
        };
        let public = !self.session.chat_username(m.chat).is_empty();
        let h = m.full["is_all_history_available"] == true;
        let members = if a.channel {
            p.text("Подписчики", "Subscribers")
        } else {
            p.text("Участники", "Members")
        };
        let count = |key: &str| m.full[key].as_i64().filter(|&n| n > 0).map(|n| n.to_string()).unwrap_or_default();
        let add = |id, icon, label, detail: String, enabled: bool, page: Page| {
            let enabled = enabled && b.loaded && !m.busy;
            row(id, icon, label, detail, enabled).when(enabled, |s| {
                s.on_click(cx.listener(move |v, _, w, cx| {
                    v.focus.focus(w);
                    v.manage_page(page, cx);
                }))
            })
        };
        body = body.child(add(
            "type",
            st::menuIconLock,
            kind,
            if public {
                if a.channel {
                    p.text("Публичный", "Public")
                } else {
                    p.text("Публичная", "Public")
                }
            } else {
                if a.channel { p.text("Частный", "Private") } else { p.text("Частная", "Private") }
            }
            .into(),
            a.owner && a.supergroup,
            Page::Kind,
        ));
        if a.channel {
            body = body
                .child(row(
                    "discussion",
                    st::menuIconDiscussion,
                    p.text("Обсуждение", "Discussion"),
                    String::new(),
                    false,
                ))
                .child(row(
                    "direct",
                    st::menuIconChatBubble,
                    p.text("Личные сообщения", "Direct messages"),
                    String::new(),
                    false,
                ))
                .child(row(
                    "sign",
                    st::menuIconSigned,
                    p.text("Подписывать сообщения", "Sign messages"),
                    String::new(),
                    false,
                ));
        } else {
            body = body
                .child(add(
                    "history",
                    st::menuIconTimer,
                    p.text("История чата", "Chat history"),
                    if h { p.text("Видна", "Visible") } else { p.text("Скрыта", "Hidden") }.into(),
                    a.history,
                    Page::History,
                ))
                .child(row("forum", st::menuIconTopics, p.text("Темы", "Topics"), String::new(), false));
        }
        body = body.child(separator()).child(row(
            "reactions",
            st::menuIconGroupReactions,
            p.text("Реакции", "Reactions"),
            String::new(),
            false,
        ));
        if !a.channel {
            let keys = PERMISSIONS.iter().filter(|(k, _, _)| a.forum || *k != "can_create_topics");
            let total = keys.clone().count();
            let allowed = keys.filter(|(k, _, _)| d.permissions[*k] == true).count();
            body = body.child(add(
                "permissions",
                st::menuIconPermissions,
                p.text("Разрешения", "Permissions"),
                format!("{allowed}/{total}"),
                a.permissions && d.permissions.is_object(),
                Page::Permissions,
            ));
        }
        body = body
            .child(add(
                "links",
                st::menuIconLinks,
                p.text("Пригласительные ссылки", "Invite links"),
                String::new(),
                a.invite,
                Page::People(List::Links),
            ))
            .child(add(
                "admins",
                st::menuIconAdmin,
                p.text("Администраторы", "Administrators"),
                count("administrator_count"),
                true,
                Page::People(List::Admins),
            ))
            .child(add(
                "members",
                st::menuIconGroups,
                members,
                count("member_count"),
                m.full["can_get_members"] != false,
                Page::People(List::Members),
            ))
            .child(add(
                "removed",
                st::menuIconRemovedUsers,
                p.text("Чёрный список", "Removed users"),
                count("banned_count"),
                a.supergroup && a.admin,
                Page::People(List::Banned),
            ))
            .child(row(
                "log",
                st::menuIconGroupLog,
                p.text("Недавние действия", "Recent actions"),
                String::new(),
                false,
            ));
        if a.owner {
            body = body.child(separator()).child(row(
                "delete",
                st::menuIconDeleteAttention,
                if a.channel {
                    p.text("Удалить канал", "Delete channel")
                } else {
                    p.text("Удалить группу", "Delete group")
                },
                String::new(),
                false,
            ).on_click(cx.listener(move |v,_,_,cx| {
                let question=if a.channel {
                    p.text("Удалить канал? Все подписчики будут удалены, все сообщения будут потеряны.",
                        "Are you sure you want to delete this channel? All subscribers will be removed and all messages will be lost.")
                } else {
                    p.text("Удалить группу? Все участники будут удалены, все сообщения будут потеряны.",
                        "Are you sure you want to delete this group? All members will be removed, and all messages will be lost.")
                };
                v.confirm(question,p.text("Удалить","Delete"),|_,_|{},cx);
            })));
        }
        body
    }

    fn manage_people(&self, list: List, a: Access, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let m = &self.session.manage;
        let mut body = column();
        if list == List::Links {
            body = body.child(
                row("new-link", st::menuIconAdd, p.text("Создать ссылку", "Create link"), String::new(), !m.busy)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.ask(
                            p.text("Создать новую пригласительную ссылку?", "Create a new invite link?"),
                            p.text("Создать", "Create"),
                            |v, cx| v.send_change(Change::CreateLink, cx),
                            cx,
                        )
                    })),
            );
        } else if list == List::Admins && a.promote {
            body = body.child(
                row(
                    "add-admin",
                    st::menuIconAdd,
                    p.text("Добавить администратора", "Add administrator"),
                    String::new(),
                    !m.busy,
                )
                .on_click(cx.listener(|v, _, _, cx| v.manage_page(Page::People(List::Members), cx))),
            );
        }
        let item = st::peerListBox.item;
        for (i, member) in m.items.iter().enumerate() {
            let base = div()
                .id(("person", i))
                .flex()
                .items_center()
                .h(px(item.height))
                .flex_shrink_0()
                .gap(px(item.photoPosition.x))
                .px(px(item.photoPosition.x))
                .hover(|s| s.bg(color(st::contactsBgOver)));
            if list == List::Links {
                let link = member["invite_link"].as_str().unwrap_or_default().to_owned();
                let copy = link.clone();
                body = body.child(
                    base.child(glyph(st::menuIconLink))
                        .child(
                            line(st::normalFont)
                                .id(("copy-link", i))
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .cursor_pointer()
                                .child(elided(link.clone()))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                                    v.show_toast(p.text("Ссылка скопирована", "Link copied"), cx);
                                })),
                        )
                        .child(
                            div()
                                .id(("revoke", i))
                                .cursor_pointer()
                                .text_color(color(st::attentionBoxButton.textFg))
                                .child(p.text("Отозвать", "Revoke"))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    let link = link.clone();
                                    v.confirm(
                                        p.text(
                                            "Отозвать ссылку? По ней больше нельзя будет присоединиться.",
                                            "Revoke this link? It will no longer work.",
                                        ),
                                        p.text("Отозвать", "Revoke"),
                                        move |v, cx| v.send_change(Change::Revoke(link.clone()), cx),
                                        cx,
                                    );
                                })),
                        ),
                );
                continue;
            }
            let user = member["member_id"]["user_id"].as_i64().unwrap_or_default();
            let peer = if user > 0 {
                Peer::User(user)
            } else {
                Peer::Chat(member["member_id"]["chat_id"].as_i64().unwrap_or_default())
            };
            let name = self.session.peer_name(peer);
            let name = if name.is_empty() { format!("ID: {user}") } else { name.to_owned() };
            let status = &member["status"];
            let owner = status["@type"] == "chatMemberStatusCreator";
            let admin = status["@type"] == "chatMemberStatusAdministrator";
            let editable = user > 0
                && user != self.session.my_user()
                && a.promote
                && (status["@type"] == "chatMemberStatusMember" || (admin && status["can_be_edited"] == true));
            let role = if owner {
                p.text("Владелец", "Owner")
            } else if admin {
                p.text("Администратор", "Administrator")
            } else if list == List::Banned {
                p.text("Исключён", "Removed")
            } else if a.channel {
                p.text("Подписчик", "Subscriber")
            } else {
                p.text("Участник", "Member")
            };
            let person = base
                .child(self.userpic(peer, item.photoSize))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(line(item.nameStyle.font).flex().child(elided(name.clone())))
                        .child(line(st::normalFont).text_color(color(item.statusFg)).child(role)),
                )
                .when(editable || admin, |s| {
                    s.cursor_pointer().on_click(cx.listener(move |v, _, _, cx| v.manage_page(Page::Admin(i), cx)))
                })
                .when(
                    a.restrict && !owner && !admin && list == List::Members && user != self.session.my_user(),
                    |s| {
                        s.child(
                            div()
                                .id(("exclude", i))
                                .cursor_pointer()
                                .text_color(color(st::windowActiveTextFg))
                                .child(p.text("Исключить", "Remove"))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    let q = if p.english {
                                        if a.channel {
                                            format!("Remove {name} from the channel?")
                                        } else {
                                            format!("Remove {name} from the group?")
                                        }
                                    } else if a.channel {
                                        format!("Исключить {name} из канала?")
                                    } else {
                                        format!("Исключить {name} из группы?")
                                    };
                                    v.confirm(q, p.text("Исключить", "Remove"), |_, _| {}, cx);
                                })),
                        )
                    },
                );
            body = body.child(person);
        }
        if m.more {
            body = body.child(
                row("more", st::menuIconAdd, p.text("Показать ещё", "Show more"), String::new(), true).on_click(
                    cx.listener(move |v, _, _, cx| {
                        v.session.manage_list(list, true);
                        v.flush_requests(cx);
                        cx.notify()
                    }),
                ),
            );
        }
        if m.busy {
            body = body.child(note(p.text("Загрузка…", "Loading…")))
        } else if m.items.is_empty() {
            body = body.child(note(p.text("Список пуст", "No entries")))
        }
        body
    }

    fn rights_body(&self, b: &EditorBox, a: Access, admin: bool, editable: bool, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let mut body = column();
        if let Page::Admin(i) = b.page {
            let id = self.session.manage.items[i]["member_id"]["user_id"].as_i64().unwrap_or_default();
            body = body.child(heading(self.session.peer_name(Peer::User(id)).to_owned()));
        } else {
            body = body.child(heading(p.text("Что могут делать участники", "What can members do?")));
        }
        let n = if admin { ADMIN.len() } else { PERMISSIONS.len() };
        for i in 0..n {
            let (key, ru, en) = if admin { (ADMIN[i], LABELS[i].0, LABELS[i].1) } else { PERMISSIONS[i] };
            if admin
                && ((!a.channel
                    && matches!(key, "can_post_messages" | "can_edit_messages" | "can_manage_direct_messages"))
                    || (a.channel
                        && matches!(
                            key,
                            "can_pin_messages" | "can_restrict_members" | "is_anonymous" | "can_manage_tags"
                        )))
            {
                continue;
            }
            if !a.forum && matches!(key, "can_manage_topics" | "can_create_topics") {
                continue;
            }
            let enabled = editable
                && if admin {
                    self.session.manage_right(key)
                } else {
                    b.rights[key].is_boolean()
                        && (key != "can_add_link_previews" || b.rights["can_send_basic_messages"] == true)
                };
            let on = b.rights[key] == true;
            body = body.child(toggle(key, p.text(ru, en), on, enabled).when(enabled, |s| {
                s.on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(b) = &mut v.management
                        && !b.saving
                    {
                        b.rights[key] = json!(!on);
                        if key == "can_send_basic_messages" && on {
                            b.rights["can_add_link_previews"] = json!(false);
                        }
                        cx.notify();
                    }
                }))
            }));
        }
        if admin {
            if a.owner
                && let Page::Admin(i) = b.page
            {
                let m = &self.session.manage;
                let id = m.items[i]["member_id"]["user_id"].as_i64().unwrap_or_default();
                let title = &self.session.dialogs[&m.chat].title;
                let name = self.session.peer_name(Peer::User(id));
                let warning = if p.english {
                    format!(
                        "This will transfer the full owner rights for {title} to {name}. The new owner will be free to remove any of your admin privileges or even ban you."
                    )
                } else {
                    format!(
                        "Вы передадите все права владельца «{title}» пользователю {name}. Новый владелец сможет лишить Вас прав администратора или даже заблокировать Вас."
                    )
                };
                body = body.child(separator()).child(
                    row(
                        "transfer",
                        st::menuIconAdmin,
                        if a.channel {
                            p.text("Передать права на канал", "Transfer channel ownership")
                        } else {
                            p.text("Передать права на группу", "Transfer group ownership")
                        },
                        String::new(),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.confirm(warning.clone(), p.text("Сменить владельца", "Change owner"), |_, _| {}, cx)
                    })),
                );
            }
        } else {
            body = body.child(separator()).child(heading(p.text("Медленный режим", "Slow mode")));
            let mut labels = div()
                .flex()
                .justify_between()
                .px(px(st::editPeerPhotoMargins.left))
                .py(px(st::editPeerPhotoMargins.top));
            for (i, delay) in DELAYS.into_iter().enumerate() {
                let label = if i == 0 {
                    p.text("Выкл.", "Off").into()
                } else if delay < 60 {
                    format!("{delay}{}", p.text("с", "s"))
                } else if delay == 3600 {
                    p.text("1ч", "1h").into()
                } else {
                    format!("{}{}", delay / 60, p.text("м", "m"))
                };
                labels = labels.child(
                    line(st::slowmodeLabel.font)
                        .id(("slow", i))
                        .text_color(color(if delay == b.slow {
                            st::windowActiveTextFg
                        } else {
                            st::windowSubTextFg
                        }))
                        .child(label)
                        .when(!a.supergroup, |s| s.opacity(0.45))
                        .when(a.supergroup, |s| {
                            s.cursor_pointer().on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(b) = &mut v.management
                                    && !b.saving
                                {
                                    b.slow = delay;
                                    cx.notify();
                                }
                            }))
                        }),
                );
            }
            body = body.child(labels).child(self.slow_slider(b.slow, a.supergroup, cx)).child(
                settings::divider_text(p.text(
                    "Выберите интервал между сообщениями одного участника.",
                    "Choose how often each member can send messages.",
                )),
            );
        }
        body
    }

    fn slow_slider(&self, delay: i64, enabled: bool, cx: &mut Context<Self>) -> Div {
        let slider = st::localStorageLimitSlider;
        let size = slider.seekSize;
        let n = DELAYS.len() - 1;
        let value = DELAYS.iter().position(|&d| d == delay).unwrap_or_default() as f32 / n as f32;
        let track = |fg| {
            div()
                .absolute()
                .left_0()
                .top(px((size.height - slider.width) / 2.))
                .h(px(slider.width))
                .rounded_full()
                .bg(color(fg))
        };
        let steps = DELAYS.into_iter().enumerate().map(|(i, delay)| {
            let change = move |v: &mut Self, cx: &mut Context<Self>| {
                if let Some(b) = &mut v.management
                    && !b.saving
                    && b.slow != delay
                {
                    b.slow = delay;
                    cx.notify();
                }
            };
            let weight = if i == 0 || i == n { 0.5 } else { 1. };
            div().id(("slow-step", i)).w(gpui::relative(weight / n as f32)).h_full().when(enabled, |s| {
                s.cursor_pointer()
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |v, _, _, cx| change(v, cx)))
                    .on_mouse_move(cx.listener(move |v, e: &gpui::MouseMoveEvent, _, cx| {
                        if e.dragging() {
                            change(v, cx);
                        }
                    }))
            })
        });
        div()
            .relative()
            .flex_shrink_0()
            .mx(px(st::rightsToggleMargin.left))
            .mb(px(st::rightsToggleMargin.bottom))
            .h(px(size.height))
            .when(!enabled, |s| s.opacity(0.45))
            .child(track(slider.inactiveFg).right_0())
            .child(track(slider.activeFg).w(gpui::relative(value)))
            .child(
                div().absolute().left_0().right(px(size.width)).child(
                    div()
                        .relative()
                        .left(gpui::relative(value))
                        .size(px(size.width))
                        .rounded_full()
                        .bg(color(slider.activeFg)),
                ),
            )
            .child(div().absolute().inset_0().flex().children(steps))
    }

    pub(super) fn management_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let b = self.management.as_ref()?;
        let m = &self.session.manage;
        if m.chat == 0 || m.chat != self.session.history.chat {
            return None;
        }
        let a = self.session.access(m.chat);
        let p = self.preferences;
        let mut save = true;
        let (title, body) = match b.page {
            Page::Main => {
                save = a.info;
                (
                    if a.channel {
                        p.text("Изменить канал", "Edit channel")
                    } else {
                        p.text("Изменить группу", "Edit group")
                    },
                    self.management_main(b, a, cx),
                )
            }
            Page::History | Page::Kind => {
                let kind = b.page == Page::Kind;
                let title = if !kind {
                    p.text("История чата для новых участников", "Chat history for new members")
                } else if a.channel {
                    p.text("Тип канала", "Channel type")
                } else {
                    p.text("Тип группы", "Group type")
                };
                let current = if kind { b.public } else { b.history };
                let mut body = column();
                for on in [true, false] {
                    let label = match (kind, a.channel, on) {
                        (false, _, true) => p.text("Видна", "Visible"),
                        (false, _, false) => p.text("Скрыта", "Hidden"),
                        (_, true, true) => p.text("Публичный канал", "Public channel"),
                        (_, true, false) => p.text("Частный канал", "Private channel"),
                        (_, false, true) => p.text("Публичная группа", "Public group"),
                        (_, false, false) => p.text("Частная группа", "Private group"),
                    };
                    let description = match (kind, on) {
                        (true, true) => p.text(
                            "Любой пользователь сможет найти чат через поиск.",
                            "Anyone can find this chat in search.",
                        ),
                        (true, false) => {
                            p.text("Вступить можно только по приглашению.", "People can join by invitation only.")
                        }
                        (false, true) => p.text(
                            "Новые участники увидят сообщения, отправленные до их вступления.",
                            "New members will see earlier messages.",
                        ),
                        (false, false) => p.text(
                            "Новые участники не увидят старые сообщения.",
                            "New members will not see earlier messages.",
                        ),
                    };
                    body = body
                        .child(
                            settings::option(if on { "visible" } else { "hidden" }, current == on, label).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    if let Some(b) = &mut v.management
                                        && !b.saving
                                    {
                                        if kind {
                                            b.public = on
                                        } else {
                                            b.history = on
                                        }
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                        .child(note(description));
                }
                if kind && current {
                    body = body.child(separator()).child(heading("t.me/")).child(field_line(&b.username, true, cx));
                }
                (title, body)
            }
            Page::Permissions => (p.text("Разрешения", "Permissions"), self.rights_body(b, a, false, true, cx)),
            Page::Admin(i) => {
                let member = m.items.get(i)?;
                save = a.promote
                    && member["member_id"]["user_id"] != self.session.my_user()
                    && (member["status"]["@type"] == "chatMemberStatusMember"
                        || member["status"]["can_be_edited"] == true);
                (p.text("Права администратора", "Admin rights"), self.rights_body(b, a, true, save, cx))
            }
            Page::People(list) => {
                save = false;
                (
                    match list {
                        List::Admins => p.text("Администраторы", "Administrators"),
                        List::Members if a.channel => p.text("Подписчики", "Subscribers"),
                        List::Members => p.text("Участники", "Members"),
                        List::Banned => p.text("Чёрный список", "Removed users"),
                        List::Links => p.text("Пригласительные ссылки", "Invite links"),
                    },
                    self.manage_people(list, a, cx),
                )
            }
        };
        Some(self.form_shell(
            title,
            body,
            save.then_some(p.text("Сохранить", "Save")),
            m.error.as_deref(),
            m.busy || !b.loaded,
            window,
            cx,
        ))
    }

    pub(super) fn setup_channel(&mut self, cx: &mut Context<Self>) {
        self.open_management(cx);
        if let Some(b) = &mut self.management {
            b.page = Page::Kind;
            b.public = true;
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_manage(&mut self, channel: bool, page: &str, cx: &mut Context<Self>) {
        let chat = if channel { 101 } else { 103 };
        let mut permissions = json!({"@type":"chatPermissions"});
        for &(key, _, _) in PERMISSIONS {
            permissions[key] = json!(!matches!(key, "can_change_info" | "can_pin_messages" | "can_edit_tag"));
        }
        self.session.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":chat,"is_channel":channel,
            "status":{"@type":"chatMemberStatusCreator","is_member":true}}}));
        self.session.apply(&json!({"@type":"updateChatPermissions","chat_id":chat,"permissions":permissions}));
        self.open_chat(chat, 0, cx);
        self.open_management(cx);
        self.session.manage.busy = false;
        self.session.manage.full = json!({"description":"Новости проекта и обсуждение обновлений","member_count":128,
            "administrator_count":3,"banned_count":2,"is_all_history_available":true,"slow_mode_delay":30});
        self.sync_management(cx);
        self.manage_page(
            match page {
                "permissions" if !channel => Page::Permissions,
                "admins" => Page::People(List::Admins),
                "members" => Page::People(List::Members),
                "links" => Page::People(List::Links),
                "type" => Page::Kind,
                "history" if !channel => Page::History,
                "banned" => Page::People(List::Banned),
                _ => Page::Main,
            },
            cx,
        );
    }

    #[cfg(debug_assertions)]
    fn demo_people(&mut self, list: List) {
        self.session.manage.busy = false;
        self.session.manage.items.clear();
        if list == List::Links {
            self.session.manage.items =
                ["exampleOne", "exampleTwo"].map(|s| json!({"invite_link":format!("https://t.me/+{s}")})).to_vec();
        } else {
            for (i, name) in
                ["Анна Смирнова", "Александр", "Мария", "Виктор", "Наталья", "Екатерина"].iter().enumerate()
            {
                let id = 700 + i;
                self.session.apply(&json!({"@type":"updateUser","user":{"id":id,"first_name":name}}));
                self.session.manage.items.push(json!({"member_id":{"@type":"messageSenderUser","user_id":id},
                    "status":{"@type":if list==List::Banned {"chatMemberStatusBanned"}else if i==0 {"chatMemberStatusCreator"}
                        else if i<3 {"chatMemberStatusAdministrator"}else{"chatMemberStatusMember"},
                        "can_be_edited":true,"rights":{"can_delete_messages":true,"can_change_info":true}}}));
                if list == List::Admins && i == 2 {
                    break;
                }
            }
        }
    }
}

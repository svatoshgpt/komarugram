use super::popups::{menu_box, menu_item};
use super::original::{color, glyph, line};
use super::*;
use gpui::{ClipboardItem, MouseButton, Pixels, Point, anchored};
use komaru_desktop::telegram::{Edit, MessageMenu, Reaction};
use komaru_style as st;

pub(super) fn reaction_icon(reaction: &Reaction, size: f32) -> Div {
    match reaction.custom {
        Some(id) => emoji::custom(id, &reaction.emoji, size),
        None => emoji::view(&reaction.emoji, size),
    }
}

impl LiveWindow {
    fn reaction_strip(&self, menu: &MessageMenu, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let id = menu.id;
        let size = st::reactStripSize;
        let extend = st::reactStripExtend;
        let columns = 8;
        let more = menu.reactions.len() > columns;
        let expanded = menu.expanded;
        let shown = if more && !expanded { columns - 1 } else { menu.reactions.len() };
        let buttons = menu.reactions.iter().take(shown).enumerate().map(|(i, item)| {
            let item = item.clone();
            div().id(("strip-reaction", i)).flex_shrink_0().size(px(size)).rounded_full()
                .flex().items_center().justify_center().cursor_pointer()
                .when(item.chosen, |s| s.bg(color(st::windowBgRipple)))
                .hover(|s| s.bg(color(st::windowBgOver)))
                .child(reaction_icon(&item, st::reactStripImage))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.session.react(id, &item);
                    v.session.message_menu = None;
                    v.refresh(cx);
                }))
        }).collect::<Vec<_>>();
        let count = menu.reactions.len().min(columns);
        let width = (count as f32 * size + 2. * st::reactStripSkip).max(st::reactStripMinWidth);
        div().id("reaction-strip").occlude().flex().flex_wrap().justify_center()
            .w(px(width)).max_h(px(st::emojiPanMinHeight)).overflow_y_scroll()
            .py(px((st::reactStripHeight - size) / 2.)).px(px(st::reactStripSkip))
            .rounded(px(if expanded { st::emojiPanRadius } else { st::reactStripHeight / 2. }))
            .shadow_lg().bg(color(st::emojiPanBg)).mb(px(extend.top - st::reactStripHeight))
            .children(buttons)
            .when(more && !expanded, |s| s.child(div().id("expand-reactions").size(px(size))
                .flex_shrink_0().flex().items_center().justify_center().cursor_pointer()
                .child(glyph(st::defaultComposeIcons.stripExpandDropdown))
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(menu) = &mut v.session.message_menu {
                        menu.expanded = true;
                        cx.notify();
                    }
                }))))
    }

    pub(super) fn open_message_menu(
        &mut self,
        id: i64,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.menu || self.switching.is_some() || self.editor.composing() {
            return;
        }
        self.note_menu_place(id, position);
        self.session.open_message_menu(id);
        self.menu_position = position;
        self.refresh(cx);
    }

    pub(super) fn close_message_menu(&mut self, cx: &mut Context<Self>) {
        self.session.message_menu = None;
        cx.notify();
    }

    pub(super) fn begin_edit(&mut self, cx: &mut Context<Self>) {
        self.session.save_draft(self.session.history.chat);
        if let Some(text) = self.session.begin_edit() {
            if self.search_mode {
                self.toggle_search(cx);
            }
            self.editor = Editor::from_text(&text);
            self.calculate(false, cx);
        }
        self.refresh(cx);
    }

    pub(super) fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if self.session.editing.take().is_some() {
            self.finish_edit(cx);
            self.refresh(cx);
        }
    }

    pub(super) fn finish_edit(&mut self, cx: &mut Context<Self>) {
        self.editor = Editor::default();
        self.restore_draft();
        self.calculate(false, cx);
    }

    fn confirm_stop(&mut self, id: i64, cx: &mut Context<Self>) {
        self.close_message_menu(cx);
        let (p, chat) = (self.preferences, self.session.history.chat);
        let text = p.text(
            "Если остановить опрос, проголосовать в нём больше никто не сможет. Отменить это нельзя.",
            "If you stop this poll now, nobody will be able to vote in it anymore. This action cannot be undone.",
        );
        self.confirm(text, p.text("Остановить", "Stop"), move |v, cx| {
            v.session.stop_poll(chat, id);
            v.refresh(cx);
        }, cx);
    }

    /// By `PinMessageBox`.
    fn confirm_pin(&mut self, cx: &mut Context<Self>) {
        let Some((chat, id, pinned)) = self.session.take_pin() else {
            return cx.notify();
        };
        let p = self.preferences;
        let group = self.session.dialogs.get(&chat).is_some_and(|chat| !chat.private && !chat.channel);
        let (text, button) = match (pinned, group) {
            (true, _) => (p.text("Открепить это сообщение?", "Would you like to unpin this message?"), p.text("Открепить", "Unpin")),
            (_, true) => (p.text("Закрепить сообщение в группе?", "Pin this message in the group?"), p.text("Закрепить", "Pin")),
            _ => (p.text("Закрепить это сообщение?", "Would you like to pin this message?"), p.text("Закрепить", "Pin")),
        };
        let accept = move |v: &mut Self, _: super::popups::Answer, cx: &mut Context<Self>| {
            v.session.pin_message(chat, id, !pinned);
            v.refresh(cx);
            true
        };
        self.show_popup(super::popups::Popup {
            about: text.into(),
            ok: Some((button.into(), std::rc::Rc::new(accept))),
            ..Default::default()
        }, cx);
    }

    fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(menu) = self.session.message_menu.take() else {
            return;
        };
        let p = self.preferences;
        let chat = self.session.history.chat;
        let id = menu.id;
        let delete = move |v: &mut Self, all: bool, cx: &mut Context<Self>| {
            v.session.delete_message(chat, id, all);
            v.refresh(cx);
        };
        let both = menu.delete_for_self && menu.delete_for_all;
        let all = menu.delete_for_all && !both;
        if !menu.delete_for_self && !menu.delete_for_all {
            return cx.notify();
        }
        let popup = super::popups::Popup {
            about: p.text("Удалить сообщение?", "Delete this message?").into(),
            left: both.then(|| {
                let press: std::rc::Rc<dyn Fn(&mut Self, &mut Context<Self>)> = std::rc::Rc::new(move |v, cx| {
                    v.close_popup(cx);
                    delete(v, true, cx);
                });
                (p.text("Удалить у всех", "Delete for everyone").into(), press)
            }),
            ok: Some((
                match (both, all) {
                    (true, _) => p.text("У меня", "For me"),
                    (_, true) => p.text("Удалить у всех", "Delete for everyone"),
                    _ => p.text("Удалить у меня", "Delete for me"),
                }
                .into(),
                std::rc::Rc::new(move |v, _, cx| {
                    delete(v, all, cx);
                    true
                }),
            )),
            attention: true,
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    pub(super) fn message_menu(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.quick_edit {
            return None;
        }
        let menu = self.session.message_menu.as_ref()?;
        let row = self.session.history.rows.get(&menu.id)?;
        let id = menu.id;
        let note = |label: &'static str| {
            let menu = st::popupMenuWithIcons.menu;
            line(menu.itemStyle.font).px(px(menu.itemPadding.right))
                .text_color(color(st::windowSubTextFg)).child(label)
        };
        let can_reply = self
            .session
            .dialogs
            .get(&self.session.history.chat)
            .is_some_and(|d| !d.protected_draft());
        let formatted = matches!(row.edit, Edit::Formatted);
        let text = !matches!(row.edit, Edit::Unavailable);
        let body = row.body.clone();
        let upon = self.selection_items(menu, cx);
        let whole = upon.is_some();
        let choosing = self.selecting.on();
        let part = self.over_selected_text();
        let panel = menu_box("message-menu")
            .min_w(px(st::popupMenuWithIcons.menu.widthMin));
        let panel = if let Some(items) = upon { panel.children(items) } else { panel
            .when(can_reply, |s| {
                s.child(
                    menu_item(
                        "message-reply",
                        st::menuIconReply,
                        self.preferences.text("Ответить", "Reply"),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.close_message_menu(cx);
                        if v.search_mode {
                            v.toggle_search(cx);
                        }
                        v.focus.focus(window);
                        v.set_reply(Some(id), cx);
                    })),
                )
            })
            .when(menu.can_edit && text && !formatted, |s| {
                s.child(
                    menu_item(
                        "message-edit",
                        st::menuIconEdit,
                        self.preferences.text("Изменить", "Edit"),
                        false,
                    )
                    .on_click(cx.listener(|v, _, window, cx| {
                        v.focus.focus(window);
                        v.begin_edit(cx);
                    })),
                )
            })
            .when(menu.can_pin, |s| {
                let (icon, label) = if row.pinned {
                    (st::menuIconUnpin, self.preferences.text("Открепить", "Unpin"))
                } else {
                    (st::menuIconPin, self.preferences.text("Закрепить", "Pin"))
                };
                s.child(menu_item("message-pin", icon, label, false)
                    .on_click(cx.listener(|v, _, _, cx| v.confirm_pin(cx))))
            })
            .when(menu.can_copy && text && !body.is_empty(), |s| {
                let label = if part {
                    self.preferences.text("Копировать выделенный текст", "Copy Selected Text")
                } else {
                    self.preferences.text("Копировать текст", "Copy Text")
                };
                s.child(
                    menu_item("message-copy", st::menuIconCopy, label, false)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if part {
                            v.copy_selected(cx);
                            v.close_message_menu(cx);
                            return;
                        }
                        cx.write_to_clipboard(ClipboardItem::new_string(body.clone()));
                        v.close_message_menu(cx);
                    })),
                )
            })
            .when_some(row.poll.clone().filter(|poll| poll.can_retract()), |s, _| {
                s.child(menu_item("poll-retract", st::menuIconRetractVote, self.preferences.text("Отменить голос", "Retract vote"), false)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.vote(id, &[]);
                        v.close_message_menu(cx);
                        v.refresh(cx);
                    })))
            })
            .when_some(row.poll.clone().filter(|poll| menu.can_edit && !poll.closed), |s, _| {
                s.child(menu_item("poll-stop", st::menuIconRemove, self.preferences.text("Остановить опрос", "Stop poll"), false)
                    .on_click(cx.listener(move |v, _, _, cx| v.confirm_stop(id, cx))))
            })
            .when(menu.can_forward && !choosing, |s| s.child(menu_item("message-forward", st::menuIconForward,
                self.preferences.text("Переслать", "Forward"), false)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.open_share(v.session.history.chat, v.with_album(id), cx);
                }))))
            .when(!choosing && (menu.delete_for_self || menu.delete_for_all), |s| {
                s.child(
                    menu_item(
                        "message-delete",
                        st::menuIconDelete,
                        self.preferences.text("Удалить", "Delete"),
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.confirm_delete(cx))),
                )
            })
            .child(menu_item("message-select", st::menuIconSelect,
                self.preferences.text("Выделить", "Select"), false)
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.close_message_menu(cx);
                    v.choose_message(id, cx);
                })))
            .when(menu.loading, |s| {
                s.child(note(self.preferences.text("Загрузка…", "Loading…")))
            })
            .when(menu.can_edit && formatted, |s| {
                s.child(note(self.preferences.text(
                    "Текст с форматированием можно изменить в Telegram Desktop",
                    "Edit formatted text in Telegram Desktop",
                )))
            }) };
        let strip = !menu.reactions.is_empty() && !whole;
        let position = if strip {
            self.menu_position - gpui::point(px(st::reactStripExtend.left), px(st::reactStripExtend.top))
        } else { self.menu_position };
        let panel = div().flex().flex_col().items_center()
            .when(strip, |s| s.child(self.reaction_strip(menu, cx)))
            .child(panel);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|v, _, _, cx| v.close_message_menu(cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|v, _, _, cx| v.close_message_menu(cx)),
                        ),
                )
                .child(
                    anchored()
                        .position(position)
                        .snap_to_window_with_margin(px(st::popupMenuWithIcons.radius))
                        .child(widgets::opening("message-menu", (false, false), panel)),
                ),
        )
    }
}

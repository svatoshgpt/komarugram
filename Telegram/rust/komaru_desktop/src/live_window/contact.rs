//! Contact card in a chat message, by `history_view_contact.cpp`.

use super::message::{NAMES, Side, natural_width, sender};
use super::original::*;
use super::*;
use gpui::{AnyElement, WeakEntity};
use komaru_desktop::telegram::{ContactNote, Detail, Mark, Peer, Row};
use komaru_style as st;

#[derive(Clone, Copy)]
enum ContactButton {
    Message,
    Add,
    View,
}

fn line_height() -> f32 {
    height(st::webPageTitleFont).max(height(st::webPageDescriptionFont))
}

fn full_name(contact: &ContactNote) -> String {
    match (contact.first.trim(), contact.last.trim()) {
        ("", last) => last.to_owned(),
        (first, "") => first.to_owned(),
        (first, last) => format!("{first} {last}"),
    }
}

impl LiveWindow {
    fn known_contact_user(&self, user: i64) -> bool {
        user != 0
            && (self.session.dialogs.contains_key(&user) || self.session.faces.contains_key(&user))
    }

    fn contact_buttons(&self, contact: &ContactNote) -> Vec<ContactButton> {
        if self.known_contact_user(contact.user) {
            let friend = contact.user == self.session.my_user() || self.session.faces.get(&contact.user).is_none_or(|face| face.contact);
            if friend { vec![ContactButton::Message] } else { vec![ContactButton::Message, ContactButton::Add] }
        } else if !contact.details.is_empty() {
            vec![ContactButton::View]
        } else {
            Vec::new()
        }
    }

    fn add_shared(&mut self, contact: ContactNote, cx: &mut Context<Self>) {
        let p = self.preferences;
        let text = p.text("Добавить этого человека в контакты?", "Add this person to your contacts?");
        self.ask(text, p.text("Добавить", "Add"), move |v, cx| {
            v.session.add_shared_contact(&contact);
            v.refresh(cx);
        }, cx);
    }

    /// By `VcardBoxFactory`.
    fn contact_details(&mut self, contact: &ContactNote, cx: &mut Context<Self>) {
        let p = self.preferences;
        let lines = contact.details.iter().map(|(kind, value)| {
            let name = match kind {
                Detail::Email => p.text("Почта", "Email"),
                Detail::Address => p.text("Адрес", "Address"),
                Detail::Url => p.text("Сайт", "URL"),
                Detail::Note => p.text("Заметка", "Note"),
                Detail::Birthday => p.text("День рождения", "Birthday"),
                Detail::Organization => p.text("Компания", "Organization"),
                Detail::Nickname => p.text("Псевдоним", "Nickname"),
                Detail::JobTitle => p.text("Должность", "Job Title"),
                Detail::Role => p.text("Роль", "Role"),
                Detail::Messenger => p.text("Мессенджер", "Messenger"),
                Detail::Social => p.text("Соцсеть", "Social profile"),
                Detail::Name => p.text("Имя", "Name"),
                _ => p.text("Телефон", "Phone"),
            };
            let value = if kind.is_phone() { super::phone::format(value) } else { value.clone() };
            format!("{name}: {value}")
        });
        let about = lines.collect::<Vec<_>>().join("\n").into();
        self.show_popup(super::popups::Popup { title: p.text("Контакт", "Contact").into(), about, ..Default::default() }, cx);
    }

    /// The natural width of the card without the paddings of the bubble.
    pub(super) fn contact_width(&self, contact: &ContactNote, window: &Window) -> f32 {
        let padding = st::historyPagePreview.padding;
        let text_left = st::contactsPhotoSize + padding.left;
        let title_size = real_size(st::webPageTitleFont.size);
        let desc_size = real_size(st::webPageDescriptionFont.size);
        let name = full_name(contact);
        let mut width: f32 = 0.;
        if !name.is_empty() {
            width = width.max(
                text_left
                    + natural_width(
                        window,
                        &name,
                        &vec![(0..name.len(), Mark::Bold)],
                        title_size,
                    ),
            );
        }
        for phone in &contact.phones {
            let formatted = super::phone::format(phone);
            if !formatted.is_empty() {
                width = width.max(text_left + natural_width(window, &formatted, &vec![], desc_size));
            }
        }
        let buttons = self.contact_buttons(contact);
        if !buttons.is_empty() {
            let button_size = real_size(st::semiboldFont.size);
            let mut buttons_width =
                st::historyPageButtonPadding.left + st::historyPageButtonPadding.right;
            for button in buttons {
                let label = match button {
                    ContactButton::Message => self.preferences.text("СООБЩЕНИЕ", "SEND MESSAGE"),
                    ContactButton::Add => {
                        self.preferences.text("ДОБАВИТЬ КОНТАКТ", "ADD CONTACT")
                    }
                    ContactButton::View => {
                        self.preferences.text("ПОСМОТРЕТЬ КОНТАКТ", "VIEW CONTACT")
                    }
                };
                buttons_width += natural_width(
                    window,
                    &label,
                    &vec![(0..label.len(), Mark::Bold)],
                    button_size,
                );
            }
            width = width.max(buttons_width);
        }
        width + padding.left + padding.right
    }

    /// Draws a shared contact card, following `Contact::draw`.
    pub(super) fn contact_block(
        &self,
        row: &Row,
        contact: &ContactNote,
        side: Side,
        full: f32,
        window: &Window,
        view: WeakEntity<Self>,
    ) -> AnyElement {
        let _ = window;
        let padding = st::historyPagePreview.padding;
        let accent = match sender(row) {
            Some(author) if !row.outgoing => NAMES[self.session.peer_color(author)],
            _ => side.name,
        };
        let step = line_height();
        let name = full_name(contact);
        let known = self.known_contact_user(contact.user);
        let photo: AnyElement = if known {
            self.userpic(Peer::User(contact.user), st::contactsPhotoSize)
                .into_any_element()
        } else {
            empty_userpic(&name, st::contactsPhotoSize).into_any_element()
        };
        let phones: Vec<String> = contact
            .phones
            .iter()
            .map(|phone| super::phone::format(phone))
            .filter(|phone| !phone.is_empty())
            .collect();
        let has_name = !name.is_empty();
        let has_phones = !phones.is_empty();

        let texts = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .when(has_name, |s| {
                s.child(
                    div()
                        .min_w_0()
                        .text_size(px(real_size(st::webPageTitleFont.size)))
                        .line_height(px(step))
                        .font_weight(bold())
                        .text_color(color(accent))
                        .flex()
                        .child(elided(name.clone())),
                )
            })
            .when(has_name && has_phones, |s| {
                s.child(div().h(px(3. * st::lineWidth)))
            })
            .children(phones.into_iter().map(|phone| {
                div()
                    .min_w_0()
                    .text_size(px(real_size(st::webPageDescriptionFont.size)))
                    .line_height(px(step))
                    .text_color(color(side.text))
                    .flex()
                    .child(elided(phone))
            }));

        let buttons = self.contact_buttons(contact);
        let user_id = contact.user;
        let row_id = row.id as u64;
        let buttons_row = (!buttons.is_empty()).then(|| {
            let line_color = gpui::Hsla::from(color(accent)).opacity(0.3);
            let button_elements = buttons.into_iter().map(|button| {
                let text_size = px(real_size(st::semiboldFont.size));
                let text_height = px(height(st::semiboldFont));
                match button {
                    ContactButton::Message => {
                        let label = self.preferences.text("СООБЩЕНИЕ", "SEND MESSAGE");
                        let view = view.clone();
                        div()
                            .id(("contact-message", row_id))
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .justify_center()
                            .h(px(st::historyPageButtonHeight))
                            .cursor_pointer()
                            .text_size(text_size)
                            .line_height(text_height)
                            .font_weight(bold())
                            .text_color(color(accent))
                            .child(div().flex().min_w_0().child(elided(label)))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let _ = view.update(cx, |v, cx| v.show_peer(Peer::User(user_id), cx));
                            })
                            .into_any_element()
                    }
                    ContactButton::Add => {
                        let label = self.preferences.text("ДОБАВИТЬ КОНТАКТ", "ADD CONTACT");
                        let (view, contact) = (view.clone(), contact.clone());
                        div()
                            .id(("contact-add", row_id))
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .justify_center()
                            .h(px(st::historyPageButtonHeight))
                            .cursor_pointer()
                            .text_size(text_size)
                            .line_height(text_height)
                            .font_weight(bold())
                            .text_color(color(accent))
                            .child(div().flex().min_w_0().child(elided(label)))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let _ = view.update(cx, |v, cx| v.add_shared(contact.clone(), cx));
                            })
                            .into_any_element()
                    }
                    ContactButton::View => {
                        let label = self.preferences.text("ПОСМОТРЕТЬ КОНТАКТ", "VIEW CONTACT");
                        let (view, contact) = (view.clone(), contact.clone());
                        div()
                            .id(("contact-view", row_id))
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .justify_center()
                            .h(px(st::historyPageButtonHeight))
                            .cursor_pointer()
                            .text_size(text_size)
                            .line_height(text_height)
                            .font_weight(bold())
                            .text_color(color(accent))
                            .child(div().flex().min_w_0().child(elided(label)))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let _ = view.update(cx, |v, cx| v.contact_details(&contact, cx));
                            })
                            .into_any_element()
                    }
                }
            });
            div()
                .relative()
                .flex()
                .w_full()
                .h(px(st::historyPageButtonHeight))
                .pl(px(padding.left))
                .pr(px(padding.right))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(padding.left))
                        .right(px(padding.right))
                        .h(px(st::historyPageButtonLine))
                        .bg(line_color),
                )
                .children(button_elements)
        });

        div()
            .relative()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(full))
            .rounded(px(5.))
            .overflow_hidden()
            .bg(gpui::Hsla::from(color(accent)).opacity(0.12))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(color(accent)))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(padding.left))
                    .pl(px(padding.left))
                    .pr(px(padding.right))
                    .pt(px(padding.top))
                    .pb(px(padding.bottom))
                    .child(photo)
                    .child(texts),
            )
            .children(buttons_row)
            .into_any_element()
    }
}

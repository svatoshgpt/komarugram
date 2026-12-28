//! Profiles of people, groups and channels, by `info/profile/info_profile_inner_widget.cpp`,
//! `info_profile_actions.cpp`, `info_profile_members.cpp` and `overview/overview_layout.cpp`.

use super::my_profile::{Action, Head, LEAST, Press, grid};
use super::original::*;
use super::settings::{Right, divider, gap, row_button};
use super::settings_account::size_text;
use super::top_bar::{online_text, plural, spaced};
use super::visuals::{day, time, unix_now};
use super::*;
use gpui::AnyElement;
use komaru_desktop::telegram::{Dialog, Kind, Mark, Member, Part, Peer, Rank, Row, Shared, Shown};
use komaru_style as st;
use std::rc::Rc;

const MONTHS: [[&str; 2]; 12] = [
    ["Январь", "January"],
    ["Февраль", "February"],
    ["Март", "March"],
    ["Апрель", "April"],
    ["Май", "May"],
    ["Июнь", "June"],
    ["Июль", "July"],
    ["Август", "August"],
    ["Сентябрь", "September"],
    ["Октябрь", "October"],
    ["Ноябрь", "November"],
    ["Декабрь", "December"],
];

/// The end of a name and its color, by `DocumentGenericPreview`.
fn file_look(name: &str) -> (String, st::Color) {
    let name = name.to_lowercase();
    let end = name.rsplit_once('.').map(|(_, end)| end).filter(|end| !end.is_empty());
    let end = end.unwrap_or(&name).to_owned();
    let place = match end.as_str() {
        "doc" | "docx" | "txt" | "psd" => 0,
        "xls" | "xlsx" | "csv" => 1,
        "pdf" | "ppt" | "pptx" | "key" => 2,
        "zip" | "rar" | "ai" | "mp3" | "mov" | "avi" => 3,
        other => other.chars().next().map_or(0, |c| c as usize % 4),
    };
    let colors = [st::msgFile1Bg, st::msgFile2Bg, st::msgFile3Bg, st::msgFile4Bg];
    (end.chars().take(6).collect(), colors[place])
}

fn site(url: &str) -> &str {
    let own = url.split_once("://").map_or(url, |(_, rest)| rest);
    own.split(['/', '?', '#']).next().unwrap_or(own).trim_start_matches("www.")
}

fn count_text(kind: Shared, count: i64, english: bool) -> String {
    let (forms, one, many) = match kind {
        Shared::Photos => (["фотография", "фотографии", "фотографий"], "photo", "photos"),
        Shared::Videos => (["видео"; 3], "video", "videos"),
        Shared::Files => (["файл", "файла", "файлов"], "file", "files"),
        Shared::Music => (["аудиофайл", "аудиофайла", "аудиофайлов"], "audio file", "audio files"),
        Shared::Links => (["ссылка", "ссылки", "ссылок"], "shared link", "shared links"),
        Shared::Polls => (["опрос", "опроса", "опросов"], "poll", "polls"),
        Shared::Voice => (
            ["голосовое сообщение", "голосовых сообщения", "голосовых сообщений"],
            "voice message",
            "voice messages",
        ),
        Shared::Gifs => (["GIF"; 3], "GIF", "GIFs"),
    };
    counted(count, forms, [one, many], english)
}

fn counted(count: i64, forms: [&str; 3], words: [&str; 2], english: bool) -> String {
    if english {
        format!("{} {}", spaced(count), words[usize::from(count != 1)])
    } else {
        plural(count, forms)
    }
}

impl LiveWindow {
    /// Opens a profile over the one that is open.
    pub(super) fn show_peer(&mut self, peer: Peer, cx: &mut Context<Self>) {
        if !self.profile_open {
            self.session.profile(false);
            self.profile_places.clear();
        }
        self.profile_places.push(self.profile_scroll.offset());
        self.profile_scroll = Default::default();
        self.selector.column = false;
        self.profile_open = true;
        match peer {
            Peer::User(user) => self.session.show_user(user),
            Peer::Chat(chat) => self.session.show_profile(chat),
        }
        self.refresh(cx);
    }

    pub(super) fn profile_back(&mut self, cx: &mut Context<Self>) {
        if self.mine.card.take().is_some() {
            return cx.notify();
        }
        if self.session.profile_back() {
            self.profile_scroll = Default::default();
            if let Some(place) = self.profile_places.pop() {
                self.profile_scroll.set_offset(place);
            }
            self.refresh(cx);
        } else {
            self.toggle_profile(cx);
        }
    }

    fn open_part(&mut self, part: Part, cx: &mut Context<Self>) {
        self.profile_places.push(self.profile_scroll.offset());
        self.profile_scroll = Default::default();
        self.session.open_part(part);
        self.refresh(cx);
    }

    fn open_their_gifts(&mut self, cx: &mut Context<Self>) {
        self.profile_places.push(self.profile_scroll.offset());
        self.profile_scroll = Default::default();
        self.session.open_gifts_of(Some(self.session.profile.chat));
        self.refresh(cx);
    }

    fn their_gifts(&self) -> bool {
        self.session.gifts.open && self.session.gifts.other.is_some()
    }

    /// Asks for more near the end of a part.
    pub(super) fn watch_profile(&mut self, cx: &mut Context<Self>) {
        let left = self.profile_scroll.max_offset().height + self.profile_scroll.offset().y;
        if !self.profile_open || left > px(600.) {
            return;
        }
        if self.their_gifts() {
            if !self.session.gifts.loading && !self.session.gifts.end {
                self.session.more_gifts();
                self.flush_requests(cx);
            }
        } else if self.session.profile.shown.as_ref().is_some_and(|shown| !shown.loading && !shown.end) {
            self.session.more_part();
            self.flush_requests(cx);
        }
    }

    fn peer_head(&self, chat: &Dialog, width: f32, height: f32, side: bool, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let own = &self.session.profile;
        let id = own.chat;
        let mine = own.user == Some(self.session.my_user());
        let group = self.session.group(id).copied().unwrap_or_default();
        let mut actions: Vec<Action> = vec![];
        let act = |id, icon, text, pale, press: Press| Action { id, icon, text, pale, press };
        let later: Press = Rc::new(|v, _, _, cx| v.missing(cx));
        if own.user.is_some() {
            actions.push(act(
                "message",
                st::infoProfileTopBarActionMessage,
                p.text("Чат", "Message"),
                false,
                Rc::new(move |v, _, _, cx| v.write_to(id, cx)),
            ));
        } else if !group.member && self.session.group(id).is_some() {
            actions.push(act(
                "join",
                st::infoProfileTopBarActionJoin,
                p.text("Вступить", "Join"),
                false,
                Rc::new(move |v, _, _, cx| {
                    v.session.join(id);
                    v.refresh(cx);
                }),
            ));
        }
        if !mine {
            let muted = chat.muted;
            let (icon, text) = if muted {
                (st::infoProfileTopBarActionUnmute, p.text("Вкл. звук", "Unmute"))
            } else {
                (st::infoProfileTopBarActionMute, p.text("Звук", "Mute"))
            };
            actions.push(act("mute", icon, text, false, Rc::new(move |v, _, _, cx| {
                v.session.mute_chat(id, !muted);
                v.refresh(cx);
            })));
        }
        if let Some(user) = own.user.filter(|user| !side && self.session.can_dial(*user)) {
            actions.push(act(
                "call",
                st::infoProfileTopBarActionCall,
                p.text("Звонок", "Call"),
                false,
                Rc::new(move |v, _, window, cx| v.dial_peer(user, false, window, cx)),
            ));
        }
        if let Some(linked) = own.linked.filter(|_| chat.channel) {
            actions.push(act(
                "discuss",
                st::infoProfileTopBarActionMessage,
                p.text("Обсудить", "Discuss"),
                false,
                Rc::new(move |v, _, _, cx| v.write_to(linked, cx)),
            ));
        }
        if group.manages && actions.len() < 3 {
            let text = p.text("Управление", "Manage");
            actions.push(act("manage", st::infoProfileTopBarActionManage, text, true, later.clone()));
        }
        if own.user.is_some_and(|_| !mine) && actions.len() < 3 {
            actions.push(act("gift", st::infoProfileTopBarActionGift, p.text("Подарок", "Gift"), true, later.clone()));
        }
        if own.user.is_none() && actions.len() < 3 && (group.member || self.session.group(id).is_none()) {
            let channel = chat.channel;
            actions.push(act(
                "leave",
                st::infoProfileTopBarActionLeave,
                p.text("Выйти", "Leave"),
                false,
                Rc::new(move |v, _, _, cx| v.leave_chat(id, channel, cx)),
            ));
        }
        if !side && id == self.session.history.chat {
            actions.push(act(
                "more",
                st::infoProfileTopBarActionMore,
                p.text("Ещё", "More"),
                false,
                Rc::new(|v, event, _, cx| {
                    v.chat_menu = Some(top_bar::Menu::Chat(event.position()));
                    cx.notify();
                }),
            ));
        }
        let back: Press = Rc::new(|v, _, _, cx| v.profile_back(cx));
        let status = if mine {
            (p.text("в сети", "online").to_owned(), true)
        } else if let Some(user) = own.user {
            let (presence, now) = (self.session.presence(user), unix_now());
            (top_bar::status_text(presence, now, p, true), presence.online(now))
        } else {
            self.chat_status(id, chat)
        };
        self.with_balance(height, !side, |height| self.head_bar(Head {
            own: &own.own,
            peer: own.user.map_or(Peer::Chat(id), Peer::User),
            badge: chat.peer_id,
            name: chat.title.clone(),
            status,
            width,
            height,
            layer: !side,
            back: own.deeper().then_some(back),
            close: Rc::new(|v, _, _, cx| v.toggle_profile(cx)),
            photo: Rc::new(|v, _, _, cx| {
                let Some(photo) = v.session.profile.own.photo.clone() else { return };
                v.viewer.clear(cx);
                v.session.open_media(photo);
                v.refresh(cx);
            }),
            actions,
        }, cx))
    }

    fn write_to(&mut self, chat: i64, cx: &mut Context<Self>) {
        if chat != self.session.history.chat {
            self.select(chat, cx);
        } else if !self.side_profile {
            self.toggle_profile(cx);
        }
    }

    fn leave_chat(&mut self, id: i64, channel: bool, cx: &mut Context<Self>) {
        let p = self.preferences;
        let text = if channel {
            p.text("Выйти из этого канала?", "Are you sure you want to leave this channel?")
        } else {
            p.text("Выйти из этой группы?", "Are you sure you want to leave this group?")
        };
        self.confirm(text, p.text("Выйти", "Leave"), move |v, cx| {
            v.session.leave(id);
            v.refresh(cx);
        }, cx);
    }

    fn personal_channel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.session.profile.personal?;
        let chat = self.session.dialogs.get(&id).filter(|chat| chat.channel)?;
        let p = self.preferences;
        let pad = st::infoProfilePersonalChannelPadding;
        let side = st::infoPersonalChannelUserpic.photoSize;
        let name = st::infoPersonalChannelNameLabel;
        let date = st::infoPersonalChannelDateLabel;
        let mut label = p.text("Канал", "Channel").to_string();
        let count = self.session.members(id).0;
        if count > 1 {
            let text = counted(count, ["подписчик", "подписчика", "подписчиков"], ["subscriber", "subscribers"], p.english);
            label += &format!(" • {text}");
        }
        if chat.last_message() == 0 {
            let at = st::infoPersonalChannelIconPosition;
            return Some(div().id("personal-link").relative().flex_shrink_0().cursor_pointer()
                .pt(px(pad.top)).pb(px(pad.bottom)).pl(px(pad.left)).pr(px(pad.right))
                .child(glyph(st::infoIconMediaChannel).absolute().left(px(at.x)).top(px(at.y)))
                .child(line(st::infoLabeled.style.font).text_color(color(st::windowActiveTextFg))
                    .child(emoji::elided(&chat.title)))
                .child(line(st::infoLabel.style.font).mt(px(st::infoLabelSkip)).text_color(color(st::infoLabel.textFg)).child(label))
                .on_click(cx.listener(move |v, _, _, cx| v.show_peer(Peer::Chat(id), cx))).into_any_element());
        }
        let title = div().flex().w_full().gap(px(st::defaultVerticalListSkip))
            .child(line(name.style.font).min_w_0().flex_1().text_color(color(name.textFg)).child(emoji::usual(&chat.title).cut().0))
            .child(line(date.style.font).flex_shrink_0().text_color(color(date.textFg))
                .children((chat.last_date > 0).then(|| dialog_date(chat.last_date, unix_now(), !p.english))));
        let preview = line(st::infoLabeled.style.font)
            .text_color(color(if chat.label || chat.service { st::dialogsTextFgService } else { st::dialogsTextFg }))
            .child(emoji::elided_with(&chat.preview, &chat.custom));
        Some(div().id("personal-channel").relative().flex_shrink_0().cursor_pointer()
            .hover(|s| s.bg(color(st::windowBgOver)))
            .pt(px(pad.top)).pb(px(pad.bottom)).pl(px(pad.left)).pr(px(st::infoPersonalChannelDateSkip))
            .child(div().absolute().left(px((pad.left - side) / 2. - st::infoPersonalChannelUserpicSkip))
                .top(px(pad.top)).child(self.userpic(Peer::Chat(id), side)))
            .child(div().h(px(side)).flex().flex_col().justify_between().child(title).child(preview))
            .child(line(st::infoLabel.style.font).mt(px(pad.bottom)).text_color(color(st::infoLabel.textFg)).child(label))
            .on_click(cx.listener(move |v, _, _, cx| v.write_to(id, cx))).into_any_element())
    }

    fn peer_details(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let own = &self.session.profile;
        let names = &own.own.usernames;
        let person = own.user.is_some();
        let bot = own.user.is_some_and(|user| self.session.presence(user) == komaru_desktop::telegram::Presence::Bot);
        let mut list = vec![];
        // By `PhoneOrHiddenValue`.
        let hidden = own.phone.is_empty() && names.is_empty() && own.own.about.is_none() && !bot;
        if person && own.known() && (!own.phone.is_empty() || hidden) {
            let phone = if hidden { p.text("Скрыт", "Hidden").to_owned() } else { phone::format(&own.phone) };
            let copied = phone.clone();
            list.push(
                self.detail("peer-phone", phone, p.text("Телефон", "Mobile"), None)
                    .when(!hidden, |s| {
                        s.cursor_pointer().on_click(cx.listener(move |v, _, _, cx| {
                            v.copy(copied.clone(), ["Номер скопирован.", "Phone number copied."], cx);
                        }))
                    })
                    .into_any_element(),
            );
        }
        let link = {
            let name = names.first().cloned().unwrap_or_default();
            let line = self.names_line(names, !person, move |v, cx| v.show_code(&name, cx), cx);
            line.or_else(|| {
                let link = Some(own.link.clone()).filter(|link| !link.is_empty())?;
                let shown = link.trim_start_matches("https://").to_owned();
                let text = div().flex().text_color(color(st::windowActiveTextFg)).child(elided(shown));
                let done = ["Ссылка скопирована в буфер обмена.", "Link copied to clipboard."];
                let line = self.detail("peer-link", text, p.text("Ссылка", "Link"), None).cursor_pointer();
                Some(line.on_click(cx.listener(move |v, _, _, cx| v.copy(link.clone(), done, cx))).into_any_element())
            })
        };
        let about = own.own.about.as_ref().map(|about| {
            let label = if person && !bot { p.text("О себе", "Bio") } else { p.text("Описание", "Description") };
            let text = self.message_text(about, message::PAPER, 0., cx.weak_entity(), window);
            self.detail("peer-about", text, label, None).into_any_element()
        });
        if person { list.extend(about.into_iter().chain(link)) } else { list.extend(link.into_iter().chain(about)) }
        list.extend(own.birthday.map(|date| self.birthday_line(date)));
        if !own.address.is_empty() {
            let text = own.address.replace('\n', " ");
            list.push(self.detail("peer-address", text, p.text("Адрес", "Location"), None).into_any_element());
        }
        list.extend(self.id_line(own.user.unwrap_or(own.chat), own.own.center, cx));
        list
    }

    fn part_button(
        &self,
        id: &'static str,
        icon: st::Icon,
        text: String,
        part: Part,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.story_button(id, icon, text, Right::Nothing)
            .on_click(cx.listener(move |v, _, _, cx| v.open_part(part, cx)))
            .into_any_element()
    }

    /// Buttons with counts of what was sent, by `SetupSharedMediaClassic`.
    fn peer_media(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let english = self.preferences.english;
        let own = &self.session.profile;
        let mut list = vec![];
        if own.stories > 0 {
            let forms = ["история", "истории", "историй"];
            let text = counted(own.stories, forms, ["post", "posts"], english);
            list.push(self.part_button("peer-stories", st::infoIconMediaStories, text, Part::Stories, cx));
        }
        if own.own.gifts > 0 {
            let text = counted(own.own.gifts, ["подарок", "подарка", "подарков"], ["gift", "gifts"], english);
            list.push(
                self.story_button("peer-gifts", st::infoIconMediaGifts, text, Right::Nothing)
                    .on_click(cx.listener(|v, _, _, cx| v.open_their_gifts(cx)))
                    .into_any_element(),
            );
        }
        let looks = [
            ("peer-photos", st::infoIconMediaPhoto),
            ("peer-videos", st::infoIconMediaVideo),
            ("peer-files", st::infoIconMediaFile),
            ("peer-music", st::infoIconMediaAudio),
            ("peer-links", st::infoIconMediaLink),
            ("peer-polls", st::infoIconMediaPoll),
            ("peer-voice", st::infoIconMediaVoice),
            ("peer-gifs", st::infoIconMediaGif),
        ];
        for ((kind, count), (id, icon)) in Shared::ALL.into_iter().zip(own.counts).zip(looks) {
            if count > 0 {
                list.push(self.part_button(id, icon, count_text(kind, count, english), Part::Shared(kind), cx));
            }
        }
        if own.groups > 0 {
            let forms = ["общая группа", "общие группы", "общих групп"];
            let text = counted(own.groups, forms, ["group in common", "groups in common"], english);
            list.push(self.part_button("peer-groups", st::infoIconMediaGroup, text, Part::Groups, cx));
        }
        list
    }

    fn channel_people(&self, chat: &Dialog, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let own = &self.session.profile;
        let english = self.preferences.english;
        let mut list = vec![];
        if !chat.channel || !own.sees_members {
            return list;
        }
        if own.all_members > 0 {
            let forms = ["подписчик", "подписчика", "подписчиков"];
            let text = counted(own.all_members, forms, ["subscriber", "subscribers"], english);
            list.push(self.part_button("peer-members", st::infoIconMembers, text, Part::Members, cx));
        }
        if own.admins > 0 {
            let forms = ["администратор", "администратора", "администраторов"];
            let text = counted(own.admins, forms, ["administrator", "administrators"], english);
            let place = st::infoChannelAdminsIconPosition;
            list.push(
                row_button("peer-admins", st::infoSharedMediaButton, None, text, Right::Nothing)
                    .child(div().absolute().left(px(place.x)).top(px(place.y)).child(glyph(st::menuIconAdmin)))
                    .on_click(cx.listener(|v, _, _, cx| v.open_part(Part::Admins, cx)))
                    .into_any_element(),
            );
        }
        list
    }

    fn peer_actions(&self, chat: &Dialog, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let own = &self.session.profile;
        let id = own.chat;
        let mut list = vec![];
        let place = st::infoSharedMediaButtonIconPosition;
        let red = |id: &'static str, icon: st::Icon, text: &'static str| {
            row_button(id, st::infoBlockButton, None, text, Right::Nothing)
                .child(div().absolute().left(px(place.x)).top(px(place.y)).child(glyph(icon)))
        };
        let pale = st::defaultCheckbox.disabledOpacity as f32;
        if let Some(user) = own.user {
            if user == self.session.my_user() {
                return list;
            }
            let bot = self.session.presence(user) == komaru_desktop::telegram::Presence::Bot;
            if own.contact == Some(true) {
                for (id, icon, text) in [
                    ("peer-share", st::infoIconShare, p.text("Поделиться контактом", "Share this contact")),
                    ("peer-edit", st::infoIconEdit, p.text("Изменить контакт", "Edit contact")),
                ] {
                    let row = self.story_button(id, icon, text, Right::Nothing).opacity(pale);
                    list.push(row.on_click(cx.listener(|v, _, _, cx| v.missing(cx))).into_any_element());
                }
                let row = self.story_button(
                    "peer-forget",
                    st::infoIconDelete,
                    p.text("Удалить контакт", "Delete contact"),
                    Right::Nothing,
                );
                list.push(row.on_click(cx.listener(|v, _, _, cx| {
                    let p = v.preferences;
                    let text = p.text("Удалить этот контакт?", "Are you sure you want to delete this contact?");
                    v.confirm(text, p.text("Удалить", "Delete"), |v, cx| {
                        v.session.remove_contact();
                        v.refresh(cx);
                    }, cx);
                })).into_any_element());
            }
            let service = matches!(self.session.presence(user), komaru_desktop::telegram::Presence::Service(_));
            if own.known() && !service {
                let blocked = own.blocked;
                let text = match (blocked, bot) {
                    (true, true) => p.text("Перезапустить бота", "Restart bot"),
                    (true, false) => p.text("Разблокировать", "Unblock user"),
                    (false, true) => p.text("Остановить и заблокировать", "Stop and block bot"),
                    (false, false) => p.text("Заблокировать", "Block user"),
                };
                list.push(red("peer-block", st::infoIconBlock, text).on_click(cx.listener(move |v, _, _, cx| {
                    let p = v.preferences;
                    if blocked {
                        v.session.block_user(false);
                        return v.refresh(cx);
                    }
                    let text = p.text("Заблокировать? Писать и звонить вам больше не получится.", "Do you want to block this user from messaging and calling you?");
                    v.confirm(text, p.text("Заблокировать", "Block"), |v, cx| {
                        v.session.block_user(true);
                        v.refresh(cx);
                    }, cx);
                })).into_any_element());
            }
        } else if chat.channel && let Some(group) = self.session.group(id) {
            if group.member {
                let text = p.text("Выйти из канала", "Leave channel");
                let row = self.story_button("peer-leave", st::infoIconLeave, text, Right::Nothing);
                list.push(row.on_click(cx.listener(move |v, _, _, cx| v.leave_chat(id, true, cx))).into_any_element());
            } else {
                let text = p.text("Подписаться", "Join Channel");
                let row = self.story_button("peer-join", st::infoIconAddMember, text, Right::Nothing);
                list.push(row.on_click(cx.listener(move |v, _, _, cx| {
                    v.session.join(id);
                    v.refresh(cx);
                })).into_any_element());
                list.push(gap(st::infoBlockButtonSkip));
            }
            if !group.owner {
                let row = red("peer-report", st::infoIconReport, p.text("Пожаловаться", "Report")).opacity(pale);
                list.push(row.on_click(cx.listener(|v, _, _, cx| v.missing(cx))).into_any_element());
            }
        }
        list
    }

    fn member_row(&self, i: usize, member: &Member, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let (peer, item) = (member.peer, st::infoMembersList.item);
        let user = match peer {
            Peer::User(user) => Some(user),
            Peer::Chat(_) => None,
        };
        let (status, active) = user.map_or((p.text("канал", "channel").to_owned(), false), |user| {
            let presence = self.session.presence(user);
            (online_text(presence, now, p), presence.online(now))
        });
        let tag = match (member.tag.is_empty(), member.rank) {
            (false, _) => member.tag.clone(),
            (true, Rank::Owner) => p.text("владелец", "owner").to_owned(),
            (true, Rank::Admin) => p.text("админ", "admin").to_owned(),
            (true, Rank::Usual) => String::new(),
        };
        let fg = color(match member.rank {
            Rank::Owner => st::rankOwnerFg,
            Rank::Admin => st::rankAdminFg,
            Rank::Usual => st::rankUserFg,
        });
        let pill = st::memberTagPillPadding;
        let name = user.and_then(|user| self.session.users.get(&user)).map_or(self.session.peer_name(peer), String::as_str);
        div()
            .id(("peer-member", i))
            .relative()
            .flex()
            .flex_shrink_0()
            .h(px(item.height))
            .pl(px(item.namePosition.x))
            .pr(px(st::defaultPeerListItem.photoPosition.x + st::contactsCheckPosition.x))
            .cursor_pointer()
            .hover(|s| s.bg(color(st::windowBgOver)))
            .child(widgets::ripple(("member", i), 0., st::windowBgRipple))
            .child(
                div()
                    .absolute()
                    .left(px(item.photoPosition.x))
                    .top(px(item.photoPosition.y))
                    .child(self.userpic(peer, item.photoSize)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        line(item.nameStyle.font)
                            .flex()
                            .mt(px(item.namePosition.y))
                            .text_color(color(item.nameFg))
                            .child(self.badges.name_with(("member-name", i), name, user, self.status_mark(peer, Look::Usual))),
                    )
                    .child(
                        line(st::normalFont)
                            .flex()
                            .mt(px(item.statusPosition.y - item.namePosition.y - height(item.nameStyle.font)))
                            .text_color(color(if active { item.statusFgActive } else { item.statusFg }))
                            .child(elided(status)),
                    ),
            )
            .when(!tag.is_empty(), |s| {
                let high = pill.top + height(st::normalFont) + pill.bottom;
                s.child(
                    line(st::normalFont)
                        .flex_shrink_0()
                        .ml(px(st::contactsCheckPosition.x))
                        .mt(px(item.namePosition.y))
                        .h(px(high))
                        .text_color(fg)
                        .when(member.rank != Rank::Usual, |s| {
                            s.px(px(pill.left)).rounded_full().bg(my_profile::faded(fg, 0.12))
                        })
                        .child(div().mt(px(pill.top)).child(tag)),
                )
            })
            .on_click(cx.listener(move |v, _, _, cx| v.show_peer(peer, cx)))
            .into_any_element()
    }

    fn members_block(&self, chat: &Dialog, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let own = &self.session.profile;
        if chat.private || chat.channel || own.members.is_empty() {
            return vec![];
        }
        let (icon, title, button) =
            (st::infoGroupMembersIconPosition, st::infoBlockHeaderPosition, st::infoMembersButtonPosition);
        let text = counted(own.all_members, ["УЧАСТНИК", "УЧАСТНИКА", "УЧАСТНИКОВ"], ["MEMBER", "MEMBERS"], p.english);
        let mut list = vec![
            div()
                .relative()
                .flex_shrink_0()
                .h(px(st::infoMembersHeader))
                .child(
                    div()
                        .id("peer-all-members")
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(st::infoProfileSkip))
                        .h(px(st::infoMembersButton.height))
                        .cursor_pointer()
                        .hover(|s| s.bg(color(st::windowBgOver)))
                        .child(widgets::ripple("peer-all-members", 0., st::windowBgRipple))
                        .on_click(cx.listener(|v, _, _, cx| v.open_part(Part::Members, cx)))
                        .child(
                            div().absolute().right(px(button.x)).top(px(button.y)).child(
                                icon_button("peer-group-admins", st::infoMembersAdmins).on_click(cx.listener(|v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.open_part(Part::Admins, cx);
                                })),
                            ),
                        ),
                )
                .child(div().absolute().left(px(icon.x)).top(px(icon.y)).child(glyph(st::infoIconMembers)))
                .child(
                    line(st::infoBlockHeaderLabel.style.font)
                        .absolute()
                        .left(px(title.x))
                        .top(px(title.y))
                        .text_color(color(st::infoBlockHeaderLabel.textFg))
                        .child(text),
                )
                .into_any_element(),
        ];
        let now = unix_now();
        list.extend(own.members.iter().enumerate().map(|(i, member)| self.member_row(i, member, now, cx)));
        list.push(gap(st::membersMarginBottom));
        list
    }

    /// The month of what is shown, by `Provider::sectionTitle`.
    fn part_header(&self, row: &Row, by_day: bool) -> String {
        let p = self.preferences;
        let date = day(row.timestamp);
        let mut parts = date.split('.').map(|part| part.parse::<i64>().unwrap_or(1));
        let (date, month, year) = (parts.next().unwrap_or(1), parts.next().unwrap_or(1), parts.next().unwrap_or(0));
        if by_day {
            let same = day(unix_now()).ends_with(&format!(".{year}"));
            return settings_account::birthday_text((date, month, if same { 0 } else { year }), p);
        }
        let [ru, en] = MONTHS[(month - 1).clamp(0, 11) as usize];
        format!("{} {year}", p.text(ru, en))
    }

    fn media_tile(&self, row: &Arc<Row>, width: f32, high: f32, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let base = div()
            .id(("peer-media", id as u64))
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(high))
            .overflow_hidden()
            .bg(color(st::overviewPhotoBg));
        let Some(media) = row.media.as_ref() else { return base.into_any_element() };
        let key = (self.session.profile.chat, id, media.id, true);
        let reveal = self.viewer.reveals.get(key);
        if media.spoiler && reveal.is_none() {
            return base.cursor_pointer().child(self.viewer.concealed(media, [0.; 4], None))
                .on_click(cx.listener(move |v, event: &gpui::ClickEvent, _, cx| {
                    v.viewer.reveals.show(key, event.position());
                    cx.notify();
                })).into_any_element();
        }
        let small = media.thumb.unwrap_or(-media.id);
        base.cursor_pointer()
            .child(div().absolute().inset_0().child(self.viewer.picture(small, media.mini.clone(), [0.; 4], false)))
            .children(self.viewer.sharp(media, (width, high), [0.; 4]))
            .when(media.kind == Kind::Video, |s| {
                let (margin, padding) = (st::overviewVideoStatusMargin, st::overviewVideoStatusPadding);
                s.child(
                    div()
                        .absolute()
                        .left(px(margin))
                        .bottom(px(margin))
                        .flex()
                        .items_center()
                        .gap(px(padding.x))
                        .px(px(padding.x))
                        .rounded(px(st::overviewVideoStatusRadius))
                        .bg(color(st::msgDateImgBg))
                        .child(glyph(st::overviewVideoPlay))
                        .child(
                            line(st::normalFont)
                                .text_color(color(st::msgDateImgFg))
                                .child(message::duration(media.duration)),
                        ),
                )
            })
            .when(reveal.is_some_and(|r| r.animating()), |s| s.child(self.viewer.concealed(media, [0.; 4], reveal)))
            .on_click(cx.listener(move |v, _, _, cx| v.open_shared(id, cx)))
            .into_any_element()
    }

    fn open_shared(&mut self, id: i64, cx: &mut Context<Self>) {
        let file = self.session.profile.shown.as_ref().and_then(|part| part.rows.iter().find(|r| r.id == id))
            .and_then(|row| row.media.as_ref());
        if file.is_some_and(|m| self.session.attachments.playing(m.id, id)) && self.viewer.has_player() {
            self.viewer.toggle();
            return cx.notify();
        }
        self.viewer.clear(cx);
        self.session.open_shared(id);
        self.refresh(cx);
    }

    /// Goes to the message in the chat.
    fn show_in_chat(&mut self, id: i64, cx: &mut Context<Self>) {
        let chat = self.session.profile.chat;
        if chat != self.session.history.chat {
            self.open_chat(chat, 0, cx);
        } else if !self.side_profile {
            self.toggle_profile(cx);
        }
        self.jump_to(id, cx);
    }

    /// Music and voice messages, by the song layout of `Document`.
    fn song_row(&self, row: &Arc<Row>, voice: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let look = st::overviewFileLayout;
        let id = row.id;
        let Some(media) = row.media.as_ref() else { return div().into_any_element() };
        let active = self.session.attachments.playing(media.id, id);
        let playing = active && self.viewer.has_player() && !self.viewer.paused();
        let (title, status) = if voice {
            let author = message::sender(row).map(|peer| self.session.peer_name(peer).to_owned()).unwrap_or_default();
            (author, format!("{} {}, {}", day(row.timestamp), time(row.timestamp), message::duration(media.duration)))
        } else {
            let duration = message::duration(media.duration);
            let status = if active && self.viewer.has_player() {
                format!("{} / {duration}", message::duration(self.viewer.played().as_secs() as i64))
            } else {
                format!("{duration}, {}", size_text(media.bytes, !p.english))
            };
            (media.title.clone(), status)
        };
        let (padding, thumb) = (look.songPadding, look.songThumbSize);
        div()
            .id(("peer-song", id as u64))
            .relative()
            .flex_shrink_0()
            .h(px(padding.top + thumb + padding.bottom))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .left(px(padding.left))
                    .top(px(padding.top))
                    .size(px(thumb))
                    .rounded_full()
                    .bg(color(look.songIconBg))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!voice && (media.thumb.is_some() || media.mini.is_some()), |s| {
                        s.child(div().absolute().inset_0()
                            .child(self.viewer.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), [thumb / 2.; 4], false)))
                            .child(div().absolute().inset_0().rounded_full().bg(color(st::msgDateImgBg)))
                    })
                    .child(glyph(match (voice, playing) {
                        (true, true) => look.voicePause,
                        (true, false) => look.voicePlay,
                        (false, true) => st::overviewSongPause,
                        (false, false) => st::overviewSongPlay,
                    }).relative()),
            )
            .child(
                div()
                    .absolute()
                    .left(px(padding.left + thumb + padding.right))
                    .right(px(padding.left))
                    .top(px(look.songNameTop))
                    .child(line(st::semiboldFont).flex().text_color(color(st::historyFileNameInFg)).child(elided(title)))
                    .child(
                        line(st::normalFont)
                            .flex()
                            .mt(px(look.songStatusTop - look.songNameTop - height(st::semiboldFont)))
                            .text_color(color(st::mediaInFg))
                            .child(elided(status)),
                    ),
            )
            .on_click(cx.listener(move |v, _, _, cx| v.open_shared(id, cx)))
            .into_any_element()
    }

    fn file_row(&self, row: &Arc<Row>, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let look = st::overviewFileLayout;
        let id = row.id;
        let Some(media) = row.media.as_ref() else { return div().into_any_element() };
        let (padding, thumb) = (look.filePadding, look.fileThumbSize);
        let (end, back) = file_look(&media.title);
        let round = st::roundRadiusSmall;
        let shown = media.thumb.is_some() || media.mini.is_some();
        let icon = div().absolute().left_0().top(px(st::linksBorder + padding.top)).size(px(thumb)).map(|s| {
            if shown {
                s.child(self.viewer.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), [round; 4], true))
            } else {
                s.rounded(px(round)).bg(color(back)).child(
                    line(st::overviewFileExtFont)
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(st::overviewFileExtTop))
                        .flex()
                        .justify_center()
                        .text_color(color(st::overviewFileExtFg))
                        .child(end),
                )
            }
        });
        let from = look.fileNameTop;
        let part = |top: f32, before: f32| px(top - before);
        div()
            .id(("peer-file", id as u64))
            .relative()
            .flex_shrink_0()
            .max_w(px(look.maxWidth))
            .h(px(padding.top + thumb + padding.bottom + st::lineWidth))
            .cursor_pointer()
            .child(icon)
            .child(
                div()
                    .absolute()
                    .left(px(thumb + padding.right))
                    .right_0()
                    .top_0()
                    .border_t(px(st::linksBorder))
                    .border_color(color(st::linksBorderFg))
                    .pt(px(from))
                    .child(
                        line(st::semiboldFont).flex().text_color(color(st::historyFileNameInFg)).child(elided(media.title.clone())),
                    )
                    .child(
                        line(st::normalFont)
                            .mt(part(look.fileStatusTop, from + height(st::semiboldFont)))
                            .text_color(color(st::mediaInFg))
                            .child(size_text(media.bytes, !p.english)),
                    )
                    .child(
                        div().flex().mt(part(look.fileDateTop, look.fileStatusTop + height(st::normalFont))).child(
                            line(st::normalFont)
                                .id(("peer-file-date", id as u64))
                                .text_color(color(st::mediaInFg))
                                .hover(|s| s.underline())
                                .child(format!("{} {}", day(row.timestamp), time(row.timestamp)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.show_in_chat(id, cx);
                                })),
                        ),
                    ),
            )
            .on_click(cx.listener(move |v, _, _, cx| v.open_shared(id, cx)))
            .into_any_element()
    }

    /// A message with links, by `Link` of `overview_layout.cpp`.
    fn link_row(&self, row: &Arc<Row>, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let mut links: Vec<(String, String)> = vec![];
        for (range, mark) in &row.marks {
            if let (Mark::Link(url), Some(text)) = (mark, row.body.get(range.clone())) {
                if !text.starts_with('@') && !links.iter().any(|(_, old)| old == url) {
                    links.push((text.to_owned(), url.clone()));
                }
            }
        }
        let page = row.page.as_deref();
        if let Some(page) = page.filter(|_| links.is_empty()) {
            links.push((page.url.clone(), page.url.clone()));
        }
        let host = links.first().map(|(_, url)| site(url).to_owned()).unwrap_or_default();
        let title = page.map(|page| if page.title.is_empty() { page.site.clone() } else { page.title.clone() });
        let title = title.filter(|title| !title.is_empty()).unwrap_or_else(|| host.clone());
        let about = page.map(|page| page.about.clone()).unwrap_or_default();
        let side = st::linksPhotoSize;
        let round = st::roundRadiusSmall;
        let letter: String = host.chars().next().into_iter().flat_map(char::to_uppercase).collect();
        let backs = [st::msgFile1Bg, st::msgFile2Bg, st::msgFile3Bg, st::msgFile4Bg];
        let back = backs[letter.chars().next().map_or(0, |c| c as usize % 4)];
        let picture = page.and_then(|page| page.picture.as_ref()).filter(|media| media.thumb.is_some() || media.mini.is_some());
        let thumb = div().flex_shrink_0().mt(px(st::linksMargin.top)).size(px(side)).map(|s| match picture {
            Some(media) => {
                s.child(self.viewer.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), [round; 4], true))
            }
            None => s.rounded(px(round)).bg(color(back)).flex().items_center().justify_center().child(
                line(st::linksLetterFont).text_color(color(st::linksLetterFg)).child(letter),
            ),
        });
        let low = about.is_empty() && links.len() == 1;
        let top = if low {
            st::linksMargin.top + (side - height(st::semiboldFont) - height(st::normalFont)) / 2.
        } else {
            st::linksTextTop
        };
        let margin = st::linksMargin;
        let around = height(st::normalFont);
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(st::linksPhotoPadding))
            .max_w(px(st::linksMaxWidth))
            .min_h(px(side + margin.top + margin.bottom + st::linksBorder))
            .child(thumb)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .border_t(px(st::linksBorder))
                    .border_color(color(st::linksBorderFg))
                    .pt(px(top))
                    .pb(px(margin.bottom))
                    .child(
                        line(st::semiboldFont)
                            .id(("peer-link-title", id as u64))
                            .flex()
                            .cursor_pointer()
                            .text_color(color(st::linksTextFg))
                            .child(elided(title))
                            .on_click(cx.listener(move |v, _, _, cx| v.show_in_chat(id, cx))),
                    )
                    .when(!about.is_empty(), |s| {
                        s.child(
                            div()
                                .max_h(px(3. * around))
                                .overflow_hidden()
                                .line_height(px(around))
                                .text_size(px(real_size(st::normalFont.size)))
                                .text_color(color(st::linksTextFg))
                                .child(about),
                        )
                    })
                    .children(links.into_iter().enumerate().map(|(i, (text, url))| {
                        line(st::normalFont)
                            .id(("peer-link", (id as usize).wrapping_mul(16).wrapping_add(i)))
                            .flex()
                            .cursor_pointer()
                            .text_color(color(st::windowActiveTextFg))
                            .child(elided(text))
                            .on_click(cx.listener(move |v, _, _, cx| v.open_link(&url, false, cx)))
                    })),
            )
            .into_any_element()
    }

    fn part_rows(&self, shown: &Shown, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let mut list = vec![];
        let empty = shown.rows.is_empty() && shown.members.is_empty() && shown.chats.is_empty();
        if empty {
            let text = if shown.known { p.text("Здесь пока пусто.", "Nothing here yet.") } else { p.text("Загрузка…", "Loading…") };
            return vec![my_profile::note(text).into_any_element()];
        }
        match shown.part {
            Part::Members | Part::Admins => {
                let now = unix_now();
                list.push(gap(st::infoCommonGroupsMargin.top));
                list.extend(shown.members.iter().enumerate().map(|(i, member)| self.member_row(i, member, now, cx)));
            }
            Part::Groups => {
                let item = st::infoCommonGroupsListItem;
                list.push(gap(st::infoCommonGroupsMargin.top));
                for &chat in &shown.chats {
                    let name = self.session.peer_name(Peer::Chat(chat)).to_owned();
                    list.push(
                        div()
                            .id(("peer-group", chat.unsigned_abs()))
                            .relative()
                            .flex()
                            .flex_shrink_0()
                            .h(px(item.height))
                            .pl(px(item.namePosition.x))
                            .pr(px(st::boxRowPadding.right))
                            .cursor_pointer()
                            .hover(|s| s.bg(color(st::windowBgOver)))
                            .child(widgets::ripple(("group", chat), 0., st::windowBgRipple))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(item.photoPosition.x))
                                    .top(px(item.photoPosition.y))
                                    .child(self.userpic(Peer::Chat(chat), item.photoSize)),
                            )
                            .child(
                                line(item.nameStyle.font)
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .mt(px(item.namePosition.y))
                                    .text_color(color(item.nameFg))
                                    .child(elided(name)),
                            )
                            .on_click(cx.listener(move |v, _, _, cx| v.select(chat, cx)))
                            .into_any_element(),
                    );
                }
            }
            Part::Stories | Part::Shared(_) => {
                let tiles = matches!(shown.part, Part::Stories | Part::Shared(Shared::Photos | Shared::Videos | Shared::Gifs));
                let by_day = shown.part == Part::Shared(Shared::Links);
                let plain = matches!(shown.part, Part::Stories | Part::Shared(Shared::Music));
                let side = st::infoMediaHeaderPosition.x;
                let mut from = 0;
                while from < shown.rows.len() {
                    let header = if plain { String::new() } else { self.part_header(&shown.rows[from], by_day) };
                    let same = |row: &Arc<Row>| plain || self.part_header(row, by_day) == header;
                    let count = shown.rows[from..].iter().take_while(|row| same(row)).count().max(1);
                    let rows = &shown.rows[from..from + count];
                    from += count;
                    if header.is_empty() {
                        list.push(gap(st::infoMediaMargin.top));
                    } else {
                        list.push(
                            line(st::infoMediaHeaderStyle.font)
                                .flex_shrink_0()
                                .h(px(st::infoMediaHeaderHeight))
                                .pt(px(st::infoMediaHeaderPosition.y))
                                .pl(px(side))
                                .text_color(color(st::infoMediaHeaderFg))
                                .child(header)
                                .into_any_element(),
                        );
                    }
                    if tiles {
                        let (count, own, left) = grid(width);
                        let high = if shown.part == Part::Stories { my_profile::portrait(own) } else { own };
                        list.push(
                            div()
                                .flex()
                                .flex_col()
                                .flex_shrink_0()
                                .pl(px(left))
                                .pb(px(st::infoMediaMargin.bottom))
                                .gap(px(st::infoMediaSkip))
                                .children(rows.chunks(count).map(|part| {
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .gap(px(st::infoMediaSkip))
                                        .children(part.iter().map(|row| self.media_tile(row, own, high, cx)))
                                }))
                                .into_any_element(),
                        );
                        continue;
                    }
                    for row in rows {
                        list.push(match shown.part {
                            Part::Shared(Shared::Music) => self.song_row(row, false, cx),
                            Part::Shared(Shared::Voice) => self.song_row(row, true, cx),
                            Part::Shared(Shared::Files) => {
                                div().flex_shrink_0().px(px(side)).child(self.file_row(row, cx)).into_any_element()
                            }
                            Part::Shared(Shared::Polls) => {
                                let id = row.id;
                                line(st::normalFont)
                                    .id(("peer-poll", id as u64))
                                    .flex()
                                    .flex_shrink_0()
                                    .px(px(side))
                                    .py(px(st::infoMediaHeaderPosition.y))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(color(st::windowBgOver)))
                                    .child(elided(row.body.replace('\n', " ")))
                                    .on_click(cx.listener(move |v, _, _, cx| v.show_in_chat(id, cx)))
                                    .into_any_element()
                            }
                            _ => div().flex_shrink_0().px(px(side)).child(self.link_row(row, cx)).into_any_element(),
                        });
                    }
                }
            }
        }
        list
    }

    fn part_bar(&self, side: bool, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let bar = if side { st::infoTopBar } else { st::infoLayerTopBar };
        let title = match self.session.profile.shown.as_ref().map(|shown| shown.part) {
            _ if self.their_gifts() => p.text("Подарки", "Gifts"),
            Some(Part::Stories) => p.text("Истории", "Stories"),
            Some(Part::Groups) => p.text("Общие группы", "Groups in common"),
            Some(Part::Admins) => p.text("Администраторы", "Administrators"),
            Some(Part::Members) if self.session.group(self.session.profile.chat).is_some_and(|own| own.channel) => {
                p.text("Подписчики", "Subscribers")
            }
            Some(Part::Shared(kind)) => match kind {
                Shared::Photos => p.text("Фотографии", "Photos"),
                Shared::Videos => p.text("Видео", "Videos"),
                Shared::Files => p.text("Файлы", "Files"),
                Shared::Music => p.text("Музыка", "Audio files"),
                Shared::Links => p.text("Ссылки", "Shared links"),
                Shared::Polls => p.text("Опросы", "Polls"),
                Shared::Voice => p.text("Голосовые сообщения", "Voice messages"),
                Shared::Gifs => "GIF",
            },
            _ => p.text("Участники", "Members"),
        };
        div()
            .flex()
            .flex_shrink_0()
            .h(px(bar.height))
            .child(icon_button("peer-back", bar.back).on_click(cx.listener(|v, _, _, cx| v.profile_back(cx))))
            .child(
                line(bar.title.style.font)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .mt(px(bar.titlePosition.y))
                    .text_color(color(bar.title.textFg))
                    .child(elided(title)),
            )
            .child(
                icon_button("peer-close", if side { st::infoTopBarClose } else { st::infoLayerTopBarClose })
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_profile(cx))),
            )
    }

    /// The bar, what is under it and whether the bar stands over it.
    fn profile_parts(&self, width: f32, side: bool, window: &Window, cx: &mut Context<Self>) -> (Div, Vec<AnyElement>, bool) {
        let own = &self.session.profile;
        if self.their_gifts() {
            return (self.part_bar(side, cx), self.gifts_page(width, window, cx), false);
        }
        if let Some(shown) = &own.shown {
            return (self.part_bar(side, cx), self.part_rows(shown, width, cx), false);
        }
        let Some(chat) = self.session.dialogs.get(&own.chat) else { return (div(), vec![], false) };
        let scrolled = unscaled((-self.profile_scroll.offset().y).min(self.profile_scroll.max_offset().height)).max(0.);
        let full = self.profile_height();
        let bar = self.peer_head(chat, width, (full - scrolled).clamp(LEAST, full), side, cx);
        let mut rows = vec![gap(full)];
        rows.extend(self.music_card(&own.own, width, cx).map(IntoElement::into_any_element));
        let mut details = self.peer_details(window, cx);
        if let Some(channel) = self.personal_channel(cx) {
            details.insert(0, channel);
        }
        if own.contact == Some(false) && own.user != Some(self.session.my_user()) && !chat.title.is_empty() && self.can_add(own.user) {
            details.push(
                row_button("peer-add", st::infoMainButton, None, self.preferences.text("Добавить в контакты", "Add to contacts"), Right::Nothing)
                    .on_click(cx.listener(|v, _, _, cx| {
                        let p = v.preferences;
                        let text = p.text("Добавить этого человека в контакты?", "Add this person to your contacts?");
                        v.ask(text, p.text("Добавить", "Add"), |v, cx| {
                            v.session.add_contact();
                            v.refresh(cx);
                        }, cx);
                    }))
                    .into_any_element(),
            );
        }
        let blocks = [
            details,
            self.peer_media(cx),
            self.channel_people(chat, cx),
            self.peer_actions(chat, cx),
            self.members_block(chat, cx),
        ];
        let mut first = true;
        for block in blocks.into_iter().filter(|block| !block.is_empty()) {
            if !first {
                rows.push(gap(st::infoProfileSkip));
                rows.push(divider().into_any_element());
            }
            first = false;
            rows.push(gap(st::infoProfileSkip));
            rows.extend(block);
        }
        rows.push(gap(st::infoProfileSkip));
        (bar, rows, true)
    }

    fn can_add(&self, user: Option<i64>) -> bool {
        use komaru_desktop::telegram::Presence;
        user.is_some_and(|user| !matches!(self.session.presence(user), Presence::Bot | Presence::Service(_)))
    }

    fn profile_content(&self, rows: Vec<AnyElement>) -> gpui::Stateful<Div> {
        div()
            .id("peer-content")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.profile_scroll)
            .children(rows)
    }

    /// The third column.
    pub(super) fn profile_side(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let (bar, rows, over) = self.profile_parts(width - st::lineWidth, true, window, cx);
        let scroll = self.profile_bar("peer-side", over);
        let content = self.profile_content(rows).flex_1();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(color(st::windowBg))
            .text_size(px(real_size(st::normalFont.size)))
            .map(|s| if over { s.child(content).child(bar) } else { s.child(bar).child(content) })
            .child(scroll)
    }

    fn profile_bar(&self, key: &'static str, over: bool) -> impl IntoElement + use<> {
        let scrolled = unscaled((-self.profile_scroll.offset().y).min(self.profile_scroll.max_offset().height)).max(0.);
        let full = self.profile_height();
        let skip = if over { (full - scrolled).clamp(LEAST, full) } else { 0. };
        let own = scrollbar::Scrolled::Handle(self.profile_scroll.clone());
        scrollbar::scrollbar(key, st::defaultScrollArea, own, skip)
    }

    /// The profile over the window, when there is no place for the column.
    pub(super) fn profile_layer(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let card = (self.their_gifts() && self.mine.card.is_some())
            .then(|| self.my_card(settings::Place::new(window).height, window, cx))
            .flatten();
        if !self.profile_open || self.side_profile || self.session.profile.chat == 0 {
            return card;
        }
        let place = settings::Place::new(window);
        let (bar, rows, over) = self.profile_parts(place.width, false, window, cx);
        let fits = !place.whole && self.profile_scroll.max_offset().height <= gpui::px(0.);
        let content = self.profile_content(rows);
        let layer = place
            .layer("peer-layer", fits)
            .map(|s| if over { s.child(content).child(bar) } else { s.child(bar).child(content) })
            .child(self.profile_bar("peer-layer", over));
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("peer-fade")
                        .occlude()
                        .size_full()
                        .flex()
                        .justify_center()
                        .items_start()
                        .pt(px(place.top))
                        .bg(color(st::layerBg))
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_profile(cx)))
                        .child(div().id("peer-place").occlude().on_click(|_, _, cx| cx.stop_propagation()).child(layer))
                        .opacity(widgets::shown("peer-show", st::boxDuration, widgets::circ)),
                )
                .children(card),
        )
    }
}

/// Checked together with the window.
pub(super) fn check() {
    assert_eq!(phone::format("79990001122"), "+7 999 000 1122");
    assert_eq!(file_look("Отчёт.PDF"), ("pdf".into(), st::msgFile3Bg));
    assert_eq!(file_look("a.zip").1, st::msgFile4Bg);
    assert_eq!((site("https://www.example.com/a?b"), site("t.me/a")), ("example.com", "t.me"));
    assert_eq!(count_text(Shared::Photos, 1234, false), "1\u{a0}234 фотографии");
    assert_eq!(count_text(Shared::Links, 1, true), "1 shared link");
}

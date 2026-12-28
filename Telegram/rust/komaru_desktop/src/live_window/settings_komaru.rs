//! Settings of AyuGram and KomaruGram, by `ayu/ui/settings`, and what they
//! change in the window.

use super::original::*;
use super::popups::{Body, Popup, Slide};
use super::settings::*;
use super::visuals::*;
use super::*;
use gpui::AnyElement;
use komaru_desktop::preferences::{Filter, Preferences};
use komaru_desktop::telegram::Row;
use komaru_desktop::telegram::account::Ghost;
use komaru_style as st;
use std::rc::Rc;

/// Items of the main menu that can be hidden, by the bits of `hidden_menu`.
pub(super) const MENU: [(&str, [&str; 2]); 11] = [
    ("menu-profile", ["Мой профиль", "My Profile"]),
    ("menu-plugins", ["Плагины", "Plugins"]),
    ("menu-group", ["Создать группу", "New Group"]),
    ("menu-channel", ["Создать канал", "New Channel"]),
    ("menu-contacts", ["Контакты", "Contacts"]),
    ("menu-calls", ["Звонки", "Calls"]),
    ("menu-saved", ["Избранное", "Saved Messages"]),
    ("menu-wallet", ["Деньги", "Wallet"]),
    ("menu-read", ["Прочитать всё на сервере", "Read on Server"]),
    ("menu-ghost", ["Режим призрака", "Ghost Mode"]),
    ("menu-streamer", ["Режим стримера", "Streamer Mode"]),
];

/// Names without piles of marks over letters.
pub(super) fn clean(text: &str, preferences: Preferences) -> String {
    if !preferences.filter_zalgo || text.is_ascii() {
        return text.to_owned();
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut left = vec![];
    let mut end = 0;
    for (start, size) in komaru_core::text::zalgo(&units) {
        left.extend_from_slice(&units[end..start]);
        end = start + size;
    }
    left.extend_from_slice(&units[end..]);
    String::from_utf16_lossy(&left)
}

/// The number of a chat, the ones of groups and channels are written in two
/// ways.
pub(super) fn peer_id(id: i64, preferences: Preferences) -> Option<String> {
    const CHANNEL: i64 = -1_000_000_000_000;
    match preferences.ids {
        0 if id < CHANNEL => Some((CHANNEL - id).to_string()),
        0 => Some(id.abs().to_string()),
        1 => Some(id.to_string()),
        _ => None,
    }
}

fn compile(filters: &[Filter]) -> komaru_core::filter::Set {
    let filters = filters.iter().enumerate().map(|(i, filter)| komaru_core::backup::Filter {
        id: i.to_le_bytes().to_vec(),
        text: filter.text.clone().into_bytes(),
        enabled: !filter.off,
        reversed: filter.reversed,
        case_insensitive: !filter.case_sensitive,
        dialog_id: None,
    });
    komaru_core::filter::Set::new(filters.collect(), vec![]).0
}

impl LiveWindow {
    pub(super) fn ghost(&self) -> Ghost {
        let p = self.preferences;
        Ghost {
            read: p.ghost && !p.ghost_reads,
            online: p.ghost && !p.ghost_online,
            typing: p.ghost && !p.ghost_types,
            read_after_send: p.read_after_send,
        }
    }

    pub(super) fn toggle_ghost(&mut self, cx: &mut Context<Self>) {
        self.preferences.ghost = !self.preferences.ghost;
        self.save_preferences(cx);
        self.refresh(cx);
    }

    /// Tells the server about the window and about messages that are seen.
    pub(super) fn presence(&mut self, window: &Window, cx: &mut Context<Self>) {
        let active = window.is_window_active();
        self.session.set_active(active);
        let covered = self.settings || self.menu || self.session.mine.open || (self.profile_open && !self.side_profile);
        let shown = !self.narrow || !self.search_mode;
        if active && !covered && shown && !self.away_from_bottom && !self.session.history.has_newer {
            self.session.read_history(false);
        }
        self.flush_requests(cx);
    }

    /// Whether the message is hidden by the settings.
    pub(super) fn filtered(&self, row: &Row) -> bool {
        let p = self.preferences;
        if row.outgoing {
            return false;
        }
        let from = |list: &[i64]| {
            [row.user, row.sender_chat].into_iter().flatten().any(|id| list.contains(&id))
        };
        // In a chat with the person they are still shown.
        let private = self
            .session
            .dialogs
            .get(&self.session.history.chat)
            .is_some_and(|dialog| dialog.private);
        (!private && from(&self.lists.shadow))
            || (!private && p.hide_blocked && from(&self.session.account.blocked))
            || (p.filters && self.filters.find(self.session.history.chat, row.body.as_bytes()))
    }

    pub(super) fn use_lists(&mut self) {
        self.filters = compile(&self.lists.filters);
        komaru_desktop::telegram::rtc::choose_devices(&self.lists.devices);
    }

    pub(super) fn save_lists(&mut self, cx: &mut Context<Self>) {
        self.use_lists();
        if self.connection.is_some() && self.lists.save().is_err() {
            self.show_toast("Не удалось сохранить настройки", cx);
        }
        self.refresh(cx);
    }

    pub(super) fn ghost_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let all = [!p.ghost_reads, !p.ghost_online, !p.ghost_types];
        let count = all.iter().filter(|on| **on).count();
        vec![
            skip().into_any_element(),
            subsection(p.text("Режим призрака", "Ghost essentials")).into_any_element(),
            plain(
                "ghost",
                format!("{} {count}/3", p.text("Режим призрака", "Ghost Mode")),
                Right::Toggle(p.ghost),
            )
            .on_click(cx.listener(|v, _, _, cx| v.toggle_ghost(cx)))
            .into_any_element(),
            self.preference(
                "ghost-read",
                p.text("Не читать сообщения", "Don't Read Messages"),
                all[0],
                |p| p.ghost_reads = !p.ghost_reads,
                cx,
            )
            .into_any_element(),
            self.preference(
                "ghost-online",
                p.text("Не показывать «в сети»", "Don't Send Online"),
                all[1],
                |p| p.ghost_online = !p.ghost_online,
                cx,
            )
            .into_any_element(),
            self.preference(
                "ghost-typing",
                p.text("Не показывать набор текста", "Don't Send Typing"),
                all[2],
                |p| p.ghost_types = !p.ghost_types,
                cx,
            )
            .into_any_element(),
            self.later(p.text("Не читать истории", "Don't Read Stories"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            self.preference(
                "read-after",
                p.text("Читать при ответе", "Read on Interact"),
                p.read_after_send,
                |p| p.read_after_send = !p.read_after_send,
                cx,
            )
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Когда вы отправите сообщение, чат станет прочитанным даже в режиме призрака.",
                "Automatically marks a message as read when you send a new one.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            self.later(p.text("Отложенная отправка", "Schedule Messages"), cx),
            self.later(p.text("Отправка без звука", "Send without Sound"), cx),
            self.later(p.text("Предупреждать перед историями", "Story Ghost Mode Alert"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Шпионаж", "Spy essentials")).into_any_element(),
            self.later(p.text("Сохранять удалённые сообщения", "Save Deleted Messages"), cx),
            self.later(p.text("Сохранять историю правок", "Save Edits History"), cx),
            self.later(p.text("Сохранять в чатах с ботами", "Save for Bots"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Другое", "Other")).into_any_element(),
            self.later(p.text("Локальный Premium", "Local Telegram Premium"), cx),
            self.later(p.text("Отключить рекламу", "Disable Ads"), cx),
            skip().into_any_element(),
        ]
    }

    fn edit_filter(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let p = self.preferences;
        let now = index.and_then(|i| self.lists.filters.get(i)).cloned().unwrap_or_default();
        let popup = Popup {
            title: if index.is_some() {
                p.text("Изменить фильтр", "Edit Filter").into()
            } else {
                p.text("Новый фильтр", "Add Filter").into()
            },
            body: Body::Form {
                labels: vec![p.text("Выражение", "Expression").into()],
                values: vec![now.text],
                active: 0,
                secret: false,
            },
            ok: Some((
                p.text("Сохранить", "Save").into(),
                Rc::new(move |v, answer, cx| {
                    let text = answer.values[0].clone();
                    if komaru_core::filter::Pattern::compile(&text, true).is_none() || text.is_empty() {
                        let text = v.preferences.text(
                            "Ошибка в регулярном выражении.",
                            "Regex syntax error",
                        );
                        v.show_toast(text, cx);
                        return false;
                    }
                    match index.and_then(|i| v.lists.filters.get_mut(i)) {
                        Some(filter) => filter.text = text,
                        None => v.lists.filters.push(Filter { text, ..Default::default() }),
                    }
                    v.save_lists(cx);
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    fn filter_menu(&mut self, index: usize, cx: &mut Context<Self>) {
        let p = self.preferences;
        let Some(filter) = self.lists.filters.get(index).cloned() else {
            return;
        };
        let pick = |on: bool, yes: [&'static str; 2], no: [&'static str; 2]| {
            let [ru, en] = if on { yes } else { no };
            p.text(ru, en).into()
        };
        let options = vec![
            p.text("Изменить", "Edit").into(),
            pick(filter.off, ["Включить", "Enable"], ["Выключить", "Disable"]),
            pick(
                filter.case_sensitive,
                ["Не различать регистр", "Case insensitive"],
                ["Различать регистр", "Case sensitive"],
            ),
            pick(
                filter.reversed,
                ["Скрывать совпавшие", "Hide what matches"],
                ["Скрывать всё, кроме совпавших", "Hide what does not match"],
            ),
            p.text("Удалить", "Delete").into(),
        ];
        self.choose(
            p.text("Фильтр", "Filter"),
            options,
            None,
            move |v, i, cx| {
                if i == 0 {
                    return v.edit_filter(Some(index), cx);
                }
                if let Some(filter) = v.lists.filters.get_mut(index) {
                    match i {
                        1 => filter.off = !filter.off,
                        2 => filter.case_sensitive = !filter.case_sensitive,
                        3 => filter.reversed = !filter.reversed,
                        _ => {
                            v.lists.filters.remove(index);
                        }
                    }
                }
                v.save_lists(cx);
            },
            cx,
        );
    }

    pub(super) fn filters_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let mut result = vec![
            skip().into_any_element(),
            subsection(p.text("Фильтры сообщений", "Message Filters")).into_any_element(),
            self.preference(
                "filters",
                p.text("Включить фильтры", "Enable Filters"),
                p.filters,
                |p| p.filters = !p.filters,
                cx,
            )
            .into_any_element(),
            self.preference(
                "filter-blocked",
                p.text("Скрывать сообщения заблокированных", "Hide from Blocked Users"),
                p.hide_blocked,
                |p| p.hide_blocked = !p.hide_blocked,
                cx,
            )
            .into_any_element(),
            plain(
                "shadow",
                p.text("Теневой бан", "Shadow Ban"),
                Right::Text(self.lists.shadow.len().to_string().into()),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let title = v.preferences.text("Теневой бан", "Shadow Ban");
                let now = v.lists.shadow.clone();
                let save = |v: &mut Self, users: Vec<i64>, cx: &mut Context<Self>| {
                    v.lists.shadow = users;
                    v.save_lists(cx);
                };
                v.choose_chats(title, now, true, save, cx);
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Сообщения этих людей не видны в группах. Они об этом не узнают.",
                "Messages of these people are hidden in groups. They will not know.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Общие фильтры", "Shared Filters")).into_any_element(),
        ];
        for (i, filter) in self.lists.filters.iter().enumerate() {
            let state = if filter.off { p.text("выкл.", "off") } else { "" };
            result.push(
                plain("filter", filter.text.clone(), Right::Text(state.into()))
                    .id(("filter", i))
                    .on_click(cx.listener(move |v, _, _, cx| v.filter_menu(i, cx)))
                    .into_any_element(),
            );
        }
        result.extend([
            row_button(
                "filter-add",
                st::settingsButtonLightNoIcon,
                None,
                p.text("Добавить фильтр", "Add Filter"),
                Right::Nothing,
            )
            .on_click(cx.listener(|v, _, _, cx| v.edit_filter(None, cx)))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Фильтр — это регулярное выражение. Сообщения, в которых оно найдено, скрываются во всех чатах.",
                "A filter is a regular expression. Messages where it is found are hidden in all chats.",
            ))
            .into_any_element(),
        ]);
        result
    }

    pub(super) fn general_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let ids = ["Telegram API", "Bot API", p.text("Скрыть", "Hide")];
        vec![
            skip().into_any_element(),
            subsection(p.text("Основные", "General")).into_any_element(),
            plain("peer-ids", p.text("Показывать ID", "Show Peer ID"), Right::Text(ids[usize::from(p.ids.min(2))].into()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = v.preferences;
                    v.choose(
                        p.text("Показывать ID", "Show Peer ID"),
                        ids.map(Into::into).to_vec(),
                        Some(usize::from(p.ids)),
                        |v, i, cx| {
                            v.preferences.ids = i as u8;
                            v.save_preferences(cx);
                        },
                        cx,
                    );
                }))
                .into_any_element(),
            self.preference(
                "seconds",
                p.text("Секунды во времени сообщений", "Show Message Seconds"),
                p.seconds,
                |p| p.seconds = !p.seconds,
                cx,
            )
            .into_any_element(),
            self.preference(
                "zalgo",
                p.text("Убирать залго", "Filter Zalgo"),
                p.filter_zalgo,
                |p| p.filter_zalgo = !p.filter_zalgo,
                cx,
            )
            .into_any_element(),
            self.later(p.text("Улучшенные превью ссылок", "Improve Link Previews"), cx),
            self.later(p.text("Не предупреждать при открытии ссылок", "Disable Open Link Warning"), cx),
            self.later(p.text("Уведомления без задержки", "Disable Notify Delay"), cx),
            self.later(p.text("Число сообщений в профиле", "Messages count in profile"), cx),
            self.later(p.text("Фото в высоком качестве", "HD photos"), cx),
            self.later(p.text("Ускорение загрузки", "Speed boost"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Перевод", "Translation")).into_any_element(),
            self.later(p.text("Сервис перевода", "Translation Provider"), cx),
            self.later(p.text("Перевод в меню отправки", "Translate in send menu"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection("Webview").into_any_element(),
            self.later(p.text("Выдавать себя за Android", "Spoof Client as Android"), cx),
            self.later(p.text("Большое окно", "Bigger Window"), cx),
            skip().into_any_element(),
        ]
    }

    fn slide_row(&self, title: &'static str, kind: Slide, value: f32, label: String, cx: &mut Context<Self>) -> AnyElement {
        let title_padding = st::defaultSubsectionTitlePadding;
        let padding = st::settingsBigScalePadding;
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pr(px(padding.right))
                    .child(subsection(title))
                    .child(
                        line(st::settingsScaleLabel.style.font)
                            .mt(px(title_padding.top))
                            .text_color(color(st::windowSubTextFg))
                            .child(label),
                    ),
            )
            .child(
                div()
                    .flex()
                    .pl(px(padding.left))
                    .pr(px(padding.right))
                    .pb(px(12.))
                    .child(self.slider(kind, value, cx)),
            )
            .into_any_element()
    }

    pub(super) fn look_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let avatars = p.avatars.unwrap_or(23);
        let shape = match avatars {
            0 => p.text("Квадрат", "Square").to_owned(),
            23.. => p.text("Круг", "Circle").to_owned(),
            n => n.to_string(),
        };
        let mut result = vec![
            skip().into_any_element(),
            self.slide_row(p.text("Углы аватарок", "Avatar Corners"), Slide::Avatars, f32::from(avatars) / 23., shape, cx),
            div()
                .flex()
                .flex_shrink_0()
                .gap(px(12.))
                .px(px(22.))
                .pb(px(12.))
                .children(["Комару", "Анна Смирнова", "Новости"].map(|name| empty_userpic(name, 46.)))
                .into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Оформление", "Appearance")).into_any_element(),
            self.preference(
                "md-switches",
                p.text("Переключатели в стиле MD3", "MD3 Switch Style"),
                !p.plain_switches,
                |p| p.plain_switches = !p.plain_switches,
                cx,
            )
            .into_any_element(),
            self.preference(
                "hide-badges",
                p.text("Скрыть бейджи", "Hide Badges"),
                p.hide_badges,
                |p| p.hide_badges = !p.hide_badges,
                cx,
            )
            .into_any_element(),
            self.later(p.text("Значок приложения", "App Icon"), cx),
            self.later(p.text("Скрыть эмодзи-статусы", "Hide Premium Statuses"), cx),
            self.later(p.text("Скрыть реакции", "Hide Reactions"), cx),
            self.later(p.text("Отключить истории", "Disable Stories"), cx),
            self.later(p.text("Моноширинный шрифт", "Monospace Font"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Пункты главного меню", "Drawer Elements")).into_any_element(),
        ];
        const IDS: [&str; MENU.len()] = [
            "show-profile", "show-plugins", "show-group", "show-channel", "show-contacts", "show-calls",
            "show-saved", "show-wallet", "show-read", "show-ghost", "show-streamer",
        ];
        for (i, (_, [ru, en])) in MENU.into_iter().enumerate() {
            let bit = 1 << i;
            result.push(
                self.preference(
                    IDS[i],
                    p.text(ru, en),
                    p.hidden_menu & bit == 0,
                    move |p| p.hidden_menu ^= bit,
                    cx,
                )
                .into_any_element(),
            );
        }
        result.push(skip().into_any_element());
        result
    }

    pub(super) fn chats_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let bubbles = p.bubbles.unwrap_or(BUBBLE);
        let sample = |text: &'static str, own: bool| {
            div().flex().when(own, |s| s.justify_end()).child(
                div()
                    .px(px(13.))
                    .py(px(7.))
                    .rounded(px(f32::from(bubbles)))
                    .bg(color(if own { st::msgOutBg } else { st::msgInBg }))
                    .text_color(color(st::windowFg))
                    .child(text),
            )
        };
        vec![
            skip().into_any_element(),
            self.slide_row(
                p.text("Скругление сообщений", "Message Bubble Radius"),
                Slide::Bubbles,
                f32::from(bubbles) / 16.,
                bubbles.to_string(),
                cx,
            ),
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap(px(6.))
                .px(px(22.))
                .pb(px(12.))
                .child(sample(p.text("Как тебе такие углы?", "How do you like the corners?"), false))
                .child(sample(p.text("Нормально", "Not bad"), true))
                .into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Сообщения", "Messages")).into_any_element(),
            self.later(p.text("Значки вместо пометок", "Replace Marks with Icons"), cx),
            self.later(p.text("Пометка удалённых", "Deleted Mark"), cx),
            self.later(p.text("Пометка изменённых", "Edited Mark"), cx),
            self.later(p.text("Полупрозрачные удалённые", "Semi-transparent Deleted Messages"), cx),
            self.later(p.text("Простые цитаты и ответы", "Simple Quotes and Replies"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Стикеры и эмодзи", "Stickers and emoji")).into_any_element(),
            self.later(p.text("Только добавленные стикеры", "Show Only Added Emojis and Stickers"), cx),
            self.later(p.text("Скрыть платные стикеры", "Hide paid stickers"), cx),
            self.later(p.text("Много недавних стикеров", "Unlimited Recent Stickers"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Каналы", "Channels")).into_any_element(),
            self.later(p.text("Кнопка внизу канала", "Channel Bottom Button"), cx),
            self.later(p.text("Быстрые кнопки администратора", "Quick Admin Shortcuts"), cx),
            self.later(p.text("Без приветственного стикера", "Disable Greeting Sticker"), cx),
            self.later(p.text("Снимок сообщений", "Message Shot"), cx),
            skip().into_any_element(),
        ]
    }

    pub(super) fn playing_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        vec![
            skip().into_any_element(),
            subsection(p.text("Сейчас играет", "Now Playing")).into_any_element(),
            self.later(p.text("Сервис", "Service"), cx),
            self.later(p.text("Имя пользователя", "Username"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Показывать всем", "Show to everyone")).into_any_element(),
            self.later(p.text("Музыка профиля", "Profile music"), cx),
            self.later(p.text("Не удалять из истории", "Keep in history"), cx),
            self.later(p.text("О себе", "Bio"), cx),
            skip().into_any_element(),
        ]
    }

    pub(super) fn power_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        vec![
            skip().into_any_element(),
            subsection(p.text("Анимации", "Animations")).into_any_element(),
            self.preference(
                "animations",
                p.text("Анимация интерфейса", "Interface animations"),
                !p.no_animations,
                |p| p.no_animations = !p.no_animations,
                cx,
            )
            .into_any_element(),
            self.later(p.text("Анимация стикеров", "Sticker animations"), cx),
            self.later(p.text("Анимация эмодзи", "Emoji animations"), cx),
            self.later(p.text("Анимация реакций", "Reaction animations"), cx),
            self.later(p.text("Эффекты в чатах", "Chat effects"), cx),
            skip().into_any_element(),
            divider_text(p.text(
                "Без анимаций окно меньше нагружает компьютер.",
                "Without animations the window needs less of the computer.",
            ))
            .into_any_element(),
        ]
    }

    pub(super) fn business_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let rows = [
            ("biz-location", st::menuIconAddress, ["Адрес", "Location"]),
            ("biz-hours", st::menuIconTimer, ["Часы работы", "Opening Hours"]),
            ("biz-replies", st::menuIconReply, ["Быстрые ответы", "Quick Replies"]),
            ("biz-greeting", st::menuIconWelcomeMessage, ["Приветствия", "Greeting Messages"]),
            ("biz-away", st::menuIconWhenOnline, ["Автоответы", "Away Messages"]),
            ("biz-links", st::menuIconLinks, ["Ссылки на чат", "Links to Chat"]),
            ("biz-intro", st::menuIconChatBubble, ["Начальный экран", "Chat Intro"]),
            ("biz-bots", st::menuIconBot, ["Чат-боты", "Chatbots"]),
        ];
        let mut result = vec![skip().into_any_element()];
        for (id, icon, [ru, en]) in rows {
            result.push(self.later_icon(id, icon, p.text(ru, en), cx));
        }
        result.extend([
            skip().into_any_element(),
            divider_text(p.text(
                "Эти функции входят в Telegram Premium.",
                "These features are part of Telegram Premium.",
            ))
            .into_any_element(),
        ]);
        result
    }
}

/// Checked together with the window.
pub(super) fn check() {
    let mut p = Preferences { filter_zalgo: true, ..Default::default() };
    assert_eq!(clean("Привет", p), "Привет");
    assert_eq!(clean("a\u{301}\u{302}\u{303}\u{304}б", p), "aб");
    p.filter_zalgo = false;
    assert_eq!(clean("\u{202E}б", p), "\u{202E}б");
    assert_eq!(peer_id(-1_001_234_567_890, p).as_deref(), Some("1234567890"));
    assert_eq!(peer_id(-55, p).as_deref(), Some("55"));
    p.ids = 1;
    assert_eq!(peer_id(-55, p).as_deref(), Some("-55"));
    p.ids = 2;
    assert_eq!(peer_id(45, p), None);
    let set = compile(&[
        Filter { text: "реклама".into(), ..Default::default() },
        Filter { text: "x".into(), off: true, ..Default::default() },
    ]);
    assert!(set.find(1, "Тут РЕКЛАМА".as_bytes()) && !set.find(1, b"x"));
}

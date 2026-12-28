//! Settings that are kept on the server, by `settings/sections/settings_privacy_security.cpp`,
//! `settings_active_sessions.cpp`, `settings_folders.cpp`, `settings_information.cpp`,
//! `settings_notifications.cpp`, `settings_local_storage.cpp` and `settings_calls.cpp`.

use super::original::*;
use super::popups::{Body, Popup, check_mark};
use super::settings::*;
use super::visuals::*;
use super::*;
use gpui::AnyElement;
use komaru_desktop::telegram::account::{PRIVACY, Who};
use komaru_style as st;
use serde_json::json;
use std::rc::Rc;

const DAY: i64 = 86_400;

/// What a rule of privacy is about, in the order of `PRIVACY`.
const RULES: [[&str; 2]; 13] = [
    ["Номер телефона", "Phone number"],
    ["Время захода", "Last seen & online"],
    ["Фотографии профиля", "Profile photos"],
    ["Пересылка сообщений", "Forwarded messages"],
    ["Звонки", "Calls"],
    ["Голосовые сообщения", "Voice messages"],
    ["Дата рождения", "Date of Birth"],
    ["Подарки", "Gifts"],
    ["О себе", "Bio"],
    ["Музыка профиля", "Saved Music"],
    ["Группы и каналы", "Groups & channels"],
    ["Кто может найти меня по номеру", "Who can find me by my number"],
    ["Peer-to-peer", "Peer-to-peer"],
];

pub(super) fn rule_title(index: u8) -> [&'static str; 2] {
    RULES.get(usize::from(index)).copied().unwrap_or_default()
}

fn who_text(who: Who) -> [&'static str; 2] {
    match who {
        Who::Everyone => ["Все", "Everybody"],
        Who::Contacts => ["Мои контакты", "My contacts"],
        Who::Nobody => ["Никто", "Nobody"],
    }
}

/// Russian forms for 1, 2 and 5.
fn plural(n: i64, forms: [&str; 3]) -> String {
    let form = match (n % 10, n % 100) {
        (1, tens) if tens != 11 => forms[0],
        (2..=4, tens) if !(12..=14).contains(&tens) => forms[1],
        _ => forms[2],
    };
    format!("{n} {form}")
}

fn english(n: i64, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

fn days(n: i64, russian: bool) -> String {
    let (count, forms, one) = match n {
        n if n >= 365 && n % 365 == 0 => (n / 365, ["год", "года", "лет"], "year"),
        n if n >= 28 && n % 7 != 0 || n >= 30 => {
            ((n as f64 / 30.4).round() as i64, ["месяц", "месяца", "месяцев"], "month")
        }
        n if n >= 7 && n % 7 == 0 => (n / 7, ["неделя", "недели", "недель"], "week"),
        n => (n, ["день", "дня", "дней"], "day"),
    };
    if russian { plural(count, forms) } else { english(count, one) }
}

pub(super) fn size_text(bytes: i64, russian: bool) -> String {
    let units = if russian { ["Б", "КБ", "МБ", "ГБ"] } else { ["B", "KB", "MB", "GB"] };
    let (mut size, mut unit) = (bytes as f64, 0);
    while size >= 1024. && unit < 3 {
        size /= 1024.;
        unit += 1;
    }
    let digits = if unit == 0 || size >= 100. { 0 } else { 1 };
    format!("{size:.digits$} {}", units[unit])
}

const MONTHS: [[&str; 2]; 12] = [
    ["января", "January"],
    ["февраля", "February"],
    ["марта", "March"],
    ["апреля", "April"],
    ["мая", "May"],
    ["июня", "June"],
    ["июля", "July"],
    ["августа", "August"],
    ["сентября", "September"],
    ["октября", "October"],
    ["ноября", "November"],
    ["декабря", "December"],
];

pub(super) fn birthday_text((day, month, year): (i64, i64, i64), p: komaru_desktop::preferences::Preferences) -> String {
    let [ru, en] = MONTHS[(month - 1).clamp(0, 11) as usize];
    let year = if year == 0 { String::new() } else { format!(" {year}") };
    format!("{day} {}{year}", p.text(ru, en))
}

/// "31.12" or "31.12.2000".
fn birthday(value: &str) -> Option<(i64, i64, i64)> {
    let parts: Vec<i64> =
        value.trim().split('.').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    let (day, month, year) = match parts[..] {
        [day, month] => (day, month, 0),
        [day, month, year] if (1900..=2100).contains(&year) => (day, month, year),
        _ => return None,
    };
    let last = match month {
        2 if year == 0 || year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=last).contains(&day).then_some((day, month, year))
}

impl LiveWindow {
    /// Reads what the section shows.
    pub(super) fn load_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let part = match section {
            Section::Privacy | Section::Rule(_) => "privacy",
            Section::Devices => "devices",
            Section::Blocked => "blocked",
            Section::Websites => "websites",
            Section::Folders => "recommended",
            Section::Notifications => "scopes",
            Section::Profile => "me",
            Section::Storage => "storage",
            Section::Stars => "stars",
            Section::Premium => "features",
            Section::Calls => return self.load_device_names(cx),
            _ => return,
        };
        self.session.load_account(part);
        self.flush_requests(cx);
    }

    fn load_device_names(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |view, cx| {
            let task = cx
                .background_executor()
                .spawn(async { komaru_desktop::telegram::rtc::device_names() });
            let names = task.await;
            let _ = view.update(cx, |v, cx| {
                v.device_names = Some(names);
                cx.notify();
            });
        })
        .detach();
    }

    /// A value of the server or dots until it comes.
    fn loaded(&self, value: Option<String>) -> Right {
        Right::Text(value.unwrap_or_else(|| "…".into()).into())
    }

    fn rule_text(&self, index: usize) -> Option<String> {
        let p = self.preferences;
        let privacy = self.session.account.privacy.get(PRIVACY[index])?;
        let [ru, en] = who_text(privacy.who);
        let (never, always) = (privacy.users(false).len(), privacy.users(true).len());
        let exceptions = match (never, always) {
            (0, 0) => String::new(),
            (0, n) => format!(" (+{n})"),
            (n, 0) => format!(" (−{n})"),
            (n, m) => format!(" (−{n}, +{m})"),
        };
        Some(format!("{}{exceptions}", p.text(ru, en)))
    }

    pub(super) fn privacy_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let russian = !p.english;
        let account = &self.session.account;
        let count = |n: Option<i64>| {
            n.map(|n| if n == 0 { p.text("Нет", "None").to_owned() } else { n.to_string() })
        };
        let onoff = |on: bool| p.text(if on { "Вкл." } else { "Выкл." }, if on { "On" } else { "Off" });
        let auto = account.auto_delete.map(|seconds| {
            if seconds == 0 { onoff(false).to_owned() } else { days(seconds / DAY, russian) }
        });
        let mut result = vec![
            gap(st::settingsPrivacySkip),
            subsection(p.text("Безопасность", "Security")).into_any_element(),
            with_icon(
                "password",
                st::menuIcon2SV,
                p.text("Двухэтапная аутентификация", "Two-Step Verification"),
                self.loaded(account.password.as_ref().map(|now| onoff(now.on).to_owned())),
            )
            .on_click(cx.listener(|v, _, _, cx| v.edit_password(cx)))
            .into_any_element(),
            with_icon(
                "auto-delete",
                st::menuIconTTL,
                p.text("Автоудаление сообщений", "Auto-Delete Messages"),
                self.loaded(auto),
            )
            .on_click(cx.listener(|v, _, _, cx| v.choose_auto_delete(cx)))
            .into_any_element(),
            self.later_icon("passcode", st::menuIconLock, p.text("Код-пароль", "Local passcode"), cx),
            self.later_icon("passkeys", st::menuIconPermissions, p.text("Ключи доступа", "Passkeys"), cx),
            self.section_button_with(
                "blocked",
                st::menuIconBlock,
                p.text("Чёрный список", "Blocked users"),
                self.loaded(count(account.blocked_count)),
                Section::Blocked,
                cx,
            ),
            self.section_button_with(
                "websites",
                st::menuIconIpAddress,
                p.text("Подключённые сайты", "Connected websites"),
                self.loaded(count(account.websites.as_ref().map(|list| list.len() as i64))),
                Section::Websites,
                cx,
            ),
            self.section_button_with(
                "sessions",
                st::menuIconDevices,
                p.text("Активные сеансы", "Active sessions"),
                self.loaded(account.devices.as_ref().map(|list| list.len().to_string())),
                Section::Devices,
                cx,
            ),
            skip().into_any_element(),
            divider_text(p.text(
                "Управление сеансами на других устройствах.",
                "Manage your sessions on all your devices.",
            ))
            .into_any_element(),
            gap(st::settingsPrivacySkip),
            subsection(p.text("Конфиденциальность", "Privacy")).into_any_element(),
        ];
        const IDS: [&str; 11] = [
            "rule-phone", "rule-seen", "rule-photo", "rule-forwards", "rule-calls", "rule-voices",
            "rule-birthday", "rule-gifts", "rule-bio", "rule-music", "rule-groups",
        ];
        for (i, id) in IDS.into_iter().enumerate() {
            let [ru, en] = RULES[i];
            result.push(
                plain(id, p.text(ru, en), self.loaded(self.rule_text(i)))
                    .on_click(cx.listener(move |v, _, _, cx| v.show_section(Section::Rule(i as u8), cx)))
                    .into_any_element(),
            );
            if i == 5 {
                let who = self.session.messages_from_all().map(|all| {
                    if all { p.text("Все", "Everybody") } else { p.text("Контакты и Premium", "Contacts & Premium") }
                        .to_owned()
                });
                result.push(
                    plain("rule-messages", p.text("Сообщения", "Messages"), self.loaded(who))
                        .on_click(cx.listener(|v, _, _, cx| {
                            let p = v.preferences;
                            let options = vec![
                                p.text("Все", "Everybody").into(),
                                p.text("Мои контакты и Premium", "My contacts and Premium users").into(),
                            ];
                            let now = v.session.messages_from_all().map(|all| usize::from(!all));
                            v.choose(
                                p.text("Кто может мне писать", "Who can send me messages"),
                                options,
                                now,
                                |v, i, _| v.session.set_messages_from_all(i == 0),
                                cx,
                            );
                        }))
                        .into_any_element(),
                );
            }
        }
        result.extend([
            gap(st::settingsPrivacySecurityPadding),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Новые чаты с незнакомыми", "New chats from unknown users")).into_any_element(),
            plain(
                "auto-archive",
                p.text("Архивировать и выключать звук", "Archive and Mute"),
                Right::Toggle(self.session.archives_unknown().unwrap_or(false)),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                if let Some(on) = v.session.archives_unknown() {
                    v.session.archive_unknown(!on);
                    v.refresh(cx);
                }
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Новые чаты, группы и каналы не от контактов сразу попадут в архив без звука.",
                "Automatically archive and mute new chats, groups and channels from non-contacts.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Боты и сайты", "Bots and websites")).into_any_element(),
            plain(
                "payment",
                p.text("Удалить данные об оплате и доставке", "Clear Payment and Shipping Info"),
                Right::Nothing,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let p = v.preferences;
                v.confirm(
                    p.text(
                        "Удалить сохранённые данные об оплате и доставке?",
                        "Delete your saved payment and shipping info?",
                    ),
                    p.text("Удалить", "Clear"),
                    |v, _| v.session.clear_payment_info(),
                    cx,
                );
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Частые контакты", "Frequent contacts")).into_any_element(),
            plain(
                "top-peers",
                p.text("Показывать частые контакты", "Suggest frequent contacts"),
                Right::Toggle(!self.session.option("disable_top_chats")),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let off = v.session.option("disable_top_chats");
                v.session.set_option("disable_top_chats", !off);
                v.refresh(cx);
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Люди, которым вы часто пишете, будут вверху раздела поиска.",
                "Display people you message frequently at the top of the search section for quick access.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Удаление аккаунта", "Delete my account")).into_any_element(),
            plain(
                "account-ttl",
                p.text("Если я не захожу", "If away for..."),
                self.loaded(account.ttl_days.map(|n| days(n, russian))),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                const DAYS: [i64; 6] = [30, 91, 182, 365, 548, 730];
                let p = v.preferences;
                let options = DAYS.map(|n| days(n, !p.english).into()).to_vec();
                let now = v.session.account.ttl_days;
                let now = now.and_then(|now| DAYS.iter().position(|&n| n == now));
                v.choose(
                    p.text("Удалить аккаунт, если не заходить", "Self-destruct if inactive for"),
                    options,
                    now,
                    |v, i, _| v.session.set_account_ttl(DAYS[i]),
                    cx,
                );
            }))
            .into_any_element(),
            skip().into_any_element(),
        ]);
        result
    }

    fn choose_auto_delete(&mut self, cx: &mut Context<Self>) {
        const TIMES: [i64; 5] = [0, DAY, 7 * DAY, 31 * DAY, 365 * DAY];
        let p = self.preferences;
        let name = |seconds: i64| match seconds {
            0 => p.text("Выключено", "Off").into(),
            seconds => days(seconds / DAY, !p.english).into(),
        };
        let now = self.session.account.auto_delete;
        self.choose(
            p.text("Автоудаление в новых чатах", "Auto-delete in new chats"),
            TIMES.map(name).to_vec(),
            now.and_then(|now| TIMES.iter().position(|&time| time == now)),
            |v, i, _| v.session.set_auto_delete(TIMES[i]),
            cx,
        );
    }

    fn edit_password(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let Some(now) = self.session.account.password.clone() else {
            return;
        };
        if !now.on {
            return self.new_password(cx);
        }
        let options = vec![
            p.text("Сменить пароль", "Change password").into(),
            p.text("Отключить пароль", "Disable password").into(),
        ];
        self.choose(
            p.text("Двухэтапная аутентификация", "Two-Step Verification"),
            options,
            None,
            |v, i, cx| if i == 0 { v.new_password(cx) } else { v.remove_password(cx) },
            cx,
        );
    }

    fn password_label(&self) -> gpui::SharedString {
        let text = self.preferences.text("Текущий пароль", "Current password");
        match self.session.account.password.as_ref().map(|now| now.hint.as_str()) {
            Some(hint) if !hint.is_empty() => format!("{text} ({hint})").into(),
            _ => text.into(),
        }
    }

    fn new_password(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let on = self.session.account.password.as_ref().is_some_and(|now| now.on);
        let mut labels = vec![
            p.text("Новый пароль", "New password").into(),
            p.text("Повторите пароль", "Repeat password").into(),
        ];
        if on {
            labels.insert(0, self.password_label());
        }
        let popup = Popup {
            title: p.text("Облачный пароль", "Cloud password").into(),
            about: p
                .text(
                    "Его нужно будет вводить при входе вместе с кодом. Почта для сброса не задаётся, поэтому запомните его.",
                    "You will need it to log in, together with the code. There is no recovery email, so remember it.",
                )
                .into(),
            body: Body::Form { values: vec![String::new(); labels.len()], labels, active: 0, secret: true },
            left: None,
            ok: Some((
                p.text("Сохранить", "Save").into(),
                Rc::new(move |v, mut answer, cx| {
                    let old = if on { answer.values.remove(0) } else { String::new() };
                    let p = v.preferences;
                    let [new, again] = &answer.values[..] else {
                        return true;
                    };
                    if new.is_empty() || new != again {
                        let text = p.text("Пароли не совпадают.", "Passwords do not match.");
                        v.show_toast(text, cx);
                        return false;
                    }
                    v.session.set_password(&old, new, "");
                    true
                }),
            )),
            attention: false,
        };
        self.show_popup(popup, cx);
    }

    fn remove_password(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let popup = Popup {
            title: p.text("Отключить пароль", "Disable password").into(),
            body: Body::Form {
                labels: vec![self.password_label()],
                values: vec![String::new()],
                active: 0,
                secret: true,
            },
            ok: Some((
                p.text("Отключить", "Disable").into(),
                Rc::new(|v, answer, _| {
                    v.session.set_password(&answer.values[0], "", "");
                    true
                }),
            )),
            attention: true,
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    fn rule_options(&self, index: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const IDS: [[&str; 3]; 2] =
            [["who-all", "who-contacts", "who-nobody"], ["also-all", "also-contacts", "also-nobody"]];
        let p = self.preferences;
        let privacy = self.session.account.privacy.get(PRIVACY[index]).cloned();
        // Nobody can't be chosen for a search by a number.
        let options = if PRIVACY[index] == "AllowFindingByPhoneNumber" { 2 } else { 3 };
        let ids = IDS[usize::from(index > 10)];
        Who::ALL[..options]
            .iter()
            .zip(ids)
            .map(|(&who, id)| {
                let [ru, en] = who_text(who);
                let on = privacy.as_ref().is_some_and(|privacy| privacy.who == who);
                let privacy = privacy.clone();
                option(id, on, p.text(ru, en))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(mut privacy) = privacy.clone() {
                            privacy.who = who;
                            v.session.set_privacy(index, privacy);
                            v.refresh(cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn exceptions(&self, index: usize, allow: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let title = if allow {
            p.text("Всегда разрешать", "Always allow")
        } else {
            p.text("Никогда не разрешать", "Never allow")
        };
        let count = self
            .session
            .account
            .privacy
            .get(PRIVACY[index])
            .map(|privacy| privacy.users(allow).len());
        let count = count.map(|n| match n {
            0 => p.text("Добавить", "Add users").to_owned(),
            n => n.to_string(),
        });
        plain(if allow { "always" } else { "never" }, title, self.loaded(count))
            .on_click(cx.listener(move |v, _, _, cx| {
                let Some(privacy) = v.session.account.privacy.get(PRIVACY[index]).cloned() else {
                    return;
                };
                let users = privacy.users(allow);
                v.choose_chats(
                    title,
                    users,
                    true,
                    move |v, users, _| v.session.set_privacy(index, privacy.with_users(allow, &users)),
                    cx,
                );
            }))
            .into_any_element()
    }

    pub(super) fn rule_section(&self, index: u8, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let index = usize::from(index).min(10);
        let who = self.session.account.privacy.get(PRIVACY[index]).map(|privacy| privacy.who);
        let question = match PRIVACY[index] {
            "ShowPhoneNumber" => p.text("Кто видит мой номер", "Who can see my phone number"),
            "ShowStatus" => p.text("Кто видит, когда я захожу", "Who can see my last seen time"),
            "ShowProfilePhoto" => p.text("Кто видит мои фотографии", "Who can see my profile photos"),
            "ShowLinkInForwardedMessages" => {
                p.text("Кто может ссылаться на меня при пересылке", "Who can add a link to my account when forwarding")
            }
            "AllowCalls" => p.text("Кто может мне звонить", "Who can call me"),
            "AllowPrivateVoiceAndVideoNoteMessages" => {
                p.text("Кто может слать мне голосовые", "Who can send me voice messages")
            }
            "ShowBirthdate" => p.text("Кто видит мой день рождения", "Who can see my birthday"),
            "AutosaveGifts" => p.text("Чьи подарки сразу видны в профиле", "Whose gifts are displayed automatically"),
            "ShowBio" => p.text("Кто видит раздел «О себе»", "Who can see my bio"),
            "ShowProfileAudio" => p.text("Кто видит музыку профиля", "Who can see my saved music"),
            _ => p.text("Кто может добавлять меня", "Who can add me"),
        };
        let mut result = vec![skip().into_any_element(), subsection(question).into_any_element()];
        result.extend(self.rule_options(index, cx));
        result.push(skip().into_any_element());
        let more = match PRIVACY[index] {
            "ShowPhoneNumber" if who == Some(Who::Nobody) => Some(11),
            "AllowCalls" => Some(12),
            _ => None,
        };
        if let Some(more) = more {
            let [ru, en] = RULES[more];
            result.extend([
                divider().into_any_element(),
                skip().into_any_element(),
                subsection(p.text(ru, en)).into_any_element(),
            ]);
            result.extend(self.rule_options(more, cx));
            result.push(skip().into_any_element());
        }
        result.extend([
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Исключения", "Exceptions")).into_any_element(),
        ]);
        if who != Some(Who::Everyone) {
            result.push(self.exceptions(index, true, cx));
        }
        if who != Some(Who::Nobody) {
            result.push(self.exceptions(index, false, cx));
        }
        result.extend([
            skip().into_any_element(),
            divider_text(p.text(
                "Исключения действуют независимо от выбора выше.",
                "You can add users as exceptions that override the settings above.",
            ))
            .into_any_element(),
        ]);
        result
    }

    /// Something with two or three lines and a click.
    fn entry(&self, id: impl Into<gpui::ElementId>, title: String, lines: [String; 2]) -> gpui::Stateful<Div> {
        let padding = st::settingsButtonNoIcon.padding;
        let shown = lines.into_iter().filter(|text| !text.is_empty());
        div()
            .id(id)
            .flex()
            .flex_col()
            .flex_shrink_0()
            .pl(px(padding.left))
            .pr(px(padding.right))
            .py(px(7.))
            .cursor_pointer()
            .hover(|s| s.bg(color(st::windowBgOver)))
            .child(line(st::semiboldFont).flex().text_color(color(st::windowBoldFg)).child(elided(title)))
            .children(shown.map(|text| {
                line(st::normalFont)
                    .flex()
                    .mt(px(1.))
                    .text_color(color(st::windowSubTextFg))
                    .child(elided(text))
            }))
    }

    /// Dots until the list comes, then a text when there is nothing in it.
    fn empty_list(&self, loaded: bool, text: &'static str) -> AnyElement {
        div()
            .flex()
            .justify_center()
            .px(px(22.))
            .py(px(24.))
            .text_color(color(st::windowSubTextFg))
            .child(if loaded { text } else { self.preferences.text("Загрузка…", "Loading…") })
            .into_any_element()
    }

    pub(super) fn devices_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let list = self.session.account.devices.as_deref().unwrap_or_default();
        let now = unix_now();
        let mut result = vec![skip().into_any_element()];
        if list.is_empty() {
            result.push(self.empty_list(false, ""));
        }
        for (i, device) in list.iter().enumerate() {
            if device.current {
                result.push(subsection(p.text("Это устройство", "This device")).into_any_element());
            }
            let status = if device.current {
                p.text("в сети", "online").to_owned()
            } else {
                dialog_date(device.date, now, !p.english)
            };
            let place = if device.place.is_empty() { status } else { format!("{} · {status}", device.place) };
            let id = device.id;
            let entry = self.entry(("device", i), device.name.clone(), [device.app.clone(), place]);
            result.push(if device.current {
                entry.cursor_default().into_any_element()
            } else {
                entry
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let p = v.preferences;
                        v.confirm(
                            p.text("Завершить этот сеанс?", "Do you want to terminate this session?"),
                            p.text("Завершить", "Terminate"),
                            move |v, _| v.session.end_session(id),
                            cx,
                        );
                    }))
                    .into_any_element()
            });
            if device.current && list.len() > 1 {
                result.extend([
                    row_button(
                        "end-sessions",
                        st::settingsAttentionButtonWithIcon,
                        Some(glyph(st::menuIconBlockAttention).into_any_element()),
                        p.text("Завершить все другие сеансы", "Terminate all other sessions"),
                        Right::Nothing,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        let p = v.preferences;
                        v.confirm(
                            p.text(
                                "Завершить все сеансы, кроме этого?",
                                "Are you sure you want to terminate all other sessions?",
                            ),
                            p.text("Завершить", "Terminate"),
                            |v, _| v.session.end_other_sessions(),
                            cx,
                        );
                    }))
                    .into_any_element(),
                    skip().into_any_element(),
                    divider_text(p.text(
                        "Выйти на всех устройствах, кроме этого.",
                        "Logs out all devices except for this one.",
                    ))
                    .into_any_element(),
                    skip().into_any_element(),
                    subsection(p.text("Активные устройства", "Active Devices")).into_any_element(),
                ]);
            }
        }
        result.push(skip().into_any_element());
        result
    }

    pub(super) fn websites_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let mut result = vec![skip().into_any_element()];
        let list = self.session.account.websites.as_ref();
        if list.is_none_or(Vec::is_empty) {
            let text = p.text("Вы не входили на сайты через Telegram.", "You have no connected websites.");
            result.push(self.empty_list(list.is_some(), text));
        }
        for (i, site) in list.into_iter().flatten().enumerate() {
            let id = site.id;
            result.push(
                self.entry(("website", i), site.domain.clone(), [site.about.clone(), String::new()])
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let p = v.preferences;
                        v.confirm(
                            p.text("Отключить этот сайт?", "Disconnect this website?"),
                            p.text("Отключить", "Disconnect"),
                            move |v, _| v.session.disconnect_website(id),
                            cx,
                        );
                    }))
                    .into_any_element(),
            );
        }
        result.push(skip().into_any_element());
        result
    }

    pub(super) fn person(&self, id: i64) -> String {
        let user = self.session.users.get(&id).cloned();
        user.or_else(|| self.session.dialogs.get(&id).map(|d| d.title.clone()))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| id.to_string())
    }

    pub(super) fn blocked_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let account = &self.session.account;
        let mut result = vec![
            skip().into_any_element(),
            row_button(
                "block",
                st::settingsButtonLightNoIcon,
                None,
                p.text("Заблокировать", "Block user..."),
                Right::Nothing,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let p = v.preferences;
                let blocked = v.session.account.blocked.clone();
                v.choose_chats(
                    p.text("Чёрный список", "Blocked users"),
                    blocked.clone(),
                    true,
                    move |v, chosen, _| {
                        for &id in chosen.iter().filter(|id| !blocked.contains(id)) {
                            v.session.block(id, true);
                        }
                        for &id in blocked.iter().filter(|id| **id > 0 && !chosen.contains(id)) {
                            v.session.block(id, false);
                        }
                    },
                    cx,
                );
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Они не смогут писать вам и не увидят ваши фотографии, истории и время захода.",
                "Blocked users can't send you messages or add you to groups. They will not see your profile photos, stories, online and last seen status.",
            ))
            .into_any_element(),
            skip().into_any_element(),
        ];
        if account.blocked.is_empty() {
            let text = p.text("Чёрный список пуст.", "You haven't blocked anyone.");
            result.push(self.empty_list(account.blocked_count.is_some(), text));
        }
        for &id in &account.blocked {
            result.push(
                self.entry(("blocked", id as u64), self.person(id), Default::default())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let p = v.preferences;
                        let name = v.person(id);
                        let text = if p.english {
                            format!("Unblock {name}?")
                        } else {
                            format!("Разблокировать «{name}»?")
                        };
                        v.confirm(
                            text,
                            p.text("Разблокировать", "Unblock"),
                            move |v, _| v.session.block(id, false),
                            cx,
                        );
                    }))
                    .into_any_element(),
            );
        }
        result
    }

    pub(super) fn folders_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let account = &self.session.account;
        let mut result = vec![
            skip().into_any_element(),
            subsection(p.text("Мои папки", "My folders")).into_any_element(),
        ];
        for (i, folder) in account.folders.iter().enumerate() {
            let id = folder.id;
            result.push(
                with_icon("folder", st::menuIconShowInFolder, folder.name.clone(), Right::Nothing)
                    .id(("folder", id as usize))
                    .when(i > 0, |s| {
                        s.child(
                            div()
                                .id(("folder-up", id as usize))
                                .flex()
                                .items_center()
                                .h_full()
                                .px(px(8.))
                                .cursor_pointer()
                                .child(svg_icon("country-up"))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.session.move_folder_up(id);
                                    v.refresh(cx);
                                })),
                        )
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.open_folder(id);
                        v.show_section(Section::Folder, cx);
                        v.refresh(cx);
                    }))
                    .into_any_element(),
            );
        }
        result.extend([
            row_button(
                "new-folder",
                st::settingsButtonActive,
                Some(glyph(st::menuIconAdd).into_any_element()),
                p.text("Создать папку", "Create new folder"),
                Right::Nothing,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.session.new_folder(None);
                v.show_section(Section::Folder, cx);
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Создавайте папки для разных чатов и быстро переключайтесь между ними.",
                "Create folders for different groups of chats and quickly switch between them.",
            ))
            .into_any_element(),
        ]);
        if !account.recommended.is_empty() {
            result.extend([
                skip().into_any_element(),
                subsection(p.text("Рекомендованные папки", "Recommended folders")).into_any_element(),
            ]);
        }
        for (i, (name, about, folder)) in account.recommended.iter().enumerate() {
            let folder = folder.clone();
            result.push(
                self.entry(("recommended", i), name.clone(), [about.clone(), String::new()])
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.new_folder(Some(folder.clone()));
                        v.session.save_folder();
                        v.refresh(cx);
                    }))
                    .into_any_element(),
            );
        }
        result
    }

    fn draft(&self) -> Option<(i64, &serde_json::Value)> {
        self.session.account.draft.as_ref().map(|(id, folder)| (*id, folder))
    }

    fn folder_flag(&self, id: &'static str, icon: st::Icon, text: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let on = self.draft().is_some_and(|(_, folder)| folder[id] == true);
        with_icon(id, icon, text, Right::Nothing)
            .child(div().flex().items_center().h_full().child(check_mark(on)))
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some((_, folder)) = &mut v.session.account.draft {
                    folder[id] = json!(!on);
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    fn folder_chats(&self, key: &'static str, title: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let read = |folder: &serde_json::Value| -> Vec<i64> {
            let mut names = vec![key];
            if key == "included_chat_ids" {
                names.push("pinned_chat_ids");
            }
            names
                .iter()
                .flat_map(|name| folder[*name].as_array().into_iter().flatten())
                .filter_map(serde_json::Value::as_i64)
                .collect()
        };
        let ids = self.draft().map(|(_, folder)| read(folder)).unwrap_or_default();
        let count = if ids.is_empty() {
            self.preferences.text("Добавить", "Add").to_owned()
        } else {
            ids.len().to_string()
        };
        with_icon(key, st::menuIconChats, title, Right::Text(count.into()))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.choose_chats(
                    title,
                    ids.clone(),
                    false,
                    move |v, chosen, _| {
                        let Some((_, folder)) = &mut v.session.account.draft else {
                            return;
                        };
                        // Pinned chats stay pinned.
                        let pinned: Vec<i64> = folder["pinned_chat_ids"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(serde_json::Value::as_i64)
                            .filter(|id| (key == "included_chat_ids") == chosen.contains(id))
                            .collect();
                        let other = if key == "included_chat_ids" { "excluded_chat_ids" } else { "included_chat_ids" };
                        let left: Vec<i64> = folder[other]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(serde_json::Value::as_i64)
                            .filter(|id| !chosen.contains(id))
                            .collect();
                        let own: Vec<_> = chosen.into_iter().filter(|id| !pinned.contains(id)).collect();
                        folder["pinned_chat_ids"] = json!(pinned);
                        folder[key] = json!(own);
                        folder[other] = json!(left);
                    },
                    cx,
                );
            }))
            .into_any_element()
    }

    pub(super) fn folder_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let Some((id, folder)) = self.draft().filter(|(_, folder)| folder.is_object()) else {
            return vec![self.empty_list(false, "")];
        };
        let name = folder["name"]["text"]["text"].as_str().unwrap_or_default().to_owned();
        let shown = if name.is_empty() { p.text("Без названия", "No name").to_owned() } else { name.clone() };
        let mut result = vec![
            skip().into_any_element(),
            plain("folder-name", p.text("Название папки", "Folder name"), Right::Text(shown.into()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = v.preferences;
                    let popup = Popup {
                        title: p.text("Название папки", "Folder name").into(),
                        body: Body::Form {
                            labels: vec![p.text("До 12 символов", "Up to 12 characters").into()],
                            values: vec![name.clone()],
                            active: 0,
                            secret: false,
                        },
                        ok: Some((
                            p.text("Готово", "Done").into(),
                            Rc::new(|v, answer, _| {
                                let name: String = answer.values[0].trim().chars().take(12).collect();
                                if let Some((_, folder)) = &mut v.session.account.draft {
                                    // Custom emoji of the old name are not in the new one.
                                    folder["name"]["text"]["text"] = json!(name);
                                    folder["name"]["text"]["entities"] = json!([]);
                                }
                                true
                            }),
                        )),
                        ..Default::default()
                    };
                    v.show_popup(popup, cx);
                }))
                .into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Какие чаты в папке", "Included chats")).into_any_element(),
            self.folder_chats("included_chat_ids", p.text("Выбранные чаты", "Chosen chats"), cx),
            self.folder_flag("include_contacts", st::menuIconUserShow, p.text("Контакты", "Contacts"), cx),
            self.folder_flag("include_non_contacts", st::menuIconUserHide, p.text("Не контакты", "Non-Contacts"), cx),
            self.folder_flag("include_groups", st::menuIconGroups, p.text("Группы", "Groups"), cx),
            self.folder_flag("include_channels", st::menuIconChannel, p.text("Каналы", "Channels"), cx),
            self.folder_flag("include_bots", st::menuIconBot, p.text("Боты", "Bots"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Какие чаты исключить", "Excluded chats")).into_any_element(),
            self.folder_chats("excluded_chat_ids", p.text("Выбранные чаты", "Chosen chats"), cx),
            self.folder_flag("exclude_muted", st::menuIconMute, p.text("Без звука", "Muted"), cx),
            self.folder_flag("exclude_read", st::menuIconMarkRead, p.text("Прочитанные", "Read"), cx),
            self.folder_flag("exclude_archived", st::menuIconArchive, p.text("В архиве", "Archived"), cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            row_button(
                "folder-save",
                st::settingsButtonLightNoIcon,
                None,
                if id == 0 { p.text("Создать", "Create") } else { p.text("Сохранить", "Save") },
                Right::Nothing,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                if v.session.save_folder() {
                    v.show_section(Section::Folders, cx);
                }
                v.show_notice(cx);
                v.refresh(cx);
            }))
            .into_any_element(),
        ];
        if id != 0 {
            result.push(
                row_button(
                    "folder-delete",
                    st::settingsAttentionButton,
                    None,
                    p.text("Удалить папку", "Delete folder"),
                    Right::Nothing,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = v.preferences;
                    v.confirm(
                        p.text(
                            "Удалить папку? Сами чаты останутся.",
                            "This will remove the folder, your chats will not be deleted.",
                        ),
                        p.text("Удалить", "Remove"),
                        move |v, cx| {
                            v.session.delete_folder(id);
                            v.show_section(Section::Folders, cx);
                        },
                        cx,
                    );
                }))
                .into_any_element(),
            );
        }
        result.push(skip().into_any_element());
        result
    }

    pub(super) fn notifications_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const IDS: [[&str; 2]; 3] = [
            ["scope-private", "preview-private"],
            ["scope-groups", "preview-groups"],
            ["scope-channels", "preview-channels"],
        ];
        let p = self.preferences;
        let names = [
            (st::menuIconProfile, p.text("Личные чаты", "Private chats")),
            (st::menuIconGroups, p.text("Группы", "Groups")),
            (st::menuIconChannel, p.text("Каналы", "Channels")),
        ];
        let mut result = vec![
            skip().into_any_element(),
            subsection(p.text("Уведомления в чатах", "Notifications for chats")).into_any_element(),
        ];
        for (i, (icon, name)) in names.into_iter().enumerate() {
            let on = self.session.scope(i).is_some_and(|scope| scope.0);
            result.push(
                with_icon(IDS[i][0], icon, name, Right::Toggle(on))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.set_scope(i, !on);
                        v.refresh(cx);
                    }))
                    .into_any_element(),
            );
        }
        result.extend([
            skip().into_any_element(),
            divider_text(p.text(
                "Эти настройки общие для всех ваших устройств.",
                "These settings are the same for all your devices.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Текст сообщений в уведомлениях", "Message previews")).into_any_element(),
        ]);
        for (i, (_, name)) in names.into_iter().enumerate() {
            let on = self.session.scope(i).is_some_and(|scope| scope.1);
            result.push(
                plain(IDS[i][1], name, Right::Toggle(on))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.set_scope_preview(i, !on);
                        v.refresh(cx);
                    }))
                    .into_any_element(),
            );
        }
        let joined = !self.session.option("disable_contact_registered_notifications");
        let pinned = self.session.scope_pinned();
        result.extend([
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("События", "Events")).into_any_element(),
            plain(
                "events-joined",
                p.text("Новый контакт в Telegram", "Contact joined Telegram"),
                Right::Toggle(joined),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.session.set_option("disable_contact_registered_notifications", joined);
                v.refresh(cx);
            }))
            .into_any_element(),
            plain(
                "events-pinned",
                p.text("Закреплённые сообщения", "Pinned messages"),
                Right::Toggle(pinned),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.session.set_scope_pinned(!pinned);
                v.refresh(cx);
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Звонки", "Calls")).into_any_element(),
            self.preference(
                "ringtone",
                p.text("Звук входящих звонков", "Incoming call ringtone"),
                !p.silent_calls,
                |p| p.silent_calls = !p.silent_calls,
                cx,
            )
            .into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("На этом компьютере", "On this computer")).into_any_element(),
            self.preference(
                "desktop-notifications",
                p.text("Уведомления на рабочем столе", "Desktop notifications"),
                !p.disable_desktop_notifications,
                |p| p.disable_desktop_notifications = !p.disable_desktop_notifications,
                cx,
            ).into_any_element(),
            self.later(p.text("Мигание значка на панели задач", "Flash the taskbar icon"), cx),
            self.later(p.text("Звук уведомлений", "Allow sound"), cx),
            self.later(p.text("Счётчик на значке", "Unread count on the icon"), cx),
            skip().into_any_element(),
        ]);
        result
    }

    fn edit_profile(
        &mut self,
        title: &'static str,
        fields: Vec<(&'static str, String)>,
        save: impl Fn(&mut Self, Vec<String>, &mut Context<Self>) -> bool + 'static,
        cx: &mut Context<Self>,
    ) {
        let (labels, values) = fields.into_iter().map(|(label, value)| (label.into(), value)).unzip();
        let popup = Popup {
            title: title.into(),
            body: Body::Form { labels, values, active: 0, secret: false },
            ok: Some((
                self.preferences.text("Сохранить", "Save").into(),
                Rc::new(move |v, answer, cx| {
                    let values = answer.values.iter().map(|value| value.trim().to_owned()).collect();
                    save(v, values, cx)
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    pub(super) fn profile_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let me = &self.session.account.me;
        let name = self.session.my_name().to_owned();
        let phone = phone::format(&me.phone);
        let add = p.text("Добавить", "Add").to_owned();
        let username = if me.username.is_empty() { add.clone() } else { format!("@{}", me.username) };
        let bio = if me.bio.is_empty() { add.clone() } else { me.bio.replace('\n', " ") };
        let birth = me.birthday.map_or(add, |(day, month, year)| {
            birthday_text((day, month, year), p)
        });
        vec![
            self.settings_cover(cx).into_any_element(),
            skip().into_any_element(),
            with_icon("me-name", st::menuIconProfile, p.text("Имя", "Name"), Right::Text(name.into()))
                .on_click(cx.listener(|v, _, _, cx| {
                    let p = v.preferences;
                    let me = v.session.account.me.clone();
                    let fields = vec![
                        (p.text("Имя", "First name"), me.first),
                        (p.text("Фамилия", "Last name"), me.last),
                    ];
                    let save = |v: &mut Self, values: Vec<String>, _: &mut Context<Self>| {
                        let ready = !values[0].is_empty();
                        if ready {
                            v.session.set_name(&values[0], &values[1]);
                        }
                        ready
                    };
                    v.edit_profile(p.text("Изменить имя", "Edit your name"), fields, save, cx);
                }))
                .into_any_element(),
            with_icon("me-phone", st::menuIconPhone, p.text("Телефон", "Phone number"), Right::Text(phone.clone().into()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if !phone.is_empty() {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(phone.clone()));
                        let text = v.preferences.text("Номер скопирован.", "Phone number copied.");
                        v.show_toast(text, cx);
                    }
                }))
                .into_any_element(),
            with_icon(
                "me-username",
                st::menuIconUsername,
                p.text("Имя пользователя", "Username"),
                Right::Text(username.into()),
            )
            .on_click(cx.listener(|v, _, _, cx| v.edit_username(cx)))
            .into_any_element(),
            with_icon("me-bio", st::menuIconInfo, p.text("О себе", "Bio"), Right::Text(short(&bio).into()))
                .on_click(cx.listener(|v, _, _, cx| {
                    let p = v.preferences;
                    let me = &v.session.account.me;
                    let limit = if me.premium { 140 } else { 70 };
                    let fields = vec![(p.text("Несколько слов о себе", "Any details about you"), me.bio.clone())];
                    let save = move |v: &mut Self, values: Vec<String>, cx: &mut Context<Self>| {
                        if values[0].encode_utf16().count() > limit {
                            let text = v.preferences.text("Слишком длинный текст.", "The text is too long.");
                            v.show_toast(text, cx);
                            return false;
                        }
                        v.session.set_bio(&values[0]);
                        true
                    };
                    v.edit_profile(p.text("О себе", "Bio"), fields, save, cx);
                }))
                .into_any_element(),
            with_icon(
                "me-birthday",
                st::menuIconGiftPremium,
                p.text("Дата рождения", "Date of Birth"),
                Right::Text(birth.into()),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let p = v.preferences;
                let now = v.session.account.me.birthday.map_or(String::new(), |(day, month, year)| {
                    let year = if year == 0 { String::new() } else { format!(".{year}") };
                    format!("{day:02}.{month:02}{year}")
                });
                let fields = vec![(p.text("ДД.ММ или ДД.ММ.ГГГГ", "DD.MM or DD.MM.YYYY"), now)];
                let save = |v: &mut Self, values: Vec<String>, cx: &mut Context<Self>| {
                    let date = birthday(&values[0]);
                    if date.is_none() && !values[0].is_empty() {
                        let text = v.preferences.text("Проверьте дату.", "Check the date.");
                        v.show_toast(text, cx);
                        return false;
                    }
                    v.session.set_birthday(date);
                    true
                };
                v.edit_profile(p.text("Дата рождения", "Date of Birth"), fields, save, cx);
            }))
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "По имени пользователя вас смогут найти, не зная номера. Пустая дата рождения её скрывает.",
                "People can find you by your username without knowing your number. An empty date of birth removes it.",
            ))
            .into_any_element(),
        ]
    }

    pub(super) fn edit_username(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let now = self.session.account.me.username.clone();
        let fields = vec![(p.text("Латиница, цифры и _, от 5 символов", "a-z, 0-9 and _, from 5 characters"), now)];
        let save = |v: &mut Self, values: Vec<String>, cx: &mut Context<Self>| {
            let name = values[0].trim_start_matches('@');
            let valid = name.is_empty()
                || (name.len() >= 5
                    && name.len() <= 32
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            if valid {
                v.session.set_username(name);
            } else {
                let text = v.preferences.text(
                    "Это имя пользователя недопустимо.",
                    "This username is invalid.",
                );
                v.show_toast(text, cx);
            }
            valid
        };
        self.edit_profile(p.text("Имя пользователя", "Username"), fields, save, cx);
    }

    pub(super) fn storage_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const KINDS: [(&str, &str, [&str; 2]); 7] = [
            ("Photo", "store-photo", ["Фотографии", "Photos"]),
            ("Video", "store-video", ["Видео", "Videos"]),
            ("Document", "store-document", ["Файлы", "Files"]),
            ("Audio", "store-audio", ["Музыка", "Music"]),
            ("VoiceNote", "store-voice", ["Голосовые сообщения", "Voice messages"]),
            ("Animation", "store-gif", ["GIF", "GIFs"]),
            ("Sticker", "store-sticker", ["Стикеры", "Stickers"]),
        ];
        let p = self.preferences;
        let Some(sizes) = &self.session.account.storage else {
            return vec![self.empty_list(false, "")];
        };
        let total: i64 = sizes.iter().map(|(_, size)| size).sum();
        let clear = |id: &'static str, title: &'static str, size: i64, kind: Option<&'static str>, cx: &mut Context<Self>| {
            plain(id, title, Right::Text(size_text(size, !p.english).into()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = v.preferences;
                    v.confirm(
                        p.text(
                            "Удалить эти файлы с компьютера? В чатах они останутся, их можно скачать снова.",
                            "Delete these files from this computer? They stay in the chats and can be downloaded again.",
                        ),
                        p.text("Очистить", "Clear"),
                        move |v, _| v.session.clear_storage(kind.as_slice()),
                        cx,
                    );
                }))
                .into_any_element()
        };
        let mut result = vec![
            skip().into_any_element(),
            subsection(p.text("Файлы на этом компьютере", "Files on this computer")).into_any_element(),
            clear("store-all", p.text("Очистить всё", "Clear all"), total, None, cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
        ];
        let mut shown = 0;
        for (kind, id, [ru, en]) in KINDS {
            if let Some((_, size)) = sizes.iter().find(|(name, _)| name == kind) {
                shown += size;
                result.push(clear(id, p.text(ru, en), *size, Some(kind), cx));
            }
        }
        if total > shown {
            result.push(
                plain(
                    "store-other",
                    p.text("Остальное", "Other"),
                    Right::Text(size_text(total - shown, !p.english).into()),
                )
                .cursor_default()
                .into_any_element(),
            );
        }
        result.extend([
            skip().into_any_element(),
            divider_text(p.text(
                "Нажмите на строку, чтобы удалить файлы этого вида.",
                "Click a line to delete files of this kind.",
            ))
            .into_any_element(),
        ]);
        result
    }

    pub(super) fn calls_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let device = |id: &'static str, index: usize, cx: &mut Context<Self>| {
            let title = p.text("Устройство", "Device");
            let chosen = &self.lists.devices[index];
            let shown = if chosen.is_empty() { p.text("По умолчанию", "Default").to_owned() } else { short(chosen) };
            plain(id, title, Right::Text(shown.into()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let p = v.preferences;
                    let Some(names) = v.device_names.as_ref().map(|names| names[index].clone()) else {
                        return;
                    };
                    let chosen = &v.lists.devices[index];
                    let now = if chosen.is_empty() { Some(0) } else {
                        names.iter().position(|name| name == chosen).map(|i| i + 1)
                    };
                    let mut options = vec![p.text("По умолчанию", "Default").into()];
                    options.extend(names.iter().map(|name| name.clone().into()));
                    v.choose(
                        p.text("Выберите устройство", "Choose a device"),
                        options,
                        now,
                        move |v, i, cx| {
                            v.lists.devices[index] = match i {
                                0 => String::new(),
                                i => names[i - 1].clone(),
                            };
                            v.save_lists(cx);
                        },
                        cx,
                    );
                }))
                .into_any_element()
        };
        vec![
            skip().into_any_element(),
            subsection(p.text("Динамики и наушники", "Speakers and headphones")).into_any_element(),
            device("device-output", 1, cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Микрофон", "Microphone")).into_any_element(),
            device("device-input", 0, cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Камера", "Camera")).into_any_element(),
            device("device-camera", 2, cx),
            skip().into_any_element(),
            divider_text(p.text(
                "Выбор действует со следующего звонка. Если устройство отключено, берётся то, что по умолчанию.",
                "Used from the next call. If the device is not connected, the default one is used.",
            ))
            .into_any_element(),
        ]
    }

    pub(super) fn stars_section(&self) -> Vec<AnyElement> {
        let p = self.preferences;
        let account = &self.session.account;
        let stars = account.stars.map_or("…".to_owned(), |n| n.to_string());
        let mut result = vec![
            skip().into_any_element(),
            div()
                .flex()
                .flex_col()
                .items_center()
                .py(px(12.))
                .child(line(st::boxTitle.style.font).child(format!("★ {stars}")))
                .child(
                    line(st::normalFont)
                        .text_color(color(st::windowSubTextFg))
                        .child(p.text("ваш баланс", "your balance")),
                )
                .into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("История", "Transactions")).into_any_element(),
        ];
        let list = account.transactions.as_ref();
        if list.is_none_or(Vec::is_empty) {
            result.push(self.empty_list(list.is_some(), p.text("Операций пока нет.", "No transactions yet.")));
        }
        for (i, (count, date)) in list.into_iter().flatten().enumerate() {
            let sign = if *count > 0 { "+" } else { "" };
            result.push(
                plain("transaction", local_date(*date), Right::Text(format!("{sign}{count} ★").into()))
                    .id(("transaction", i))
                    .cursor_default()
                    .into_any_element(),
            );
        }
        result
    }

    pub(super) fn premium_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        const FEATURES: [(&str, [&str; 2]); 16] = [
            ("IncreasedLimits", ["Удвоенные лимиты", "Doubled Limits"]),
            ("IncreasedUploadFileSize", ["Файлы до 4 ГБ", "4 GB Upload Size"]),
            ("ImprovedDownloadSpeed", ["Быстрая загрузка", "Faster Download Speed"]),
            ("VoiceRecognition", ["Расшифровка голосовых", "Voice-to-Text Conversion"]),
            ("DisabledAds", ["Без рекламы", "No Ads"]),
            ("UniqueReactions", ["Бесконечные реакции", "Infinite Reactions"]),
            ("UniqueStickers", ["Премиум-стикеры", "Premium Stickers"]),
            ("CustomEmoji", ["Анимированные эмодзи", "Animated Emoji"]),
            ("AdvancedChatManagement", ["Управление чатами", "Advanced Chat Management"]),
            ("ProfileBadge", ["Значок профиля", "Profile Badge"]),
            ("EmojiStatus", ["Эмодзи-статусы", "Emoji Statuses"]),
            ("AnimatedProfilePhoto", ["Анимированные фото профиля", "Animated Profile Pictures"]),
            ("RealTimeChatTranslation", ["Перевод чатов", "Real-Time Translation"]),
            ("UpgradedStories", ["Больше возможностей в историях", "Upgraded Stories"]),
            ("SavedMessagesTags", ["Метки в «Избранном»", "Tags for Messages"]),
            ("LastSeenTimes", ["Время захода", "Last Seen Times"]),
        ];
        let p = self.preferences;
        let account = &self.session.account;
        let status = if account.me.premium {
            p.text("Подписка подключена.", "You are subscribed to Telegram Premium.")
        } else {
            p.text(
                "Больше возможностей и поддержка разработчиков Telegram.",
                "Go beyond the limits, get exclusive features and support Telegram.",
            )
        };
        let mut result = vec![
            div()
                .flex()
                .flex_col()
                .items_center()
                .px(px(22.))
                .pb(px(14.))
                .child(line(st::boxTitle.style.font).child("Telegram Premium"))
                .child(div().mt(px(6.)).text_center().text_color(color(st::windowSubTextFg)).child(status))
                .into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
        ];
        let all = account.features.is_empty();
        for (key, [ru, en]) in FEATURES {
            if all || account.features.iter().any(|feature| feature == key) {
                result.push(
                    with_icon(key, st::menuIconPremium, p.text(ru, en), Right::Nothing)
                        .cursor_default()
                        .into_any_element(),
                );
            }
        }
        if !account.me.premium {
            result.extend([
                skip().into_any_element(),
                divider().into_any_element(),
                skip().into_any_element(),
                row_button(
                    "premium-buy",
                    st::settingsButtonLightNoIcon,
                    None,
                    p.text("Подключить через @PremiumBot", "Subscribe with @PremiumBot"),
                    Right::Nothing,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.open_url("https://t.me/PremiumBot")))
                .into_any_element(),
                skip().into_any_element(),
            ]);
        }
        result
    }
}

fn svg_icon(name: &'static str) -> gpui::Svg {
    icon(name, 20., st::windowSubTextFg.rgba() >> 8)
}

/// Long values leave a place for the name of the setting.
fn short(text: &str) -> String {
    if text.chars().count() <= 24 {
        return text.to_owned();
    }
    let start: String = text.chars().take(23).collect();
    format!("{}…", start.trim_end())
}

/// Checked together with the window.
pub(super) fn check() {
    assert_eq!(days(1, true), "1 день");
    assert_eq!(days(7, true), "1 неделя");
    assert_eq!(days(30, true), "1 месяц");
    assert_eq!(days(31, true), "1 месяц");
    assert_eq!(days(182, true), "6 месяцев");
    assert_eq!(days(365, false), "1 year");
    assert_eq!(days(548, false), "18 months");
    assert_eq!(days(730, true), "2 года");
    assert_eq!(size_text(0, true), "0 Б");
    assert_eq!(size_text(1536, false), "1.5 KB");
    assert_eq!(size_text(300 << 20, true), "300 МБ");
    assert_eq!(birthday("29.02"), Some((29, 2, 0)));
    assert_eq!(birthday("31.12.2000"), Some((31, 12, 2000)));
    for wrong in ["", "30.02", "29.02.2023", "1.13", "1", "1.2.99", "a.b"] {
        assert_eq!(birthday(wrong), None, "{wrong}");
    }
    assert_eq!(plural(11, ["a", "b", "c"]), "11 c");
    assert_eq!(plural(22, ["a", "b", "c"]), "22 b");
    assert!(RULES.len() == PRIVACY.len());
}

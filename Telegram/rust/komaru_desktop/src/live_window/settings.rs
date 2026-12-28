//! The settings, by `settings/sections/settings_main.cpp` and others, in a
//! layer over the window as in `info/info_layer_widget.cpp`.

use super::original::*;
use super::visuals::*;
use super::*;
use super::popups::{menu_box, menu_item};
use gpui::{AnyElement, Rgba, img};
use komaru_desktop::preferences::Preferences;
use komaru_style as st;
use std::sync::LazyLock;

pub(super) const VERSION: &str = "1.3";

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Section {
    #[default]
    Main,
    Search,
    Profile,
    Komaru,
    Ghost,
    Filters,
    General,
    Look,
    Chats,
    Playing,
    Other,
    Notifications,
    Privacy,
    /// A rule of privacy by its place in the list.
    Rule(u8),
    Devices,
    Blocked,
    Websites,
    Chat,
    Folders,
    Folder,
    Advanced,
    Storage,
    Calls,
    Power,
    Premium,
    Stars,
    Business,
    Agents,
    /// Before signing in.
    Intro,
}

impl Section {
    pub(super) const ALL: [Section; 28] = [
        Section::Main,
        Section::Search,
        Section::Profile,
        Section::Komaru,
        Section::Ghost,
        Section::Filters,
        Section::General,
        Section::Look,
        Section::Chats,
        Section::Playing,
        Section::Other,
        Section::Notifications,
        Section::Privacy,
        Section::Rule(0),
        Section::Rule(4),
        Section::Devices,
        Section::Blocked,
        Section::Websites,
        Section::Chat,
        Section::Folders,
        Section::Advanced,
        Section::Storage,
        Section::Calls,
        Section::Power,
        Section::Premium,
        Section::Stars,
        Section::Business,
        Section::Agents,
    ];

    fn parent(self) -> Option<Section> {
        match self {
            Section::Main | Section::Intro => None,
            Section::Ghost
            | Section::Filters
            | Section::Agents
            | Section::General
            | Section::Look
            | Section::Chats
            | Section::Playing
            | Section::Other => Some(Section::Komaru),
            Section::Rule(_) | Section::Devices | Section::Blocked | Section::Websites => {
                Some(Section::Privacy)
            }
            Section::Folder => Some(Section::Folders),
            Section::Storage => Some(Section::Advanced),
            _ => Some(Section::Main),
        }
    }

    fn names(self) -> [&'static str; 2] {
        match self {
            Section::Main | Section::Intro => ["Настройки", "Settings"],
            Section::Search => ["Поиск", "Search"],
            Section::Profile => ["Изменить профиль", "Edit profile"],
            Section::Komaru => ["Настройки KomaruGram", "KomaruGram Preferences"],
            Section::Ghost => ["KomaruGram", "KomaruGram"],
            Section::Filters => ["Фильтры", "Filters"],
            Section::Agents => ["ИИ-агенты", "AI agents"],
            Section::General => ["Основные", "General"],
            Section::Look => ["Оформление", "Appearance"],
            Section::Chats => ["Чаты", "Chats"],
            Section::Playing => ["Сейчас играет", "Now Playing"],
            Section::Other => ["Другое", "Other"],
            Section::Notifications => ["Уведомления и звуки", "Notifications and Sounds"],
            Section::Privacy => ["Конфиденциальность", "Privacy and Security"],
            Section::Rule(index) => settings_account::rule_title(index),
            Section::Devices => ["Активные сеансы", "Active sessions"],
            Section::Blocked => ["Чёрный список", "Blocked users"],
            Section::Websites => ["Подключённые сайты", "Connected websites"],
            Section::Chat => ["Настройки чатов", "Chat Settings"],
            Section::Folders => ["Папки", "Folders"],
            Section::Folder => ["Папка", "Folder"],
            Section::Advanced => ["Продвинутые настройки", "Advanced"],
            Section::Storage => ["Локальное хранилище", "Local storage"],
            Section::Calls => ["Звук и камера", "Speakers and Camera"],
            Section::Power => ["Батарея и анимация", "Battery and Animations"],
            Section::Premium => ["Telegram Premium", "Telegram Premium"],
            Section::Stars => ["Мои звёзды", "My Stars"],
            Section::Business => ["Telegram для бизнеса", "Telegram Business"],
        }
    }

    fn title(self, p: Preferences) -> &'static str {
        let [ru, en] = self.names();
        p.text(ru, en)
    }
}

/// Settings that are inside of sections, for the search.
const SEARCH: [([&str; 2], Section); 41] = [
    (["Имя и фамилия", "Name"], Section::Profile),
    (["Имя пользователя", "Username"], Section::Profile),
    (["О себе", "Bio"], Section::Profile),
    (["Дата рождения", "Date of Birth"], Section::Profile),
    (["Двухэтапная аутентификация, пароль", "Two-Step Verification, password"], Section::Privacy),
    (["Автоудаление сообщений", "Auto-Delete Messages"], Section::Privacy),
    (["Удаление аккаунта", "Delete my account"], Section::Privacy),
    (["Архивировать незнакомых", "Archive and mute new chats"], Section::Privacy),
    (["Номер телефона", "Phone number"], Section::Rule(0)),
    (["Время захода", "Last seen & online"], Section::Rule(1)),
    (["Фотографии профиля", "Profile photos"], Section::Rule(2)),
    (["Пересылка сообщений", "Forwarded messages"], Section::Rule(3)),
    (["Кто может звонить", "Who can call"], Section::Rule(4)),
    (["Голосовые сообщения", "Voice messages"], Section::Rule(5)),
    (["Приглашения в группы", "Invites to groups"], Section::Rule(10)),
    (["Темы и цвет акцента", "Themes and accent color"], Section::Chat),
    (["Чёрный фон чата", "Black chat background"], Section::Chat),
    (["Отправка по Enter или Ctrl+Enter", "Send with Enter or Ctrl+Enter"], Section::Chat),
    (["Крупный текст сообщений", "Large message text"], Section::Chat),
    (["Масштаб интерфейса", "Interface scale"], Section::Main),
    (["Язык", "Language"], Section::Main),
    (["Прокси, тип соединения", "Proxy, connection type"], Section::Advanced),
    (["Превью медиа", "Media previews"], Section::Advanced),
    (["Версия", "Version"], Section::Advanced),
    (["Очистить кеш", "Clear cache"], Section::Storage),
    (["Микрофон", "Microphone"], Section::Calls),
    (["Камера", "Camera"], Section::Calls),
    (["Динамики", "Speakers"], Section::Calls),
    (["Звук входящих звонков", "Incoming call ringtone"], Section::Notifications),
    (["Режим призрака", "Ghost Mode"], Section::Ghost),
    (["Не читать сообщения", "Don't Read Messages"], Section::Ghost),
    (["Регулярные выражения", "Regular expressions"], Section::Filters),
    (["Теневой бан", "Shadow Ban"], Section::Filters),
    (["Показывать ID", "Show Peer ID"], Section::General),
    (["Секунды во времени", "Show Message Seconds"], Section::General),
    (["Залго", "Zalgo"], Section::General),
    (["Углы аватарок", "Avatar Corners"], Section::Look),
    (["Пункты главного меню", "Drawer Elements"], Section::Look),
    (["Бейджи", "Badges"], Section::Look),
    (["Скругление сообщений", "Message Bubble Radius"], Section::Chats),
    (["Калькулятор и курсы", "Calculator & rates"], Section::Other),
];

pub(super) fn skip() -> Div {
    div().flex_shrink_0().h(px(st::defaultVerticalListSkip))
}

pub(super) fn gap(size: f32) -> AnyElement {
    div().flex_shrink_0().h(px(size)).into_any_element()
}

/// Where a layer stands over the window, by `info/info_layer_widget.cpp`.
pub(super) struct Place {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    /// A narrow window is covered by it.
    pub whole: bool,
}

impl Place {
    pub fn new(window: &Window) -> Self {
        let size = window.viewport_size();
        let (width, height) = (unscaled(size.width), unscaled(size.height) - title::title_height(window));
        let whole = width < st::infoMinimalWidth + 2. * st::infoMinimalLayerMargin;
        let own = (width - 2. * st::infoMinimalLayerMargin).min(st::infoDesiredWidth);
        let top = (height / 24.).floor().clamp(st::infoLayerTopMinimal, st::infoLayerTopMaximal);
        Self { width: if whole { width } else { own }, height, top: if whole { 0. } else { top }, whole }
    }

    pub fn layer(&self, id: &'static str, fits: bool) -> gpui::Stateful<Div> {
        let radius = px(st::boxRadius);
        div()
            .id(id)
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .w(px(self.width))
            .max_h(px(self.height - self.top))
            .when(self.whole, |s| s.h_full())
            .when(!self.whole, |s| s.rounded_t(radius))
            .when(fits, |s| s.rounded_b(radius).pb(radius))
            .bg(color(st::boxBg))
            .text_size(px(real_size(st::normalFont.size)))
    }
}

/// A band between groups of settings.
pub(super) fn divider() -> Div {
    let bar = st::defaultDividerBar;
    div()
        .relative()
        .flex_shrink_0()
        .h(px(st::boxDividerHeight))
        .overflow_hidden()
        .bg(color(bar.bg))
        .child(band(bar.top).top_0())
        .child(band(bar.bottom).bottom_0())
}

/// The shadow of a divider, one image is repeated for all the width.
fn band(icon: st::Icon) -> Div {
    let width = icon_size(icon).0.max(1.);
    let count = (st::infoDesiredWidth / width).ceil() as usize;
    div().absolute().left_0().flex().children((0..count).map(|_| glyph(icon)))
}

pub(super) fn divider_text(text: impl Into<gpui::SharedString>) -> Div {
    let padding = st::defaultBoxDividerLabelPadding;
    let label = st::defaultDividerLabel.label;
    let font = label.style.font;
    div()
        .flex_shrink_0()
        .pl(px(padding.left))
        .pr(px(padding.right))
        .pt(px(padding.top))
        .pb(px(padding.bottom))
        .bg(color(st::defaultDividerBar.bg))
        .text_size(px(real_size(font.size)))
        .line_height(px(height(font)))
        .text_color(color(label.textFg))
        .child(text.into())
}

pub(super) fn subsection(text: &'static str) -> Div {
    let padding = st::defaultSubsectionTitlePadding;
    let title = st::defaultSubsectionTitle;
    div()
        .flex_shrink_0()
        .pl(px(padding.left))
        .pr(px(padding.right))
        .pt(px(padding.top))
        .pb(px(padding.bottom))
        .child(line(title.style.font).text_color(color(title.textFg)).child(text))
}

pub(super) fn radio(on: bool, active: Rgba, usual: Rgba) -> Div {
    let style = st::defaultRadio;
    let outer = style.outerSkip / 10.;
    let inner = style.skip / 10.;
    div()
        .relative()
        .flex_shrink_0()
        .size(px(style.diameter))
        .child(
            div()
                .absolute()
                .left(px(outer))
                .top(px(outer))
                .size(px(style.diameter - 2. * outer))
                .rounded_full()
                .border(px(style.thickness))
                .border_color(if on { active } else { usual }),
        )
        .when(on, |s| {
            s.child(
                div()
                    .absolute()
                    .left(px(inner))
                    .top(px(inner))
                    .size(px(style.diameter - 2. * inner))
                    .rounded_full()
                    .bg(active),
            )
        })
}

pub(super) fn option(id: &'static str, on: bool, text: &'static str) -> gpui::Stateful<Div> {
    let style = st::settingsSendType;
    let padding = st::settingsSendKeyPadding;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .pl(px(padding.left))
        .pr(px(padding.right))
        .pt(px(padding.top))
        .pb(px(padding.bottom))
        .cursor_pointer()
        .child(radio(on, color(st::defaultRadio.toggledFg), color(st::defaultRadio.untoggledFg)))
        .child(
            line(style.style.font)
                .ml(px(style.textPosition.x))
                .mt(px(style.textPosition.y))
                .text_color(color(style.textFg))
                .child(text),
        )
}

/// What is at the right of a button.
pub(super) enum Right {
    Nothing,
    Text(gpui::SharedString),
    Toggle(bool),
}

pub(super) fn row_button(
    id: &'static str,
    style: st::SettingsButton,
    icon: Option<AnyElement>,
    text: impl Into<gpui::SharedString>,
    right: Right,
) -> gpui::Stateful<Div> {
    let full = style.padding.top + style.height + style.padding.bottom;
    let right_skip = match right {
        Right::Nothing => style.padding.right,
        Right::Text(_) => st::settingsButtonRightSkip,
        Right::Toggle(_) => style.toggleSkip,
    };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_shrink_0()
        .h(px(full))
        .pl(px(style.padding.left))
        .pr(px(right_skip))
        .cursor_pointer()
        .text_color(color(style.textFg))
        .hover(|s| s.bg(color(style.textBgOver)))
        .child(widgets::ripple(("row", id), 0., style.ripple.color))
        .children(icon.map(|icon| {
            div()
                .absolute()
                .left(px(style.iconLeft))
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(icon)
        }))
        .child(
            line(style.style.font)
                .flex()
                .flex_1()
                .min_w_0()
                .mt(px(style.padding.top))
                .child(elided(text)),
        )
        .map(|s| match right {
            Right::Nothing => s,
            Right::Text(text) => s.child(
                line(style.rightLabel.style.font)
                    .flex_shrink_0()
                    .ml(px(style.padding.right))
                    .mt(px(style.padding.top))
                    .text_color(color(style.rightLabel.textFg))
                    .child(text),
            ),
            Right::Toggle(on) => s.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .h_full()
                    .items_center()
                    .ml(px(style.toggleSkip))
                    .child(main_menu::toggle(on, style.toggle)),
            ),
        })
}

pub(super) fn with_icon(
    id: &'static str,
    icon: st::Icon,
    text: impl Into<gpui::SharedString>,
    right: Right,
) -> gpui::Stateful<Div> {
    row_button(id, st::settingsButton, Some(glyph(icon).into_any_element()), text, right)
}

pub(super) fn plain(
    id: &'static str,
    text: impl Into<gpui::SharedString>,
    right: Right,
) -> gpui::Stateful<Div> {
    row_button(id, st::settingsButtonNoIcon, None, text, right)
}

/// The star of Premium or of Telegram Stars with its gradient.
fn star(colors: &[(f32, st::Color)]) -> AnyElement {
    const STAR: &str = include_str!("../../../../Resources/icons/settings/star.svg");
    let stops = colors.iter().map(|(place, color)| {
        // The window shows red as blue in such images.
        let [red, green, blue, _] = color.rgba().to_be_bytes();
        format!("<stop offset='{place}' stop-color='#{blue:02x}{green:02x}{red:02x}'/>")
    });
    let gradient = format!(
        "<linearGradient id='Gradient2' x1='0' x2='1' y1='1' y2='0'>{}</linearGradient>",
        stops.collect::<String>()
    );
    let source =
        STAR.replace("gradientPlaceholder", &gradient).replace("#fff", "url(#Gradient2)");
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, source.into_bytes());
    let size = ascent(st::settingsButtonNoIcon.style.font);
    div()
        .w(px(icon_size(st::menuIconShop).0))
        .flex()
        .justify_center()
        .child(img(Arc::new(image)).size(px(size)))
        .into_any_element()
}

/// The usual icon and the one for December.
static LOGO: LazyLock<Arc<gpui::Image>> = LazyLock::new(|| {
    let today = day(unix_now());
    let bytes: &[u8] = if today.contains(".12.") || today.starts_with("01.01.") {
        include_bytes!("../../../../Resources/art/ayu/extera2/app.png")
    } else {
        include_bytes!("../../../../Resources/art/ayu/default/app.png")
    };
    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.to_vec()))
});

impl LiveWindow {
    pub(super) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.menu = false;
        self.settings = true;
        self.confirm_logout = false;
        let ready = self.session.stage == Stage::Ready;
        self.show_section(if ready { Section::Main } else { Section::Intro }, cx);
    }

    pub(super) fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.popup = None;
        self.close_field();
        self.section = section;
        self.section_field();
        self.load_section(section, cx);
        self.settings_menu = false;
        self.settings_scroll.set_offset(Default::default());
        if section == Section::Advanced {
            self.sample_memory(cx);
        }
        cx.notify();
    }

    /// The search has its own field.
    pub(super) fn section_field(&mut self) {
        if self.settings && self.section == Section::Search {
            let hint = self.preferences.text("Поиск", "Search");
            self.open_field(hint, "", false);
        }
    }

    /// A message from the last change, if there is any.
    pub(super) fn show_notice(&mut self, cx: &mut Context<Self>) {
        if let Some([ru, en]) = self.session.account.notice.take() {
            self.show_toast(self.preferences.text(ru, en), cx);
        }
    }

    pub(super) fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.popup = None;
        self.close_field();
        self.session.account.draft = None;
        self.settings = false;
        self.settings_menu = false;
        self.confirm_logout = false;
        cx.notify();
    }

    pub(super) fn settings_back(&mut self, cx: &mut Context<Self>) {
        if self.layer_back(cx) {
        } else if self.settings_menu {
            self.settings_menu = false;
            cx.notify();
        } else if let Some(parent) = self.section.parent() {
            self.show_section(parent, cx);
        } else {
            self.close_settings(cx);
        }
    }

    fn change_preferences(&mut self, next: Preferences, cx: &mut Context<Self>) {
        if self.connection.is_some() && next.save().is_err() {
            self.show_toast(
                self.preferences.text("Не удалось сохранить настройки", "Could not save settings"),
                cx,
            );
            return;
        }
        let resized = self.preferences.large_text != next.large_text
            || self.preferences.disable_previews != next.disable_previews;
        if resized {
            let top = self.messages.logical_scroll_top();
            self.messages.reset(self.visible.len());
            if self.away_from_bottom {
                self.messages.scroll_to(top);
            }
        }
        if next.disable_desktop_notifications || next.streamer {
            self.clear_notifications(cx);
        }
        self.preferences = next;
        self.badges.hidden = next.hide_badges;
        apply_theme(next);
        self.calculate(false, cx);
        self.sync_ringtone();
        self.refresh(cx);
    }

    /// An option of something that the window does not have yet.
    pub(super) fn later(&self, text: &'static str, cx: &mut Context<Self>) -> AnyElement {
        row_button(text, st::settingsOptionDisabled, None, text, Right::Toggle(false))
            .opacity(st::defaultCheckbox.disabledOpacity as f32)
            .on_click(cx.listener(|v, _, _, cx| {
                let text = v.preferences.text(
                    "Заработает, когда сама функция появится в этой версии",
                    "Will work when this version gets the feature itself",
                );
                v.show_toast(text, cx);
            }))
            .into_any_element()
    }

    pub(super) fn later_icon(
        &self,
        id: &'static str,
        icon: st::Icon,
        text: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon = Some(glyph(icon).into_any_element());
        row_button(id, st::settingsButtonDisabledWithIcon, icon, text, Right::Nothing)
            .opacity(st::defaultCheckbox.disabledOpacity as f32)
            .on_click(cx.listener(|v, _, _, cx| v.missing(cx)))
            .into_any_element()
    }

    pub(super) fn section_button_with(
        &self,
        id: &'static str,
        icon: st::Icon,
        text: &'static str,
        right: Right,
        section: Section,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        with_icon(id, icon, text, right)
            .on_click(cx.listener(move |v, _, _, cx| v.show_section(section, cx)))
            .into_any_element()
    }

    pub(super) fn preference(
        &self,
        id: &'static str,
        text: &'static str,
        on: bool,
        change: impl Fn(&mut Preferences) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        plain(id, text, Right::Toggle(on)).on_click(cx.listener(move |v, _, _, cx| {
            let mut next = v.preferences;
            change(&mut next);
            v.change_preferences(next, cx);
        }))
    }

    fn settings_top_bar(&self, cx: &mut Context<Self>) -> Div {
        let bar = st::infoLayerTopBar;
        let title = bar.title;
        let back = self.section.parent().is_some();
        div()
            .relative()
            .flex()
            .flex_shrink_0()
            .h(px(bar.height))
            .when(back, |s| {
                s.child(
                    icon_button("settings-back", bar.back)
                        .on_click(cx.listener(|v, _, _, cx| v.settings_back(cx))),
                )
            })
            .child(
                line(title.style.font)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .when(!back, |s| s.ml(px(bar.titlePosition.x)))
                    .mt(px(bar.titlePosition.y))
                    .text_color(color(title.textFg))
                    .child(elided(match self.section {
                        // As in the original, its logo is instead of a title.
                        Section::Komaru => "",
                        section => section.title(self.preferences),
                    })),
            )
            .when(self.section == Section::Main, |s| {
                s.child(
                    icon_button("settings-search", st::infoLayerTopBarSearch)
                        .on_click(cx.listener(|v, _, _, cx| v.show_section(Section::Search, cx))),
                )
                .child(icon_button("settings-menu", st::infoLayerTopBarMenu).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.settings_menu = !v.settings_menu;
                        v.confirm_logout = false;
                        cx.notify();
                    }),
                ))
            })
            .child(
                icon_button("settings-close", st::infoLayerTopBarClose)
                    .on_click(cx.listener(|v, _, _, cx| v.close_settings(cx))),
            )
    }

    fn settings_popup(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let place = st::infoLayerTopBarMenuPosition;
        let logout = if self.confirm_logout {
            p.text("Точно выйти?", "Log out for sure?")
        } else {
            p.text("Выйти", "Log out")
        };
        let menu = menu_box("settings-popup")
            .child(
                menu_item("settings-account", st::menuIconAddAccount, self.switch_label(), false)
                    .on_click(cx.listener(|v, _, window, cx| v.switch_profile(window, cx))),
            )
            .child(
                menu_item("settings-info", st::menuIconEdit, p.text("Изменить профиль", "Edit profile"), false)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.show_section(Section::Profile, cx);
                    })),
            )
            .child(
                menu_item("settings-logout", st::menuIconLeaveAttention, logout, true)
                .on_click(cx.listener(|v, _, _, cx| {
                    if v.confirm_logout {
                        v.session.logout();
                    }
                    v.confirm_logout = !v.confirm_logout;
                    v.refresh(cx);
                })),
            );
        widgets::opening("settings-popup", (true, false), menu).absolute().right(px(place.x)).top(px(place.y))
    }

    pub(super) fn settings_cover(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let cover = st::infoProfileCover;
        let photo = cover.photo.photoSize;
        let full = st::settingsPhotoTop + cover.photo.size.height + st::settingsPhotoBottom;
        let name = self.session.my_name();
        let me = self.session.my_chat().and_then(|id| self.session.dialogs.get(&id));
        let userpic = match me {
            Some(chat) if chat.photo.is_some() => avatar(0, chat, photo),
            _ => empty_userpic(name, photo),
        };
        let username = self.session.my_username().map(str::to_owned);
        let shown = match &username {
            Some(username) => format!("@{username}"),
            None => p.text("Добавить имя пользователя", "Add username").to_owned(),
        };
        let qr = st::infoProfileLabeledButtonQr;
        let qr_right = cover.rightSkip - st::infoProfileLabeledButtonQrInset;
        div()
            .relative()
            .flex_shrink_0()
            .h(px(full))
            .child(
                div()
                    .id("settings-userpic")
                    .absolute()
                    .left(px(st::settingsPhotoLeft))
                    .top(px(st::settingsPhotoTop))
                    .cursor_pointer()
                    .child(userpic)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.close_settings(cx);
                        v.open_my_profile(cx);
                    })),
            )
            .child(
                line(cover.name.style.font)
                    .absolute()
                    .left(px(st::settingsNameLeft))
                    .right(px(cover.rightSkip + qr.width + cover.rightSkip))
                    .top(px(st::settingsNameTop))
                    .flex()
                    .text_color(color(cover.name.textFg))
                    .child(self.badges.name("settings-name", name, Some(self.session.my_user()))),
            )
            .child(
                line(st::defaultFlatLabel.style.font)
                    .id("settings-id")
                    .absolute()
                    .left(px(st::settingsPhoneLeft))
                    .top(px(st::settingsPhoneTop))
                    .text_color(color(st::defaultFlatLabel.textFg))
                    .children(settings_komaru::peer_id(self.session.my_user(), p))
                    .on_click(cx.listener(|v, _, _, cx| {
                        let id = v.session.my_user().to_string();
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(id));
                        let text = v.preferences.text("ID скопирован.", "ID copied.");
                        v.show_toast(text, cx);
                    })),
            )
            .child(
                line(st::infoProfileMegagroupCover.status.style.font)
                    .id("settings-username")
                    .absolute()
                    .left(px(st::settingsUsernameLeft))
                    .top(px(st::settingsUsernameTop))
                    .cursor_pointer()
                    .text_color(color(st::windowActiveTextFg))
                    .child(shown)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let Some(username) = &username else {
                            return v.edit_username(cx);
                        };
                        let link = format!("https://t.me/{username}");
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
                        let text = v
                            .preferences
                            .text("Ссылка скопирована в буфер обмена.", "Link copied to clipboard.");
                        v.show_toast(text, cx);
                    })),
            )
            .child(
                div()
                    .absolute()
                    .right(px(qr_right))
                    .top(px(((full - qr.height) / 2.).floor()))
                    .child(
                        icon_button("settings-qr", qr)
                            .on_click(cx.listener(|v, _, _, cx| v.show_my_code(cx))),
                    ),
            )
    }

    pub(super) fn show_my_code(&mut self, cx: &mut Context<Self>) {
        match self.session.my_username().map(str::to_owned) {
            Some(username) => self.show_code(&username, cx),
            None => self.edit_username(cx),
        }
    }

    pub(super) fn show_code(&mut self, username: &str, cx: &mut Context<Self>) {
        let link = format!("https://t.me/{username}");
        let popup = popups::Popup {
            title: self.preferences.text("QR-код", "QR Code").into(),
            body: popups::Body::Code(link),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    fn main_section(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let stars = [(0., st::creditsBg1), (1., st::creditsBg2)];
        let premium =
            [(0., st::premiumButtonBg1), (0.6, st::premiumButtonBg2), (1., st::premiumButtonBg3)];
        let buttons = [
            ("komaru", st::menuIconPremium, Section::Komaru),
            ("notifications", st::menuIconNotifications, Section::Notifications),
            ("privacy", st::menuIconLock, Section::Privacy),
            ("chat", st::menuIconChatBubble, Section::Chat),
            ("folders", st::menuIconShowInFolder, Section::Folders),
            ("advanced", st::menuIconManage, Section::Advanced),
            ("devices", st::menuIconUnmute, Section::Calls),
            ("power", st::menuIconPowerUsage, Section::Power),
        ];
        let open = |section: Section| {
            move |v: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                v.show_section(section, cx)
            }
        };
        let mut result = vec![self.settings_cover(cx).into_any_element(), skip().into_any_element()];
        for (id, icon, section) in buttons {
            result.push(self.section_button_with(id, icon, section.title(p), Right::Nothing, section, cx));
            if id == "komaru" {
                result.push(
                    with_icon(
                        "account",
                        st::menuIconProfile,
                        p.text("Мой аккаунт", "My Account"),
                        Right::Nothing,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.close_settings(cx);
                        v.open_my_profile(cx);
                    }))
                    .into_any_element(),
                );
            }
        }
        let balance = self.session.account.stars.filter(|stars| *stars != 0);
        result.extend([
            self.language_row(cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            self.scale_row(cx),
            self.scale_slider(window, cx).into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            row_button("premium", st::settingsButton, Some(star(&premium)), "Telegram Premium", Right::Nothing)
                .on_click(cx.listener(open(Section::Premium)))
                .into_any_element(),
            row_button(
                "stars",
                st::settingsButton,
                Some(star(&stars)),
                Section::Stars.title(p),
                balance.map_or(Right::Nothing, |stars| Right::Text(stars.to_string().into())),
            )
            .on_click(cx.listener(open(Section::Stars)))
            .into_any_element(),
            with_icon("business", st::menuIconShop, Section::Business.title(p), Right::Nothing)
                .on_click(cx.listener(open(Section::Business)))
                .into_any_element(),
            self.later_icon(
                "gift",
                st::menuIconGiftPremium,
                p.text("Подарить Premium", "Premium Gifting"),
                cx,
            ),
            skip().into_any_element(),
        ]);
        result
    }

    fn language_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        with_icon(
            "language",
            st::menuIconTranslate,
            p.text("Язык", "Language"),
            Right::Text(if p.english { "English" } else { "Русский" }.into()),
        )
        .on_click(cx.listener(|v, _, _, cx| {
            let p = v.preferences;
            v.choose(
                p.text("Язык", "Language"),
                vec!["Русский".into(), "English".into()],
                Some(usize::from(p.english)),
                |v, i, cx| v.change_preferences(Preferences { english: i == 1, ..v.preferences }, cx),
                cx,
            );
        }))
        .into_any_element()
    }

    fn scale_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        with_icon(
            "scale",
            st::menuIconShowInChat,
            p.text("Масштаб по умолчанию", "Default interface scale"),
            Right::Toggle(p.scale == 0),
        )
        .on_click(cx.listener(|v, _, _, cx| {
            let scale = if v.preferences.scale == 0 { 100 } else { 0 };
            v.set_ui_scale(scale, cx);
        }))
        .into_any_element()
    }

    fn connection_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let connection = match self.session.connection {
            "В сети" => p.text("подключено", "connected"),
            "Синхронизация…" => p.text("синхронизация…", "updating…"),
            "Нет сети" => p.text("нет сети", "no network"),
            _ => p.text("подключение…", "connecting…"),
        };
        with_icon(
            "connection",
            st::menuIconNetwork,
            p.text("Тип соединения", "Connection type"),
            Right::Text(connection.into()),
        )
        .on_click(cx.listener(|v, _, window, cx| {
            v.focus.focus(window);
            v.open_proxies(cx);
        }))
        .into_any_element()
    }

    /// By `settings/settings_intro.cpp`.
    fn intro_section(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        vec![
            divider().into_any_element(),
            skip().into_any_element(),
            self.language_row(cx),
            self.connection_row(cx),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            self.scale_row(cx),
            self.scale_slider(window, cx).into_any_element(),
            self.theme_options(cx).into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            plain("faq", p.text("Вопросы о Telegram", "Telegram FAQ"), Right::Nothing)
                .on_click(|_, _, cx| cx.open_url("https://telegram.org/faq"))
                .into_any_element(),
            skip().into_any_element(),
        ]
    }

    fn scale_slider(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let padding = st::settingsScalePadding;
        let text = st::settingsScaleLabel;
        let (min, max) = popups::scales();
        let own = match self.preferences.scale {
            0 => 100.,
            scale => f32::from(scale),
        };
        let shown = match self.slides.moving {
            Some((popups::Slide::Scale, value)) => ((min + value * (max - min)) / 5.).round() * 5.,
            _ => own,
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .pl(px(padding.left))
            .pr(px(padding.right))
            .pt(px(padding.top))
            .pb(px(padding.bottom))
            .child(self.slider(popups::Slide::Scale, (own - min) / (max - min), cx))
            .child(
                line(text.style.font)
                    .min_w(px(42.))
                    .flex()
                    .justify_end()
                    .text_color(color(text.textFg))
                    .child(format!("{}%", (shown * window.scale_factor()).round())),
            )
    }

    fn search_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let query = self.editor.value.trim().to_lowercase();
        let sections = Section::ALL
            .into_iter()
            .filter(|section| !matches!(section, Section::Main | Section::Search | Section::Rule(_)))
            .map(|section| (section.names(), section));
        let found: Vec<_> = sections
            .chain(SEARCH)
            .filter(|(names, _)| names.iter().any(|name| name.to_lowercase().contains(&query)))
            .collect();
        let mut result = vec![
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(px(st::infoLayerMediaSearch.height))
                .px(px(22.))
                .border_b(px(1.))
                .border_color(color(st::shadowFg))
                .child(self.input(cx))
                .into_any_element(),
            skip().into_any_element(),
        ];
        if found.is_empty() {
            result.push(
                div()
                    .flex()
                    .justify_center()
                    .py(px(24.))
                    .text_color(color(st::windowSubTextFg))
                    .child(p.text("Ничего не найдено", "No results"))
                    .into_any_element(),
            );
        }
        for (i, ([ru, en], section)) in found.into_iter().enumerate() {
            let place = section.title(p);
            let name = p.text(ru, en);
            let right = if place == name { Right::Nothing } else { Right::Text(place.into()) };
            result.push(
                plain("found", name, right)
                    .id(("found", i))
                    .on_click(cx.listener(move |v, _, _, cx| v.show_section(section, cx)))
                    .into_any_element(),
            );
        }
        result
    }

    fn komaru_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let size = st::settingsCloudPasswordIconSize;
        let link = |id: &'static str,
                    icon: st::Icon,
                    text: &'static str,
                    label: &'static str,
                    url: &'static str| {
            with_icon(id, icon, text, Right::Text(label.into()))
                .on_click(move |_, _, cx| cx.open_url(url))
        };
        let categories = [
            ("ghost", st::menuIconGroupReactions, Section::Ghost),
            ("filters", st::menuIconTagFilter, Section::Filters),
            ("general", st::menuIconShowAll, Section::General),
            ("appearance", st::menuIconPalette, Section::Look),
            ("chats", st::menuIconChatBubble, Section::Chats),
            ("playing", st::ayuNowPlayingIcon, Section::Playing),
            ("agents", st::menuIconBot, Section::Agents),
            ("other", st::menuIconFave, Section::Other),
        ];
        let centered = || div().flex().flex_shrink_0().justify_center();
        let mut result = vec![
            centered().child(img(LOGO.clone()).size(px(size))).into_any_element(),
            skip().into_any_element(),
            centered()
                .child(
                    line(st::boxTitle.style.font)
                        .text_color(color(st::boxTitle.textFg))
                        .child(format!("KomaruGram Desktop v{VERSION}")),
                )
                .into_any_element(),
            skip().into_any_element(),
            centered()
                .child(
                    line(st::boxLabel.style.font)
                        .text_color(color(st::boxLabel.textFg))
                        .child("Вы ждали мы навайбкодили"),
                )
                .into_any_element(),
        ];
        result.extend((0..4).map(|_| skip().into_any_element()));
        result.extend([
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Категории", "Categories")).into_any_element(),
        ]);
        for (id, icon, section) in categories {
            result.push(self.section_button_with(id, icon, section.title(p), Right::Nothing, section, cx));
        }
        result.extend([
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Ссылки", "Links")).into_any_element(),
            link(
                "link-channel",
                st::menuIconChannel,
                p.text("Канал", "Channel"),
                "@komarugraminfo",
                "https://t.me/komarugraminfo",
            )
            .into_any_element(),
            link(
                "link-chat",
                st::menuIconChats,
                p.text("Чаты", "Chats"),
                "@komarugram",
                "https://t.me/komarugram",
            )
            .into_any_element(),
            link(
                "link-github",
                st::menuIconIpAddress,
                "GitHub",
                "svatoshgpt/komarugram",
                "https://github.com/svatoshgpt/komarugram",
            )
            .into_any_element(),
            skip().into_any_element(),
        ]);
        result
    }

    fn other_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let currency = if p.usd_currency { "USD ($)" } else { "RUB (₽)" };
        vec![
            skip().into_any_element(),
            self.preference(
                "calculator",
                p.text("Калькулятор и курсы в поле ввода", "Inline calculator & rates"),
                !p.disable_calculator,
                |p| p.disable_calculator = !p.disable_calculator,
                cx,
            )
            .into_any_element(),
            plain(
                "currency",
                p.text("Валюта калькулятора", "Calculator currency"),
                Right::Text(currency.into()),
            )
            .on_click(cx.listener(|v, _, _, cx| {
                let p = v.preferences;
                v.choose(
                    p.text("Валюта калькулятора", "Calculator currency"),
                    vec!["RUB (₽)".into(), "USD ($)".into()],
                    Some(usize::from(p.usd_currency)),
                    |v, i, cx| v.change_preferences(Preferences { usd_currency: i == 1, ..v.preferences }, cx),
                    cx,
                );
            }))
            .into_any_element(),
            skip().into_any_element(),
        ]
    }

    fn chat_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let send = |id: &'static str, ctrl: bool, text: &'static str, cx: &mut Context<Self>| {
            option(id, p.ctrl_enter == ctrl, text)
                .on_click(cx.listener(move |v, _, _, cx| {
                    let next = Preferences { ctrl_enter: ctrl, ..v.preferences };
                    v.change_preferences(next, cx);
                }))
                .into_any_element()
        };
        vec![
            gap(st::settingsPrivacySkip),
            subsection(p.text("Темы", "Themes")).into_any_element(),
            gap(st::settingsThemesTopSkip),
            self.theme_options(cx).into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Фон чата", "Chat background")).into_any_element(),
            self.preference(
                "background",
                p.text("Чёрный фон чата", "Black chat background"),
                p.dark_background,
                |p| p.dark_background = !p.dark_background,
                cx,
            )
            .into_any_element(),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Сообщения", "Messages")).into_any_element(),
            gap(2. * st::settingsSendTypeSkip),
            send("send-enter", false, p.text("Отправлять по Enter", "Send with Enter"), cx),
            send("send-ctrl", true, p.text("Отправлять по Ctrl+Enter", "Send with Ctrl+Enter"), cx),
            gap(st::settingsCheckboxesSkip),
            self.preference(
                "large-text",
                p.text("Крупный текст сообщений", "Large message text"),
                p.large_text,
                |p| p.large_text = !p.large_text,
                cx,
            )
            .into_any_element(),
            skip().into_any_element(),
        ]
    }

    fn advanced_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let build = komaru_desktop::update::current_build()
            .map(|n| format!("Windows x64 · {} {n}", p.text("сборка", "build")))
            .unwrap_or_else(|| p.text("Автообновления выключены", "Automatic updates are off").into());
        vec![
            skip().into_any_element(),
            subsection(p.text("Данные и память", "Data and storage")).into_any_element(),
            self.connection_row(cx),
            self.section_button_with(
                "storage",
                st::menuIconStorage,
                p.text("Управление локальным хранилищем", "Manage local storage"),
                Right::Nothing,
                Section::Storage,
                cx,
            ),
            skip().into_any_element(),
            divider().into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Автозагрузка медиа", "Automatic media download")).into_any_element(),
            self.preference(
                "previews",
                p.text("Превью медиа в чатах", "Media previews in chats"),
                !p.disable_previews,
                |p| p.disable_previews = !p.disable_previews,
                cx,
            )
            .into_any_element(),
            skip().into_any_element(),
            divider_text(p.text(
                "Фото и видео загружаются целиком только по нажатию.",
                "Click a photo or video to download it in full.",
            ))
            .into_any_element(),
            skip().into_any_element(),
            subsection(p.text("Версия и обновления", "Version and updates")).into_any_element(),
            div()
                .flex_shrink_0()
                .pl(px(st::settingsUpdateStatePosition.x))
                .pb(px(st::settingsUpdateToggle.padding.bottom))
                .child(
                    line(st::settingsUpdateToggle.style.font)
                        .text_color(color(st::settingsUpdateToggle.textFg))
                        .child(format!("KomaruGram {VERSION}")),
                )
                .child(
                    line(st::settingsUpdateState.style.font)
                        .text_color(color(st::settingsUpdateState.textFg))
                        .child(build),
                )
                .into_any_element(),
            divider_text(self.viewer.usage(p.english)).into_any_element(),
        ]
    }

    /// The settings over a faded window.
    pub(super) fn settings_layer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.settings {
            return None;
        }
        let place = Place::new(window);
        let fits = !place.whole && self.settings_scroll.max_offset().height <= px(0.);
        let rows = match self.section {
            Section::Main => self.main_section(window, cx),
            Section::Intro => self.intro_section(window, cx),
            Section::Search => self.search_section(cx),
            Section::Profile => self.profile_section(cx),
            Section::Komaru => self.komaru_section(cx),
            Section::Ghost => self.ghost_section(cx),
            Section::Filters => self.filters_section(cx),
            Section::Agents => self.agents_section(cx),
            Section::General => self.general_section(cx),
            Section::Look => self.look_section(cx),
            Section::Chats => self.chats_section(cx),
            Section::Playing => self.playing_section(cx),
            Section::Privacy => self.privacy_section(cx),
            Section::Rule(index) => self.rule_section(index, cx),
            Section::Devices => self.devices_section(cx),
            Section::Blocked => self.blocked_section(cx),
            Section::Websites => self.websites_section(cx),
            Section::Folders => self.folders_section(cx),
            Section::Folder => self.folder_section(cx),
            Section::Storage => self.storage_section(cx),
            Section::Calls => self.calls_section(cx),
            Section::Power => self.power_section(cx),
            Section::Premium => self.premium_section(cx),
            Section::Stars => self.stars_section(),
            Section::Business => self.business_section(cx),
            Section::Other => self.other_section(cx),
            Section::Notifications => self.notifications_section(cx),
            Section::Chat => self.chat_section(cx),
            Section::Advanced => self.advanced_section(cx),
        };
        let layer = place
            .layer("settings-layer", fits)
            .child(self.settings_top_bar(cx))
            .child(
                div()
                    .id("settings-content")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_scroll)
                    .children(rows),
            )
            .child(scrollbar::scrollbar(
                "settings",
                st::boxScroll,
                scrollbar::Scrolled::Handle(self.settings_scroll.clone()),
                0.,
            ))
            .when(self.settings_menu, |s| {
                s.child(
                    div()
                        .id("settings-popup-fade")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.settings_menu = false;
                            cx.notify();
                        })),
                )
                .child(self.settings_popup(cx))
            });
        Some(
            div().absolute().inset_0().child(
                div()
                    .id("settings-fade")
                    .occlude()
                    .track_focus(&self.settings_focus)
                    .size_full()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(place.top))
                    .bg(color(st::layerBg))
                    .on_click(cx.listener(|v, _, _, cx| v.close_settings(cx)))
                    .on_key_down(cx.listener(|v, event: &gpui::KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            v.settings_back(cx);
                        }
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .id("settings-place")
                            .occlude()
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(layer),
                    )
                    .opacity(widgets::shown("settings-show", st::boxDuration, widgets::circ)),
            )
            .when(!self.proxies.open, |s| s.children(self.popup_layer(place.height, cx))),
        )
    }
}

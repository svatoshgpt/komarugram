//! The main menu, by `window/window_main_menu.cpp`.

use super::original::*;
use super::visuals::*;
use super::*;
use gpui::svg;
use komaru_style as st;

/// Taken from the original window, its toggles are not in the styles.
const TOGGLE: st::Size = st::Size { width: 35., height: 20. };

pub(super) fn toggle(on: bool, style: st::Toggle) -> Div {
    let (size, margin) = if on { (14., 3.) } else { (12., 4.) };
    let knob = div()
        .absolute()
        .top(px((TOGGLE.height - size) / 2.))
        .size(px(size))
        .rounded_full()
        .bg(color(if on { style.toggledBg } else { style.untoggledBg }));
    if plain_switches() {
        // The usual switch of Telegram: a thin line with a knob over it.
        let (width, line, size) = (32., 14., style.diameter + 4.);
        let fg = color(if on { style.toggledFg } else { style.untoggledFg });
        let knob = div()
            .absolute()
            .top(px((TOGGLE.height - size) / 2.))
            .size(px(size))
            .rounded_full()
            .bg(fg)
            .child(div().absolute().inset(px(style.border)).rounded_full()
                .bg(color(if on { style.toggledBg } else { style.untoggledBg })));
        return div()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(TOGGLE.height))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px((TOGGLE.height - line) / 2.))
                    .h(px(line))
                    .rounded_full()
                    .bg(fg),
            )
            .child(if on { knob.right_0() } else { knob.left_0() });
    }
    div()
        .relative()
        .flex_shrink_0()
        .w(px(TOGGLE.width))
        .h(px(TOGGLE.height))
        .rounded(px(TOGGLE.height / 2.))
        .bg(color(if on { style.toggledFg } else { style.untoggledFg }))
        .child(if on { knob.right(px(margin)) } else { knob.left(px(margin)) })
}

fn item(
    id: &'static str,
    icon: st::Icon,
    text: impl Into<gpui::SharedString>,
) -> gpui::Stateful<Div> {
    let style = st::mainMenuButton;
    let full = style.padding.top + style.height + style.padding.bottom;
    let (_, icon_height) = icon_size(icon);
    div()
        .id(id)
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .h(px(full))
        .pl(px(style.padding.left))
        .pr(px(style.toggleSkip))
        .cursor_pointer()
        .text_color(color(style.textFg))
        .hover(|s| s.bg(color(style.textBgOver)))
        .child(
            div()
                .absolute()
                .left(px(style.iconLeft))
                .top(px(((full - icon_height) / 2.).floor()))
                .child(glyph(icon)),
        )
        .child(
            line(style.style.font)
                .flex()
                .flex_1()
                .min_w_0()
                .mt(px(style.padding.top - style.padding.bottom))
                .child(elided(text)),
        )
}

fn separator() -> Div {
    div().flex_shrink_0().h(px(1.)).my(px(st::mainMenuSkip)).bg(color(st::shadowFg))
}

pub(super) fn handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Hides the window from screenshots and streams.
pub(super) fn hide_from_capture(window: &Window, hide: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    if let Some(handle) = handle(window) {
        let affinity = if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        // The window is alive while it is borrowed here.
        let _ = unsafe { SetWindowDisplayAffinity(HWND(handle as _), affinity) };
    }
}

/// Takes the window from the screen.
pub(super) fn hide(handle: Option<isize>) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    if let Some(handle) = handle {
        let _ = unsafe { ShowWindow(HWND(handle as *mut _), SW_HIDE) };
    }
}

impl LiveWindow {
    pub(super) fn missing(&mut self, cx: &mut Context<Self>) {
        let text = self.preferences.text(
            "Этот раздел ещё не перенесён на Rust",
            "This section is not moved to Rust yet",
        );
        self.show_toast(text, cx);
    }

    pub(super) fn show_toast(&mut self, text: impl Into<gpui::SharedString>, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        widgets::show_again("toast");
        self.toast_revision += 1;
        let revision = self.toast_revision;
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = view.update(cx, |v, cx| {
                if v.toast_revision == revision {
                    v.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn toast(&self) -> Option<Div> {
        let text = self.toast.clone()?;
        Some(
            div().absolute().inset_0().flex().items_center().justify_center().child(
                div()
                    .px(px(19.))
                    .py(px(13.))
                    .rounded(px(st::roundRadiusLarge))
                    .bg(color(st::toastBg))
                    .text_color(color(st::toastFg))
                    .child(text)
                    .opacity(widgets::shown("toast", st::defaultToast.durationFadeIn, |part| part)),
            ),
        )
    }

    pub(super) fn save_preferences(&mut self, cx: &mut Context<Self>) {
        if self.connection.is_some() && self.preferences.save().is_err() {
            self.show_toast("Не удалось сохранить настройки", cx);
        }
        cx.notify();
    }

    fn open_saved(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.session.my_chat() else {
            return false;
        };
        self.select(id, cx);
        true
    }

    fn read_everything(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        self.menu = false;
        self.ask(
            p.text("Прочитать все сообщения?", "Do you want to read all messages?"),
            p.text("Прочитать", "Read"),
            |v, cx| {
                v.session.read_all();
                v.refresh(cx);
            },
            cx,
        );
    }

    fn menu_cover(&self, cx: &mut Context<Self>) -> Div {
        let photo = st::mainMenuUserpic.photoSize;
        let me = self.session.my_chat().and_then(|id| self.session.dialogs.get(&id));
        let name = self.session.my_name();
        let userpic = match me {
            Some(chat) if chat.photo.is_some() => avatar(0, chat, photo),
            _ => empty_userpic(name, photo),
        };
        let place = st::mainMenuTogglePosition;
        let arrow = 24.;
        let top = st::mainMenuCoverHeight - place.y - arrow / 2.;
        div()
            .relative()
            .flex_shrink_0()
            .h(px(st::mainMenuCoverHeight))
            .child(
                div()
                    .id("menu-userpic")
                    .absolute()
                    .left(px(st::mainMenuUserpicLeft))
                    .top(px(st::mainMenuUserpicTop))
                    .cursor_pointer()
                    .child(userpic)
                    .on_click(cx.listener(|v, _, _, cx| v.open_my_profile(cx))),
            )
            .child(
                div()
                    .id("menu-accounts")
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(st::mainMenuCoverNameTop))
                    .bottom_0()
                    .cursor_pointer()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.accounts_open = !v.accounts_open;
                        v.confirm_logout = false;
                        cx.notify();
                    })),
            )
            .child(
                line(st::semiboldFont)
                    .absolute()
                    .left(px(st::mainMenuCoverNameLeft))
                    .right(px(place.x + arrow))
                    .top(px(st::mainMenuCoverNameTop))
                    .flex()
                    .text_color(color(st::windowBoldFg))
                    .child(self.badges.name("menu-name", name, Some(self.session.my_user()))),
            )
            .child(
                line(st::normalFont)
                    .id("menu-preferences")
                    .absolute()
                    .left(px(st::mainMenuCoverStatusLeft))
                    .top(px(st::mainMenuCoverStatusTop))
                    .cursor_pointer()
                    .text_color(color(st::windowActiveTextFg))
                    .child(self.preferences.text("Настройки KomaruGram", "KomaruGram Preferences"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_settings(cx))),
            )
            .child(
                svg()
                    .path(if self.accounts_open { "country-up" } else { "country-down" })
                    .absolute()
                    .right(px(place.x - arrow / 2.))
                    .top(px(top))
                    .size(px(arrow))
                    .text_color(color(st::windowSubTextFg)),
            )
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(color(st::shadowFg)))
    }

    fn menu_accounts(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let logout = if self.confirm_logout {
            p.text("Точно выйти?", "Log out for sure?")
        } else {
            p.text("Выйти", "Log out")
        };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .pt(px(st::mainMenuSkip))
            .child(
                item("switch-account", st::menuIconAddAccount, self.switch_label())
                    .on_click(cx.listener(|v, _, window, cx| v.switch_profile(window, cx))),
            )
            .child(item("logout", st::menuIconLeave, logout).on_click(cx.listener(
                |view, _, _, cx| {
                    if view.confirm_logout {
                        view.session.logout();
                    }
                    view.confirm_logout = !view.confirm_logout;
                    view.refresh(cx);
                },
            )))
            .child(separator().mb_0())
    }

    /// The menu over a faded window.
    pub(super) fn main_menu(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.menu || self.session.calls.open {
            return None;
        }
        let p = self.preferences;
        let shown = |id: &str| {
            let place = settings_komaru::MENU.iter().position(|(name, _)| *name == id);
            place.is_none_or(|i| p.hidden_menu & (1 << i) == 0)
        };
        let list = div()
            .id("menu-items")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .when(self.accounts_open, |s| s.child(self.menu_accounts(cx)))
            .child(div().flex_shrink_0().h(px(st::mainMenuSkip)))
            .when(shown("menu-profile"), |s| s.child(
                item("menu-profile", st::menuIconProfile, p.text("Мой профиль", "My Profile"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_my_profile(cx))),
            ))
            .when(shown("menu-plugins"), |s| s.child(
                item("menu-plugins", st::ayuPluginsIcon, p.text("Плагины", "Plugins"))
                    .on_click(cx.listener(|v, _, _, cx| v.missing(cx))),
            ))
            .child(separator())
            .when(shown("menu-group"), |s| s.child(
                item("menu-group", st::menuIconGroups, p.text("Создать группу", "New Group"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_creation(false,cx))),
            ))
            .when(shown("menu-channel"), |s| s.child(
                item("menu-channel", st::menuIconChannel, p.text("Создать канал", "New Channel"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_creation(true,cx))),
            ))
            .when(shown("menu-contacts"), |s| s.child(
                item("menu-contacts", st::menuIconUserShow, p.text("Контакты", "Contacts"))
                    .on_click(cx.listener(|v, _, _, cx| v.missing(cx))),
            ))
            .when(shown("menu-calls"), |s| s.child(
                item("menu-calls", st::menuIconPhone, p.text("Звонки", "Calls")).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.session.call_log(true, false);
                        v.confirm_logout = false;
                        v.refresh(cx);
                    }),
                ),
            ))
            .when(shown("menu-saved"), |s| s.child(
                item("menu-saved", st::menuIconSavedMessages, p.text("Избранное", "Saved Messages"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.open_saved(cx);
                    })),
            ))
            .when(shown("menu-wallet"), |s| s.child(
                item("menu-wallet", st::walletMenuIcon, p.text("Деньги", "Wallet"))
                    .on_click(cx.listener(|v, _, _, cx| v.missing(cx))),
            ))
            .when(shown("menu-read"), |s| s.child(
                item(
                    "menu-read",
                    st::ayuSReadMenuIcon,
                    p.text("Прочитать всё на сервере", "Read on Server"),
                )
                .on_click(cx.listener(|v, _, _, cx| v.read_everything(cx))),
            ))
            .child(
                item("menu-settings", st::menuIconSettings, p.text("Настройки", "Settings"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_settings(cx))),
            )
            .child(
                item("menu-night", st::menuIconNightMode, p.text("Ночной режим", "Night Mode"))
                    .child(toggle(!p.day_theme, st::mainMenuButton.toggle))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.preferences.day_theme = !v.preferences.day_theme;
                        apply_theme(v.preferences);
                        v.save_preferences(cx);
                    })),
            )
            .when(shown("menu-ghost"), |s| s.child(
                item("menu-ghost", st::ayuGhostIcon, p.text("Режим призрака", "Ghost Mode"))
                    .child(toggle(p.ghost, st::mainMenuButton.toggle))
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_ghost(cx))),
            ))
            .when(shown("menu-streamer"), |s| s.child(
                item(
                    "menu-streamer",
                    st::ayuStreamerModeMenuIcon,
                    p.text("Режим стримера", "Streamer Mode"),
                )
                .child(toggle(p.streamer, st::mainMenuButton.toggle))
                .on_click(cx.listener(|v, _, window, cx| {
                    v.preferences.streamer = !v.preferences.streamer;
                    hide_from_capture(window, v.preferences.streamer);
                    v.save_preferences(cx);
                })),
            ))
            .child(div().flex_1().flex_shrink_0().min_h(px(st::mainMenuFooterHeightMin)).relative().child(
                self.menu_footer(),
            ));
        let panel = div()
            .id("menu-panel")
            .occlude()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(st::mainMenuWidth))
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(color(st::mainMenuBg))
            .child(self.menu_cover(cx))
            .child(list);
        let shown = widgets::shown("menu-slide", st::slideDuration, gpui::ease_in_out);
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .text_size(px(real_size(st::normalFont.size)))
                .child(
                    div()
                        .id("menu-fade")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .bg(color(st::layerBg))
                        .on_click(cx.listener(|v, _, _, cx| v.toggle_menu(cx))),
                )
                .child(panel.left(px(-st::mainMenuWidth * (1. - shown)))),
        )
    }

    fn menu_footer(&self) -> Div {
        let label = |style: st::FlatLabel, bottom: f32, text: String| {
            line(style.style.font)
                .absolute()
                .left(px(st::mainMenuFooterLeft))
                .bottom(px(bottom))
                .text_color(color(style.textFg))
                .child(text)
        };
        let about = self.preferences.text("О программе", "About");
        div()
            .absolute()
            .inset_0()
            .child(label(
                st::mainMenuTelegramLabel,
                st::mainMenuTelegramBottom,
                "KomaruGram Desktop".into(),
            ))
            .child(label(
                st::mainMenuVersionLabel,
                st::mainMenuVersionBottom,
                format!("Version 1.3 x64 – {about}"),
            ))
    }
}

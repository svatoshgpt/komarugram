//! The state of the connection in the corner, by
//! `window/window_connecting_widget.cpp`, and the proxies, by
//! `boxes/connection_box.cpp`.

use super::original::*;
use super::popups::{Body, Popup, ProxyForm, box_button, box_card, box_title, check_mark, menu_box, menu_item};
use super::settings::{Right, divider_text, radio, row_button};
use super::*;
use gpui::{AnyElement, ClipboardItem, Corner, Pixels, Point, anchored, deferred};
use komaru_core::proxy::{self, Kind, Proxy};
use komaru_desktop::telegram::bridge::{self, Bridge};
use komaru_desktop::telegram::{Ping, ProxyEntry, Source};
use komaru_style as st;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Instant;

const IGNORE_START: Duration = Duration::from_secs(3);
const STATE_DELAY: Duration = Duration::from_secs(1);
const ROTATE_AFTER: [u8; 5] = [5, 10, 15, 30, 60];
const PADDING: f32 = 22.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    System,
    Own,
}

/// The menu of a proxy or of the whole box.
#[derive(Clone, Copy)]
struct Menu {
    at: Point<Pixels>,
    id: Option<i64>,
}

#[derive(Default)]
pub(super) struct Proxies {
    pub open: bool,
    menu: Option<Menu>,
    chosen: BTreeSet<i64>,
    /// `Some(None)` when the servers for web clients are not available.
    socket_ping: Option<Option<u64>>,
    bridge: Option<Bridge>,
    /// The bridge is started and is not in the list yet.
    socket_wanted: bool,
    started: bool,
    since: Option<Instant>,
    rotated: Option<Instant>,
    watching: bool,
    hovered: bool,
}

static LAUNCH: LazyLock<Instant> = LazyLock::new(Instant::now);

fn same(a: &Proxy, b: &Proxy) -> bool {
    let secret = |proxy: &Proxy| match &proxy.kind {
        Kind::Mtproto { secret } => proxy::secret(&secret.encode_utf16().collect::<Vec<_>>()),
        _ => Vec::new(),
    };
    a.port == b.port && secret(a) == secret(b)
}

impl LiveWindow {
    pub(super) fn open_proxies(&mut self, cx: &mut Context<Self>) {
        if self.proxies.open || self.editor.composing() {
            return;
        }
        LazyLock::force(&LAUNCH);
        self.menu = false;
        self.session.message_menu = None;
        self.proxies.open = true;
        self.proxies.socket_ping = None;
        self.session.load_proxies();
        self.refresh(cx);
        if self.connection.is_none() {
            return;
        }
        let ping = cx.background_executor().spawn(async { bridge::ping() });
        cx.spawn(async move |view, cx| {
            let ping = ping.await;
            let _ = view.update(cx, |v, cx| {
                v.proxies.socket_ping = Some(ping);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn close_proxies(&mut self, cx: &mut Context<Self>) {
        self.proxies.open = false;
        self.proxies.menu = None;
        self.proxies.chosen.clear();
        self.session.forget_deleted_proxies();
        cx.notify();
    }

    /// One step back from what is over the window, if there is anything.
    pub(super) fn layer_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.popup.is_some() {
            self.close_popup(cx);
        } else if self.proxies.menu.take().is_some() {
            cx.notify();
        } else if !self.proxies.chosen.is_empty() {
            self.proxies.chosen.clear();
            cx.notify();
        } else if self.proxies.open {
            self.close_proxies(cx);
        } else {
            return false;
        }
        true
    }

    fn proxy_mode(&self) -> Mode {
        match self.session.proxy() {
            Some(entry) if entry.source == Source::System => Mode::System,
            Some(_) => Mode::Own,
            None if self.preferences.system_proxy => Mode::System,
            None => Mode::Off,
        }
    }

    /// Follows the connection and the list of proxies.
    pub(super) fn sync_proxies(&mut self, cx: &mut Context<Self>) {
        LazyLock::force(&LAUNCH);
        if self.session.connection.is_empty() || self.session.connected() {
            self.proxies.since = None;
        } else {
            self.proxies.since.get_or_insert_with(Instant::now);
            self.watch_connection(cx);
        }
        if self.connection.is_none() || !self.session.proxies_known {
            return;
        }
        if !std::mem::replace(&mut self.proxies.started, true) && self.preferences.system_proxy {
            self.use_system_proxy(cx);
        }
        let socket = self.session.proxy().filter(|entry| entry.source == Source::WebSocket).cloned();
        match socket {
            Some(entry) => {
                self.proxies.socket_wanted = false;
                if self.proxies.bridge.is_none() {
                    self.proxies.bridge = Bridge::start(Some(&entry.proxy)).ok();
                }
                let place = self.proxies.bridge.as_ref().map(Bridge::proxy);
                if let Some(place) = place.filter(|place| !same(place, &entry.proxy)) {
                    self.session.edit_proxy(entry.id, &place);
                }
            }
            None if !self.proxies.socket_wanted => self.proxies.bridge = None,
            None => {}
        }
    }

    fn watch_connection(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.proxies.watching, true) {
            return;
        }
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let go = view.update(cx, |v, cx| {
                    cx.notify();
                    v.proxies.watching = v.proxies.since.is_some();
                    if v.proxies.watching {
                        v.rotate_proxies(cx);
                    }
                    v.proxies.watching
                });
                if !go.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn rotate_after(&self) -> u8 {
        let after = self.preferences.rotate_after;
        if ROTATE_AFTER.contains(&after) { after } else { ROTATE_AFTER[1] }
    }

    fn rotate_proxies(&mut self, cx: &mut Context<Self>) {
        let own = self.session.proxy().is_some_and(|entry| entry.source == Source::Own);
        let last = self.proxies.since.max(self.proxies.rotated);
        let wait = Duration::from_secs(self.rotate_after().into());
        if !self.preferences.rotate_proxies || !own || last.is_none_or(|last| last.elapsed() < wait) {
            return;
        }
        self.proxies.rotated = Some(Instant::now());
        if !self.session.next_proxy() {
            self.session.load_proxies();
        }
        self.refresh(cx);
    }

    fn leave_system_proxy(&mut self, cx: &mut Context<Self>) {
        self.proxies.socket_wanted = false;
        if std::mem::replace(&mut self.preferences.system_proxy, false) {
            self.save_preferences(cx);
        }
    }

    fn use_system_proxy(&mut self, cx: &mut Context<Self>) {
        self.proxies.socket_wanted = false;
        if !std::mem::replace(&mut self.preferences.system_proxy, true) {
            self.save_preferences(cx);
        }
        let known = self.session.proxies.iter().find(|entry| entry.source == Source::System);
        let known = known.map(|entry| (entry.id, entry.proxy.clone()));
        match (bridge::system(), known) {
            (Some(proxy), Some((id, old))) => {
                if proxy != old {
                    self.session.edit_proxy(id, &proxy);
                }
                self.session.use_proxy(Some(id));
            }
            (Some(proxy), None) => self.session.add_proxy(&proxy, Source::System),
            (None, _) => self.session.use_proxy(None),
        }
    }

    fn set_proxy_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if mode == self.proxy_mode() {
            return;
        }
        match mode {
            Mode::Off => {
                self.leave_system_proxy(cx);
                self.session.use_proxy(None);
            }
            Mode::System => self.use_system_proxy(cx),
            Mode::Own => {
                if self.session.use_last_proxy() {
                    self.leave_system_proxy(cx);
                } else {
                    self.edit_proxy(None, cx);
                }
            }
        }
        self.refresh(cx);
    }

    fn use_socket(&mut self, cx: &mut Context<Self>) {
        if self.session.proxy().is_some_and(|entry| entry.source == Source::WebSocket) {
            return;
        }
        let known = self.session.proxies.iter().find(|entry| entry.source == Source::WebSocket);
        let known = known.map(|entry| (entry.id, entry.proxy.clone()));
        if self.proxies.bridge.is_none() {
            let Ok(bridge) = Bridge::start(known.as_ref().map(|(_, proxy)| proxy)) else {
                let text = self.preferences.text(
                    "Не удалось запустить соединение через WebSocket",
                    "Could not start the WebSocket connection",
                );
                return self.show_toast(text, cx);
            };
            self.proxies.bridge = Some(bridge);
        }
        self.leave_system_proxy(cx);
        self.proxies.socket_wanted = true;
        let Some(place) = self.proxies.bridge.as_ref().map(Bridge::proxy) else {
            return;
        };
        match known {
            Some((id, old)) => {
                if !same(&old, &place) {
                    self.session.edit_proxy(id, &place);
                }
                self.session.use_proxy(Some(id));
            }
            None => self.session.add_proxy(&place, Source::WebSocket),
        }
        self.refresh(cx);
    }

    fn proxy_clicked(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.proxies.chosen.is_empty() {
            if !self.proxies.chosen.remove(&id) {
                self.proxies.chosen.insert(id);
            }
        } else if let Some(entry) = self.session.proxies.iter().find(|entry| entry.id == id)
            && !entry.enabled
            && !entry.deleted
        {
            self.leave_system_proxy(cx);
            self.session.use_proxy(Some(id));
        }
        self.refresh(cx);
    }

    fn copy_links<'a>(&mut self, list: impl Iterator<Item = &'a Proxy>, cx: &mut Context<Self>) {
        let links: Vec<_> =
            list.filter_map(proxy::link).map(|link| format!("https://t.me/{link}")).collect();
        let text = match links.len() {
            0 => return,
            1 => self.preferences.text("Ссылка скопирована в буфер обмена.", "Link copied to clipboard."),
            _ => self.preferences.text(
                "Список прокси скопирован в буфер обмена.",
                "Proxy List copied to clipboard.",
            ),
        };
        cx.write_to_clipboard(ClipboardItem::new_string(links.join("\n")));
        self.show_toast(text, cx);
    }

    fn proxies_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
        let found = proxy::links(&text);
        let new: Vec<_> = found.iter().filter(|proxy| !self.session.has_proxy(proxy)).collect();
        for proxy in &new {
            self.session.add_proxy(proxy, Source::Own);
        }
        let p = self.preferences;
        let toast = if found.is_empty() {
            p.text("Это не ссылка на прокси.", "This is not a proxy link.")
        } else if new.is_empty() {
            p.text("Этот прокси уже есть в списке.", "This proxy is already in the list.")
        } else {
            self.leave_system_proxy(cx);
            p.text("Прокси добавлен из буфера обмена.", "Proxy was added from clipboard.")
        };
        self.show_toast(toast, cx);
        self.refresh(cx);
    }

    /// The box for a new proxy when there is no number.
    fn edit_proxy(&mut self, id: Option<i64>, cx: &mut Context<Self>) {
        let p = self.preferences;
        let old = id.and_then(|id| self.session.proxies.iter().find(|entry| entry.id == id));
        let form = old.map_or_else(ProxyForm::default, |entry| ProxyForm::new(&entry.proxy));
        let share: Option<(gpui::SharedString, super::popups::Press)> = old.map(|_| {
            let press: super::popups::Press = Rc::new(|v, cx| {
                if let Some(proxy) = v.proxy_from_form() {
                    v.copy_links(std::iter::once(&proxy), cx);
                }
            });
            (p.text("Поделиться", "Share").into(), press)
        });
        let popup = Popup {
            title: p.text("Изменить прокси", "Edit proxy").into(),
            body: Body::Proxy(form),
            left: share,
            ok: Some((
                p.text("Сохранить", "Save").into(),
                Rc::new(move |v, answer, cx| {
                    let Some(proxy) = answer.proxy else {
                        return false;
                    };
                    match id {
                        Some(id) => v.session.edit_proxy(id, &proxy),
                        None => {
                            v.leave_system_proxy(cx);
                            v.session.add_proxy(&proxy, Source::Own);
                        }
                    }
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    /// Shown while there is no connection and always with a proxy.
    pub(super) fn connection_state(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let connecting = self.proxies.since.is_some_and(|since| since.elapsed() >= STATE_DELAY)
            && LAUNCH.elapsed() >= IGNORE_START;
        let proxy = self.proxy_mode() == Mode::Own;
        if self.pending.is_some() || !(proxy || connecting) {
            return None;
        }
        let p = self.preferences;
        let margin = st::connectingMargin;
        let (left, right) = (icon_size(st::connectingLeft).0, icon_size(st::connectingRight).0);
        let height = icon_size(st::connectingLeft).1;
        let named = connecting && self.proxies.hovered;
        let text = st::connectingTextPadding;
        let cell = st::connectingRadial.size.width.max(icon_size(st::connectingProxyOn).0);
        let inset = (height - cell) / 2.;
        let icon = if proxy { st::connectingProxyOn } else { st::connectingProxyOff };
        // Shadows are under the whole shape.
        let edge = |shadow: st::Icon, body: st::Icon, width: f32| {
            div()
                .relative()
                .flex_shrink_0()
                .w(px(width))
                .h(px(height))
                .child(div().absolute().child(glyph(shadow)))
                .child(div().absolute().child(glyph(body)))
        };
        Some(
            div()
                .id("connection-state")
                .occlude()
                .absolute()
                .left(px(margin.left + if self.session.stage == Stage::Ready { self.strip_width() } else { 0. }))
                .bottom(px(margin.bottom))
                .flex()
                .cursor_pointer()
                .child(edge(st::connectingLeftShadow, st::connectingLeft, left))
                .when(named, |s| {
                    let part = icon_size(st::connectingBody).0.max(1.);
                    let repeated = |icon: st::Icon| {
                        let glyphs = (0..(200. / part) as usize).map(move |_| glyph(icon));
                        div().absolute().inset_0().flex().overflow_hidden().children(glyphs)
                    };
                    s.child(
                        div()
                            .relative()
                            .h(px(height))
                            .child(repeated(st::connectingBodyShadow))
                            .child(repeated(st::connectingBody))
                            .child(
                                line(st::normalFont)
                                    .relative()
                                    .ml(px(text.left))
                                    .mr(px(text.right))
                                    .mt(px(text.top))
                                    .text_color(color(st::windowSubTextFg))
                                    .child(p.text("Подключение…", "Connecting...")),
                            ),
                    )
                })
                .child(edge(st::connectingRightShadow, st::connectingRight, right))
                .when(!connecting || named, |s| {
                    s.child(
                        div()
                            .absolute()
                            .right(px(inset))
                            .top(px(inset))
                            .size(px(cell))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(glyph(icon)),
                    )
                })
                .when(connecting, |s| {
                    let place = div().absolute().left(px(inset)).top(px(inset));
                    s.child(place.child(spinner(st::connectingRadial, cell)))
                })
                .on_hover(cx.listener(|v, hovered: &bool, _, cx| {
                    v.proxies.hovered = *hovered;
                    cx.notify();
                }))
                .on_click(cx.listener(|v, _, window, cx| {
                    v.focus.focus(window);
                    v.open_proxies(cx);
                }))
                .into_any_element(),
        )
    }

    /// The radio of a row, or a spinner while it connects.
    fn proxy_radio(&self, on: bool, connecting: bool) -> AnyElement {
        let marks = st::defaultRadio;
        let working = on && self.proxy_mode() == Mode::Own;
        if connecting {
            let style = st::InfiniteRadialAnimation {
                color: marks.untoggledFg,
                thickness: marks.thickness,
                ..st::proxyCheckingAnimation
            };
            let outer = marks.outerSkip / 10.;
            return div()
                .size(px(marks.diameter))
                .flex_shrink_0()
                .p(px(outer))
                .child(spinner(style, marks.diameter - 2. * outer))
                .into_any_element();
        }
        let active = if working { marks.toggledFg } else { marks.untoggledFg };
        radio(on, color(active), color(marks.untoggledFg)).into_any_element()
    }

    fn socket_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let padding = st::proxyRowPadding;
        let on = self.session.proxy().is_some_and(|entry| entry.source == Source::WebSocket);
        let connecting = on && !self.session.connected();
        let (right, fg) = match self.proxies.socket_ping {
            _ if connecting => (p.text("Подключение…", "Connecting…").to_owned(), st::proxyRowStatusFg),
            Some(Some(ms)) => (format!("{ms} {}", p.text("мс", "ms")), st::proxyRowStatusFgOnline),
            Some(None) => (p.text("Недоступно", "Unavailable").to_owned(), st::proxyRowStatusFgOffline),
            None => ("…".to_owned(), st::proxyRowStatusFg),
        };
        div()
            .id("proxy-socket")
            .flex()
            .flex_shrink_0()
            .items_center()
            .pl(px(padding.left))
            .pr(px(padding.left))
            .pt(px(padding.top))
            .pb(px(padding.bottom))
            .cursor_pointer()
            .hover(|s| s.bg(color(st::proxyRowRipple.color)))
            .child(self.proxy_radio(on, false))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .ml(px(st::proxyRowIconSkip - st::defaultRadio.diameter))
                    .mr(px(padding.right))
                    .gap(px(st::proxyRowSkip))
                    .child(
                        line(st::semiboldFont)
                            .flex()
                            .text_color(color(st::proxyRowTitleFg))
                            .child(elided(p.text("Telegram через WebSocket", "Telegram over WebSocket"))),
                    )
                    .child(
                        line(st::normalFont)
                            .flex()
                            .text_color(color(st::proxyRowStatusFg))
                            .child(elided(p.text("Как заход на web.telegram.org", "Like opening web.telegram.org"))),
                    ),
            )
            .child(line(st::normalFont).flex_shrink_0().text_color(color(fg)).child(right))
            .on_click(cx.listener(|v, _, _, cx| v.use_socket(cx)))
            .into_any_element()
    }

    fn proxy_row(&self, entry: &ProxyEntry, selected: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let id = entry.id;
        let padding = st::proxyRowPadding;
        let selecting = !self.proxies.chosen.is_empty();
        let connecting = entry.enabled && !self.session.connected();
        let checking = !entry.enabled && entry.ping == Ping::Checking;
        let (status, fg) = match entry.ping {
            _ if entry.deleted => (p.text("удалён", "deleted").to_owned(), st::proxyRowStatusFg),
            _ if connecting => (p.text("подключение…", "connecting…").to_owned(), st::proxyRowStatusFg),
            _ if entry.enabled => (p.text("подключён", "online").to_owned(), st::proxyRowStatusFgOnline),
            Ping::Checking => (p.text("проверка…", "checking…").to_owned(), st::proxyRowStatusFg),
            Ping::Available(ms) => (
                if p.english {
                    format!("available (ping: {ms} ms)")
                } else {
                    format!("доступен (пинг: {ms} мс)")
                },
                st::proxyRowStatusFgAvailable,
            ),
            Ping::Failed => (p.text("недоступен", "not available").to_owned(), st::proxyRowStatusFgOffline),
        };
        let status_left = st::proxyCheckingPosition.x
            + st::proxyCheckingAnimation.size.width
            + st::proxyCheckingSkip;
        let full = padding.top + height(st::semiboldFont) + st::proxyRowSkip + height(st::normalFont) + padding.bottom;
        let dots = st::topBarMenuToggle;
        div()
            .id(("proxy", id as u64))
            .relative()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(full))
            .pl(px(padding.left))
            .pr(px(padding.right))
            .when(!entry.deleted, |s| {
                s.cursor_pointer().hover(|s| s.bg(color(st::proxyRowRipple.color)))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .when(entry.deleted, |s| s.opacity(st::stickersRowDisabledOpacity as f32))
                    .child(if selecting {
                        check_mark(self.proxies.chosen.contains(&id)).rounded_full().into_any_element()
                    } else {
                        self.proxy_radio(selected, connecting)
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .ml(px(st::proxyRowIconSkip - st::defaultRadio.diameter))
                            .gap(px(st::proxyRowSkip))
                            .child(
                                line(st::semiboldFont)
                                    .flex()
                                    .text_color(color(st::proxyRowTitleFg))
                                    .child(div().flex_shrink_0().mr(px(4.)).child(entry.kind()))
                                    .child(
                                        elided(entry.address())
                                            .text_color(color(st::proxyRowTitlePalette.linkFg)),
                                    ),
                            )
                            .child(
                                line(st::normalFont)
                                    .relative()
                                    .text_color(color(fg))
                                    .when(checking, |s| {
                                        s.pl(px(status_left)).child(
                                            div()
                                                .absolute()
                                                .left(px(st::proxyCheckingPosition.x))
                                                .top(px(st::proxyCheckingPosition.y))
                                                .child(spinner(
                                                    st::proxyCheckingAnimation,
                                                    st::proxyCheckingAnimation.size.width,
                                                )),
                                        )
                                    })
                                    .child(status),
                            ),
                    ),
            )
            .when(!selecting, |s| {
                s.child(
                    div()
                        .id(("proxy-menu", id as u64))
                        .occlude()
                        .relative()
                        .flex_shrink_0()
                        .w(px(dots.width))
                        .h(px(full))
                        .cursor_pointer()
                        .child(
                            div()
                                .absolute()
                                .left(px(dots.iconPosition.x))
                                .top(px((full - icon_size(dots.icon).1) / 2.))
                                .child(glyph(dots.icon)),
                        )
                        .on_click(cx.listener(move |v, event: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            v.proxies.menu = Some(Menu { at: event.position(), id: Some(id) });
                            cx.notify();
                        })),
                )
            })
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |v, event: &gpui::MouseDownEvent, _, cx| {
                    v.proxies.menu = Some(Menu { at: event.position, id: Some(id) });
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |v, _, _, cx| v.proxy_clicked(id, cx)))
            .into_any_element()
    }

    fn proxy_menu(&self, menu: Menu, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        type Act = fn(&mut LiveWindow, i64, &mut Context<LiveWindow>);
        let mut items: Vec<(&'static str, st::Icon, &'static str, bool, Act)> = Vec::new();
        let entry = menu.id.and_then(|id| self.session.proxies.iter().find(|entry| entry.id == id));
        if let Some(entry) = entry {
            items.push(("edit", st::menuIconEdit, p.text("Изменить", "Edit"), false, |v, id, cx| {
                v.edit_proxy(Some(id), cx);
            }));
            if !entry.deleted {
                items.push(("select", st::menuIconSelect, p.text("Выделить", "Select"), false, |v, id, _| {
                    v.proxies.chosen.insert(id);
                }));
                if proxy::link(&entry.proxy).is_some() {
                    items.push(("share", st::menuIconShare, p.text("Поделиться", "Share"), false, |v, id, cx| {
                        let list = v.session.proxies.iter().filter(|entry| entry.id == id);
                        let list: Vec<_> = list.map(|entry| entry.proxy.clone()).collect();
                        v.copy_links(list.iter(), cx);
                    }));
                    items.push(("qr", st::menuIconQrCode, p.text("QR-код", "Get QR Code"), false, |v, id, cx| {
                        let entry = v.session.proxies.iter().find(|entry| entry.id == id);
                        if let Some(link) = entry.and_then(|entry| proxy::link(&entry.proxy)) {
                            let title = v.preferences.text("Прокси в QR-коде", "Share proxy with QR code");
                            let popup = Popup {
                                title: title.into(),
                                body: Body::Code(format!("tg://{link}")),
                                ..Default::default()
                            };
                            v.show_popup(popup, cx);
                        }
                    }));
                }
                items.push(("delete", st::menuIconDelete, p.text("Удалить", "Delete"), false, |v, id, _| {
                    v.session.delete_proxy(id, true);
                }));
            } else {
                items.push(("restore", st::menuIconRestore, p.text("Восстановить", "Restore"), false, |v, id, _| {
                    v.session.delete_proxy(id, false);
                }));
            }
        } else {
            items.push((
                "clipboard",
                st::menuIconImportTheme,
                p.text("Добавить прокси из буфера обмена", "Add proxy from clipboard"),
                false,
                |v, _, cx| v.proxies_from_clipboard(cx),
            ));
            if self.session.own_proxies().any(|entry| !entry.deleted) {
                items.push(("all", st::menuIconDeleteAttention, p.text("Удалить все", "Delete All"), true, |v, _, _| {
                    let ids: Vec<_> = v.session.own_proxies().map(|entry| entry.id).collect();
                    ids.into_iter().for_each(|id| v.session.delete_proxy(id, true));
                }));
            }
        }
        let id = menu.id.unwrap_or(0);
        let list = items.into_iter().map(|(name, icon, text, attention, act)| {
            menu_item(name, icon, text, attention).on_click(cx.listener(move |v, _, _, cx| {
                v.proxies.menu = None;
                act(v, id, cx);
                v.refresh(cx);
            }))
        });
        let content = widgets::opening("proxy-popup", (true, false), menu_box("proxy-popup").children(list));
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("proxy-menu-fade")
                    .occlude()
                    .size_full()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.proxies.menu = None;
                        cx.notify();
                    })),
            )
            .child(deferred(
                anchored().position(menu.at).anchor(Corner::TopRight).snap_to_window().child(content),
            ))
            .into_any_element()
    }

    /// How soon another proxy is used, by `Ui::SettingsSlider`.
    fn rotation_slider(&self, cx: &mut Context<Self>) -> Div {
        let style = st::settingsSlider;
        let padding = st::settingsBigScalePadding;
        let now = self.rotate_after();
        let unit = self.preferences.text("с", "s");
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(style.barSkip))
            .h(px(style.height + padding.top + padding.bottom))
            .pl(px(padding.left))
            .pr(px(padding.right))
            .pt(px(padding.top))
            .children(ROTATE_AFTER.into_iter().map(|after| {
                let on = after == now;
                div()
                    .id(("rotate", u64::from(after)))
                    .relative()
                    .flex_1()
                    .h(px(style.height))
                    .cursor_pointer()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(style.barTop))
                            .h(px(style.barStroke))
                            .rounded(px(style.barRadius))
                            .bg(color(if on { style.barFgActive } else { style.barFg })),
                    )
                    .child(
                        line(style.labelStyle.font)
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(style.labelTop))
                            .flex()
                            .justify_center()
                            .text_color(color(if on { style.labelFgActive } else { style.labelFg }))
                            .child(format!("{after} {unit}")),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.preferences.rotate_after = after;
                        v.save_preferences(cx);
                    }))
            }))
    }

    fn proxy_box_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let mode = self.proxy_mode();
        let marks = st::defaultRadio;
        let choice = |id: &'static str, value: Mode, text: &'static str, cx: &mut Context<Self>| {
            let mark = radio(mode == value, color(marks.toggledFg), color(marks.untoggledFg));
            labeled(id, mark, text, st::proxyUsePadding)
                .on_click(cx.listener(move |v, _, _, cx| v.set_proxy_mode(value, cx)))
                .into_any_element()
        };
        let ipv6 = self.session.option("prefer_ipv6");
        let own: Vec<_> = self.session.own_proxies().rev().collect();
        let selected = match self.session.proxy() {
            Some(entry) => Some(entry.id),
            None => own.iter().filter(|e| !e.deleted && e.used() > 0).max_by_key(|e| e.used()).map(|e| e.id),
        };
        let mut rows = vec![
            labeled(
                "proxy-ipv6",
                check_mark(ipv6),
                p.text("Через IPv6 (если возможно)", "Try connecting through IPv6"),
                st::proxyTryIPv6Padding,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                v.session.set_option("prefer_ipv6", !ipv6);
                v.refresh(cx);
            }))
            .into_any_element(),
            choice("proxy-off", Mode::Off, p.text("Отключить прокси", "Disable proxy"), cx),
            choice(
                "proxy-system",
                Mode::System,
                p.text("Использовать системные настройки прокси", "Use system proxy settings"),
                cx,
            ),
            choice(
                "proxy-own",
                Mode::Own,
                p.text("Использовать собственный прокси", "Use custom proxy"),
                cx,
            ),
        ];
        let active = self.session.proxy().is_some_and(|entry| entry.source == Source::Own);
        if active && own.iter().filter(|entry| !entry.deleted).count() > 1 {
            let on = p.rotate_proxies;
            rows.push(
                labeled(
                    "proxy-rotate",
                    check_mark(on),
                    p.text("Автопереключение прокси", "Auto-switch proxies"),
                    st::proxyUsePadding,
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.preferences.rotate_proxies = !on;
                    v.save_preferences(cx);
                }))
                .into_any_element(),
            );
            if on {
                rows.push(self.rotation_slider(cx).into_any_element());
                rows.push(
                    about(p.text(
                        "Выберите, как быстро приложение перейдёт на ближайший рабочий прокси, если текущий перестанет отвечать.",
                        "You can choose how quickly the app should auto-connect to the nearest active proxy if the current one stops working.",
                    ))
                    .into_any_element(),
                );
            }
        }
        rows.push(super::settings::gap(st::proxyTryIPv6Padding.top));
        rows.push(
            divider_text(p.text(
                "Использование прокси-сервера может помочь, если Telegram не удаётся установить соединение в Вашем регионе.",
                "Proxy servers may be helpful in accessing Telegram if there is no connection in a specific region.",
            ))
            .into_any_element(),
        );
        rows.push(super::settings::gap(st::proxyRowPadding.top));
        rows.push(self.socket_row(cx));
        if own.is_empty() {
            let padding = st::proxyEmptyListPadding;
            rows.push(
                line(st::proxyEmptyListLabel.style.font)
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .mt(px(padding.top))
                    .mb(px(padding.top))
                    .text_color(color(st::proxyEmptyListLabel.textFg))
                    .child(p.text(
                        "Здесь будет список сохранённых прокси.",
                        "Your saved proxy list will be here.",
                    ))
                    .into_any_element(),
            );
        }
        let shareable = own.iter().any(|entry| !entry.deleted && proxy::link(&entry.proxy).is_some());
        rows.extend(own.iter().map(|entry| self.proxy_row(entry, selected == Some(entry.id), cx)));
        rows.push(super::settings::gap(st::proxyRowPadding.bottom));
        if shareable {
            rows.push(
                row_button(
                    "proxy-list-share",
                    st::settingsButton,
                    Some(glyph(st::menuIconCopy).into_any_element()),
                    p.text("Поделиться списком прокси", "Share Proxy List"),
                    Right::Nothing,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    let list = v.session.own_proxies().filter(|entry| !entry.deleted);
                    let list: Vec<_> = list.map(|entry| entry.proxy.clone()).collect();
                    v.copy_links(list.iter(), cx);
                }))
                .into_any_element(),
            );
        }
        rows
    }

    pub(super) fn proxy_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.proxies.open {
            return None;
        }
        let p = self.preferences;
        let height = unscaled(window.viewport_size().height) - title::title_height(window);
        let buttons = st::defaultBox.buttonPadding;
        let count = self.proxies.chosen.len();
        let title = match count {
            0 => p.text("Настройки прокси", "Proxy settings").to_owned(),
            _ if p.english => format!("Selected: {count}"),
            _ => format!("Выбрано: {count}"),
        };
        let dots = st::infoTopBarMenu;
        let row = div()
            .flex()
            .flex_shrink_0()
            .justify_end()
            .gap(px(buttons.left))
            .pl(px(buttons.right))
            .pr(px(buttons.right))
            .pt(px(buttons.top))
            .pb(px(buttons.bottom));
        let row = if count == 0 {
            row.child(
                box_button("proxies-close", p.text("Закрыть", "Close").into(), st::defaultBoxButton)
                    .on_click(cx.listener(|v, _, _, cx| v.close_proxies(cx))),
            )
            .child(
                box_button("proxies-add", p.text("Добавить прокси", "Add proxy").into(), st::defaultBoxButton)
                    .on_click(cx.listener(|v, _, _, cx| v.edit_proxy(None, cx))),
            )
        } else {
            row.child(
                box_button("proxies-delete", p.text("Удалить", "Delete").into(), st::attentionBoxButton)
                    .on_click(cx.listener(|v, _, _, cx| {
                        for id in std::mem::take(&mut v.proxies.chosen) {
                            v.session.delete_proxy(id, true);
                        }
                        v.refresh(cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                box_button("proxies-clear", p.text("Отмена", "Cancel").into(), st::defaultBoxButton)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.proxies.chosen.clear();
                        cx.notify();
                    })),
            )
            .child(
                box_button("proxies-share", p.text("Поделиться", "Share").into(), st::defaultBoxButton)
                    .on_click(cx.listener(|v, _, _, cx| {
                        let chosen = std::mem::take(&mut v.proxies.chosen);
                        let list = v.session.own_proxies().filter(|entry| chosen.contains(&entry.id));
                        let list: Vec<_> = list.map(|entry| entry.proxy.clone()).collect();
                        v.copy_links(list.iter(), cx);
                    })),
            )
        };
        let card = box_card("proxies", st::boxWideWidth, height)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div().relative().flex_shrink_0().child(box_title(title)).child(
                    div().absolute().right_0().top_0().child(icon_button("proxies-menu", dots).on_click(
                        cx.listener(|v, event: &gpui::ClickEvent, _, cx| {
                            v.proxies.menu = Some(Menu { at: event.position(), id: None });
                            cx.notify();
                        }),
                    )),
                ),
            )
            .child(
                div()
                    .id("proxies-list")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .max_h(px(st::boxMaxListHeight))
                    .overflow_y_scroll()
                    .children(self.proxy_box_rows(cx)),
            )
            .child(row);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("proxies-fade")
                        .occlude()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(color(st::layerBg))
                        .on_click(cx.listener(|v, _, _, cx| v.close_proxies(cx)))
                        .child(card),
                )
                .children(self.proxies.menu.map(|menu| self.proxy_menu(menu, cx)))
                .children(self.popup_layer(height, cx)),
        )
    }
}

#[cfg(debug_assertions)]
impl LiveWindow {
    pub(super) fn check_proxies(&mut self, cx: &mut Context<Self>) {
        assert!(self.proxy_mode() == Mode::Own && self.connection_state(cx).is_some());
        self.set_proxy_mode(Mode::Off, cx);
        assert!(self.proxy_mode() == Mode::Off && self.connection_state(cx).is_none());
        self.set_proxy_mode(Mode::Own, cx);
        assert_eq!(self.session.proxy().map(|entry| entry.id), Some(3));
        self.edit_proxy(None, cx);
        self.accept_popup(cx);
        assert!(self.popup.is_some() && self.proxy_from_form().is_none());
        self.editor = Editor::from_text("proxy.example.com");
        self.next_field(false, cx);
        self.editor = Editor::from_text("443");
        self.next_field(false, cx);
        self.editor = Editor::from_text(&"0a".repeat(16));
        let proxy = self.proxy_from_form().unwrap();
        self.accept_popup(cx);
        assert!(self.popup.is_none() && proxy.port == 443);
        assert_eq!(ProxyForm::new(&proxy).read().as_ref(), Ok(&proxy));
        self.edit_proxy(Some(1), cx);
        assert!(self.proxy_from_form().is_some());
        assert!(self.layer_back(cx) && self.popup.is_none() && self.proxies.open);
        self.fill_after_check(cx);
    }

    /// Everything that a proxy can show.
    fn fill_after_check(&mut self, cx: &mut Context<Self>) {
        self.preferences.rotate_proxies = true;
        self.session.delete_proxy(2, true);
        self.session.take_requests();
        self.proxies.menu = Some(Menu { at: Default::default(), id: Some(1) });
        cx.notify();
    }
}

/// A radio or a checkbox with its text.
pub(super) fn labeled(
    id: impl Into<gpui::ElementId>,
    mark: Div,
    text: &'static str,
    padding: st::Margins,
) -> gpui::Stateful<Div> {
    let style = st::defaultCheckbox;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .pl(px(padding.left))
        .pr(px(padding.right))
        .pt(px(padding.top))
        .pb(px(padding.bottom))
        .cursor_pointer()
        .child(mark)
        .child(
            line(style.style.font)
                .flex()
                .flex_1()
                .min_w_0()
                .ml(px(style.textPosition.x))
                .mt(px(style.textPosition.y))
                .text_color(color(style.textFg))
                .child(elided(text)),
        )
}

/// A few lines about what is above.
pub(super) fn about(text: &'static str) -> Div {
    let label = st::boxDividerLabel;
    let padding = st::proxyAboutPadding;
    div()
        .flex_shrink_0()
        .pl(px(PADDING))
        .pr(px(PADDING))
        .pt(px(padding.top))
        .pb(px(padding.bottom))
        .text_size(px(real_size(label.style.font.size)))
        .line_height(px(height(label.style.font)))
        .text_color(color(label.textFg))
        .child(text)
}

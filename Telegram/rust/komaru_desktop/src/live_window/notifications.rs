//! Small windows about new messages, by `window/notifications_manager_default.cpp`.

use super::input::{FieldEvent, ShortField};
use super::original::*;
use super::*;
use gpui::{Entity, WeakEntity, WindowHandle, WindowOptions};
use komaru_desktop::telegram::Writing;
use komaru_style as st;
use serde_json::Value;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How often it is checked that somebody is here.
const CHECK: Duration = Duration::from_millis(300);
/// Messages that were missed do not open windows.
const OLD: i64 = 120;

#[derive(Default)]
pub(super) struct Stack {
    cards: Vec<WindowHandle<Card>>,
}

struct Notice {
    chat: i64,
    topic: i64,
    id: i64,
    title: String,
    body: String,
    time: String,
    can_reply: bool,
}

struct Card {
    owner: WeakEntity<LiveWindow>,
    notice: Notice,
    field: Option<Entity<ShortField>>,
    answer: String,
    created: Instant,
    /// The last input when it was shown, it does not go away until there is a new one.
    input: u32,
    hides: Option<Instant>,
    /// The pointer is over one of the windows or an answer is written.
    held: bool,
    over: Option<Instant>,
    ticking: bool,
    shifted: Instant,
    last_position: Option<f32>,
    from: f32,
    target: f32,
    animate: bool,
    reply: &'static str,
    hint: &'static str,
}

/// Whether nothing is open besides them, so the client can end.
pub fn only_notices(cx: &gpui::App) -> bool {
    cx.windows().iter().all(|window| window.downcast::<Card>().is_some())
}

/// When a key or the mouse was used, in the time of the system.
fn last_input() -> u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut info) };
    info.dwTime
}

fn foreground(handle: Option<isize>) -> bool {
    handle.is_some_and(|handle| unsafe { GetForegroundWindow().0 as isize == handle })
}

impl LiveWindow {
    pub(super) fn preview_notifications(&mut self, cx: &mut Context<Self>) {
        use serde_json::json;
        self.session.apply(&json!({"@type":"updateScopeNotificationSettings",
            "scope":{"@type":"notificationSettingsScopePrivateChats"},
            "notification_settings":{"show_preview":true}}));
        for chat in [106, 104, 102] {
            self.notify_message(
                &json!({"chat_id":chat,"id":chat,"date":visuals::unix_now(),
                "content":{"@type":"messageText","text":{"text":"Привет! Ты завтра будешь?"}}}),
                cx,
            );
        }
    }

    pub(super) fn notify_message(&mut self, message: &Value, cx: &mut Context<Self>) {
        if self.preferences.disable_desktop_notifications || self.preferences.streamer {
            return;
        }
        let late = visuals::unix_now() - message["date"].as_i64().unwrap_or_default() > OLD;
        if late || !matches!(self.session.connection, "" | "В сети") {
            return;
        }
        let Some(mut body) = self.session.notification_text(message, foreground(self.handle)) else { return };
        let chat = message["chat_id"].as_i64().unwrap_or_default();
        let dialog = &self.session.dialogs[&chat];
        let sender = &message["sender_id"];
        let from = sender["user_id"].as_i64().or_else(|| sender["chat_id"].as_i64());
        if (!dialog.private
            && from.is_some_and(|id| {
                self.lists.shadow.contains(&id)
                    || (self.preferences.hide_blocked && self.session.account.blocked.contains(&id))
            }))
            || (self.preferences.filters && self.filters.find(chat, body.as_bytes()))
        {
            return;
        }
        if body.is_empty() {
            body = self.preferences.text("Новое сообщение", "New message").into();
        }
        let notice = Notice {
            chat,
            topic: message["topic_id"]["forum_topic_id"].as_i64().unwrap_or_default(),
            id: message["id"].as_i64().unwrap_or_default(),
            title: dialog.title.clone(),
            time: visuals::time(message["date"].as_i64().unwrap_or_default()),
            body,
            can_reply: self.session.writing(chat) == Writing::Allowed,
        };
        let owner = cx.weak_entity();
        let p = self.preferences;
        gpui::App::defer(cx, move |cx| {
            let Some(view) = owner.upgrade() else { return };
            let options = WindowOptions {
                titlebar: None,
                window_background: gpui::WindowBackgroundAppearance::Transparent,
                kind: gpui::WindowKind::PopUp,
                focus: false,
                show: false,
                is_resizable: false,
                is_movable: false,
                window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(
                    None,
                    gpui::size(px(st::notifyWidth), px(st::notifyMinHeight)),
                    cx,
                ))),
                ..Default::default()
            };
            let result = cx.open_window(options, |window, cx| {
                prepare(window);
                let now = Instant::now();
                cx.new(|_| Card {
                    owner,
                    notice,
                    field: None,
                    answer: String::new(),
                    created: now,
                    input: last_input(),
                    hides: None,
                    held: false,
                    over: None,
                    ticking: false,
                    shifted: now,
                    last_position: None,
                    from: 0.,
                    target: st::notifyDeltaY,
                    animate: !p.no_animations,
                    reply: p.text("Ответить", "Reply"),
                    hint: p.text("Сообщение", "Message"),
                })
            });
            if let Ok(handle) = result {
                view.update(cx, |v, cx| {
                    let stack = &mut v.notifications;
                    stack.cards.push(handle);
                    if stack.cards.len() > 3 {
                        let old = stack.cards.remove(0);
                        let _ = old.update(cx, |_, window, _| window.remove_window());
                    }
                    stack.arrange(cx);
                });
            }
        });
    }

    pub(super) fn clear_notifications(&mut self, cx: &mut Context<Self>) {
        for handle in self.notifications.cards.drain(..) {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }
}

impl Stack {
    /// Nothing goes away under the pointer and while an answer is written.
    fn hold(&mut self, held: bool, cx: &mut gpui::App) {
        let answers = self.cards.iter().any(|card| card.read(cx).is_ok_and(|card| card.field.is_some()));
        for handle in &self.cards {
            let _ = handle.update(cx, |card, _, cx| {
                card.held = held || answers;
                card.hides = (!card.held).then(Instant::now);
                cx.notify();
            });
        }
    }

    fn arrange(&mut self, cx: &mut gpui::App) {
        let mut bottom = st::notifyDeltaY;
        self.cards.retain(|handle| handle.read(cx).is_ok());
        for handle in self.cards.iter().rev() {
            let _ = handle.update(cx, |card, window, cx| {
                if card.target != bottom {
                    card.from = card.position();
                    card.shifted = Instant::now();
                    card.target = bottom;
                }
                bottom += card.height() + st::notifyDeltaY;
                card.last_position = None;
                card.place(window);
                cx.notify();
            });
        }
    }
}

fn prepare(window: &Window) {
    let Some(handle) = main_menu::handle(window) else { return };
    let hwnd = HWND(handle as _);
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        SetWindowLongW(hwnd, GWL_STYLE, ((style & !WS_OVERLAPPEDWINDOW.0) | WS_POPUP.0) as i32);
        let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongW(hwnd, GWL_EXSTYLE, ((extended & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0) as i32);
    }
}

impl Card {
    fn height(&self) -> f32 {
        st::notifyMinHeight
            + if self.field.is_some() { st::notifyReplyArea.heightMin + st::notifyBorderWidth } else { 0. }
    }

    fn progress(&self, since: Instant) -> f32 {
        if !self.animate {
            return 1.;
        }
        (since.elapsed().as_secs_f32() * 1000. / st::notifyFastAnim as f32).min(1.)
    }

    fn position(&self) -> f32 {
        self.from + (self.target - self.from) * self.progress(self.shifted)
    }

    fn place(&mut self, window: &Window) {
        let position = self.position();
        if self.last_position == Some(position) {
            return;
        }
        self.last_position = Some(position);
        let Some(handle) = main_menu::handle(window) else { return };
        let hwnd = HWND(handle as _);
        let pixels = |n| (f32::from(px(n)) * window.scale_factor()).round() as i32;
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return;
            }
            let right = info.rcWork.right - pixels(st::notifyDeltaX);
            let bottom = info.rcWork.bottom - pixels(position);
            let (w, h) = (pixels(st::notifyWidth), pixels(self.height()));
            let mut outer = RECT::default();
            let mut inner = RECT::default();
            let mut origin = POINT::default();
            if GetWindowRect(hwnd, &mut outer).is_err()
                || GetClientRect(hwnd, &mut inner).is_err()
                || !ClientToScreen(hwnd, &mut origin).as_bool()
            {
                return;
            }
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                right - w - (origin.x - outer.left),
                bottom - h - (origin.y - outer.top),
                w + outer.right - outer.left - inner.right,
                h + outer.bottom - outer.top - inner.bottom,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            );
        }
    }

    fn arrange(&self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        gpui::App::defer(cx, move |cx| {
            let _ = owner.update(cx, |v, cx| v.notifications.arrange(cx));
        });
    }

    fn hold(&self, held: bool, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        gpui::App::defer(cx, move |cx| {
            let _ = owner.update(cx, |v, cx| v.notifications.hold(held, cx));
        });
    }

    /// Looks once more a little later.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.ticking, true) {
            return;
        }
        cx.spawn(async move |card, cx| {
            cx.background_executor().timer(CHECK).await;
            let _ = card.update(cx, |card, cx| {
                card.ticking = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.remove_window();
        self.arrange(cx);
    }

    fn open(&self, window: &mut Window, cx: &mut Context<Self>) {
        let n = &self.notice;
        let _ = self.owner.update(cx, |v, cx| {
            if v.settings {
                v.close_settings(cx);
            }
            v.session.close_mine();
            v.cancel_edit(cx);
            v.open_chat(n.chat, n.topic, cx);
            if let Some(handle) = v.handle {
                let hwnd = HWND(handle as _);
                unsafe {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    } else {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                    }
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        });
        self.close(window, cx);
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let n = &self.notice;
        if self
            .owner
            .update(cx, |v, cx| {
                let sent = v.session.notification_reply(n.chat, n.topic, n.id, &self.answer);
                v.flush_requests(cx);
                sent
            })
            .unwrap_or(false)
        {
            self.dismiss(cx);
        }
    }

    fn dismiss(&self, cx: &mut Context<Self>) {
        let owner = self.owner.clone();
        let id = (self.notice.chat, self.notice.id);
        gpui::App::defer(cx, move |cx| {
            let _ = owner.update(cx, |v, cx| {
                v.notifications.cards.retain(|handle| {
                    let Ok(card) = handle.read(cx) else { return false };
                    if (card.notice.chat, card.notice.id) != id {
                        return true;
                    }
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                    false
                });
                v.notifications.arrange(cx);
                v.notifications.hold(false, cx);
            });
        });
    }

    fn answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = self.hint;
        let field = cx.new(|cx| ShortField::new(hint, None, cx));
        field.read(cx).focus(window);
        cx.subscribe(&field, |card, _, event, cx| match event {
            FieldEvent::Changed(text) => card.answer = text.clone(),
            FieldEvent::Escape => card.dismiss(cx),
            FieldEvent::Submit(text) => {
                card.answer = text.clone();
                card.send(cx);
            }
        })
        .detach();
        self.field = Some(field);
        self.hold(true, cx);
        self.arrange(cx);
        cx.notify();
    }
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = &self.notice;
        let photo = self
            .owner
            .read_with(cx, |v, _| {
                v.session.dialogs.get(&n.chat).map(|d| visuals::avatar(n.chat, d, st::notifyPhotoSize))
            })
            .ok()
            .flatten();
        if photo.is_none() {
            window.remove_window();
        }
        if !self.held && self.hides.is_none() && last_input() != self.input {
            self.hides = Some(Instant::now() + Duration::from_millis(st::notifyWaitLongHide as u64));
        }
        let gone = self.hides.filter(|_| !self.held).map_or(Duration::ZERO, |hides| hides.elapsed());
        let gone = (gone.as_secs_f32() * 1000. / st::notifySlowHide as f32).min(1.);
        let fade = if self.animate { (1. - gone * gone).sqrt() } else { 1. };
        let over = self.over.map_or(0., |since| {
            let part = since.elapsed().as_secs_f32() * 1000. / st::notifyActionsDuration as f32;
            if self.animate { part.min(1.) } else { 1. }
        });
        let moves = self.progress(self.shifted) < 1. || self.progress(self.created) < 1.;
        if gone >= 1. {
            self.close(window, cx);
        } else if moves || (gone > 0. && self.animate) || (over > 0. || self.over.is_some()) && over < 1. {
            self.place(window);
            window.request_animation_frame();
        } else {
            self.place(window);
            if !self.held {
                self.tick(cx);
            }
        }
        let n = &self.notice;
        let pos = st::notifyPhotoPos;
        let left = pos.x + st::notifyPhotoSize + st::notifyTextLeft;
        let right = st::notifyClosePos.x + st::notifyClose.width;
        let action = self.field.is_none() && n.can_reply && self.over.is_some();
        let main = div()
            .id("notification")
            .relative()
            .flex_shrink_0()
            .w(px(st::notifyWidth))
            .h(px(st::notifyMinHeight))
            .cursor_pointer()
            .on_hover(cx.listener(|v, over: &bool, _, cx| {
                v.over = over.then(Instant::now);
                v.hold(*over, cx);
                cx.notify();
            }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(|v, _, window, cx| v.close(window, cx)))
            .on_click(cx.listener(|v, _, window, cx| v.open(window, cx)))
            .child(div().absolute().left(px(pos.x)).top(px(pos.y)).children(photo))
            .child(
                line(st::semiboldFont)
                    .absolute()
                    .flex()
                    .left(px(left))
                    .right(px(right))
                    .top(px(st::notifyTextTop))
                    .text_color(color(st::dialogsNameFg))
                    .child(elided(n.title.clone()))
                    .child(
                        line(st::dialogsDateFont)
                            .flex_shrink_0()
                            .ml(px(st::dialogsDateSkip))
                            .text_color(color(st::dialogsDateFg))
                            .child(n.time.clone()),
                    ),
            )
            .child(
                line(st::dialogsTextFont)
                    .absolute()
                    .flex()
                    .left(px(left))
                    .right(px(pos.x))
                    .top(px(st::notifyItemTop + height(st::semiboldFont)))
                    .text_color(color(st::dialogsTextFg))
                    .child(emoji::elided(&n.body)),
            )
            .child(div().absolute().right(px(st::notifyClosePos.x)).top(px(st::notifyClosePos.y)).child(
                icon_button("notification-close", st::notifyClose).on_click(cx.listener(|v, _, window, cx| {
                    cx.stop_propagation();
                    v.close(window, cx);
                })),
            ))
            .when(action, |s| {
                s.child(
                    popups::box_button("answer", self.reply.into(), st::defaultBoxButton)
                        .absolute()
                        .right(px(st::notifyBorderWidth))
                        .top(px(st::notifyMinHeight - st::defaultBoxButton.height - st::notifyBorderWidth))
                        .bg(color(st::notificationBg))
                        .opacity(over)
                        .on_click(cx.listener(|v, _, window, cx| {
                            cx.stop_propagation();
                            v.answer(window, cx);
                        })),
                )
            });
        div()
            .w(px(st::notifyWidth))
            .h(px(self.height()))
            .overflow_hidden()
            .relative()
            .flex()
            .flex_col()
            .font_family(FAMILY)
            .opacity(fade * self.progress(self.created))
            .bg(color(st::notificationBg))
            .child(main)
            .children(self.field.clone().map(|field| {
                div()
                    .flex()
                    .items_center()
                    .h(px(st::notifyReplyArea.heightMin))
                    .border_t(px(st::notifyBorderWidth))
                    .border_color(color(st::notifyBorder))
                    .pl(px(st::notifyReplyArea.textMargins.left))
                    .child(div().flex_1().min_w_0().child(field))
                    .child(
                        icon_button("reply-send", st::notifySendReply).on_click(cx.listener(|v, _, _, cx| v.send(cx))),
                    )
            }))
            .child(div().absolute().inset_0().border(px(st::notifyBorderWidth)).border_color(color(st::notifyBorder)))
    }
}

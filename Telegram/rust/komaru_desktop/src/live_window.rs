mod input;

use gpui::{
    Context, Div, FocusHandle, IntoElement, ListAlignment, ListState, Render, Window, div, list,
    prelude::*, px, rgb,
};
use input::Editor;
use komaru_desktop::telegram::{Connection, Session, Stage};
use std::sync::Arc;
use std::time::Duration;

pub struct LiveWindow {
    connection: Connection,
    session: Session,
    editor: Editor,
    drafts: std::collections::HashMap<i64, Editor>,
    search_mode: bool,
    focus: FocusHandle,
    chats: ListState,
    messages: ListState,
    visible: Vec<Arc<komaru_desktop::telegram::Row>>,
    confirm_logout: bool,
}

impl LiveWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let connection = Connection::start();
        let events = connection.events();
        cx.spawn(async move |view, cx| {
            while let Ok(first) = events.recv().await {
                cx.background_executor()
                    .timer(Duration::from_millis(12))
                    .await;
                let batch = std::iter::once(first)
                    .chain(std::iter::from_fn(|| events.try_recv().ok()))
                    .take(128);
                if view
                    .update(cx, |window, cx| window.apply_events(batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            connection,
            session: Session::default(),
            editor: Editor::default(),
            drafts: Default::default(),
            search_mode: false,
            focus,
            chats: ListState::new(0, ListAlignment::Top, px(120.0)),
            messages: ListState::new(0, ListAlignment::Bottom, px(240.0)),
            visible: Vec::new(),
            confirm_logout: false,
        }
    }

    fn apply_events(
        &mut self,
        events: impl Iterator<Item = Result<serde_json::Value, &'static str>>,
        cx: &mut Context<Self>,
    ) {
        let stage = self.session.stage;
        let mut changed = false;
        for result in events {
            match result {
                Ok(event) => changed |= self.session.apply(&event),
                Err(message) => {
                    self.session.stage = Stage::Unsupported;
                    self.session.error = Some(message.into());
                    changed = true;
                }
            }
        }
        if stage != self.session.stage {
            self.editor = Editor::default();
            self.confirm_logout = false;
            self.search_mode = false;
            self.drafts.clear();
        }
        if changed {
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        for request in self.session.take_requests() {
            if let Err(message) = self.connection.send(request) {
                self.session.error = Some(message.into());
                self.session.busy = false;
                break;
            }
        }
        let count = self.session.order.len();
        let old = self.chats.item_count();
        if count != old {
            self.chats
                .splice(old.min(count)..old, count.saturating_sub(old));
        }
        let rows = &self.session.history.rows;
        let prefix = self
            .visible
            .iter()
            .zip(rows.values())
            .take_while(|(a, b)| Arc::ptr_eq(a, b))
            .count();
        if prefix != rows.len() || prefix != self.visible.len() {
            let suffix = self
                .visible
                .iter()
                .rev()
                .zip(rows.values().rev())
                .take(self.visible.len().min(rows.len()) - prefix)
                .take_while(|(a, b)| Arc::ptr_eq(a, b))
                .count();
            let top = self.messages.logical_scroll_top();
            let anchor = self.visible.get(top.item_ix).map(|row| row.id);
            self.messages.splice(
                prefix..self.visible.len() - suffix,
                rows.len() - prefix - suffix,
            );
            if let Some(id) = anchor
                && let Some(item_ix) = rows.keys().position(|&key| key == id)
            {
                self.messages.scroll_to(gpui::ListOffset { item_ix, ..top });
            }
            self.visible = rows.values().cloned().collect();
        }
        cx.notify();
    }

    fn save_draft(&mut self) {
        if !self.search_mode && self.session.history.chat != 0 && !self.editor.value.is_empty() {
            self.drafts
                .insert(self.session.history.chat, std::mem::take(&mut self.editor));
        }
    }

    fn toggle_search(&mut self, cx: &mut Context<Self>) {
        if self.search_mode {
            self.editor = self
                .drafts
                .remove(&self.session.history.chat)
                .unwrap_or_default();
            self.session.search("");
        } else {
            self.save_draft();
            self.editor = Editor::default();
        }
        self.search_mode = !self.search_mode;
        self.chats.reset(0);
        self.refresh(cx);
    }

    fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.search_mode {
            self.toggle_search(cx);
        }
        if self.session.history.chat != id {
            self.save_draft();
            self.editor = self.drafts.remove(&id).unwrap_or_default();
            self.messages.reset(0);
            self.visible.clear();
            self.session.select(id);
            self.refresh(cx);
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.search_mode {
            self.session.search(&self.editor.value);
            self.chats.reset(0);
        } else if self.session.submit(&self.editor.value) {
            self.editor = Editor::default();
        }
        self.refresh(cx);
    }

    fn auth(&self, cx: &mut Context<Self>) -> Div {
        let stage = self.session.stage;
        let mut form = div()
            .w(px(420.))
            .flex()
            .flex_col()
            .gap_3()
            .p_6()
            .rounded_xl()
            .bg(rgb(0x202938))
            .child(div().text_xl().child("Вход в Telegram"));
        if stage != Stage::Unsupported || self.session.error.is_none() {
            form = form.child(stage.prompt());
        }
        if matches!(
            stage,
            Stage::Phone | Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password
        ) {
            form = form.child(div().flex().child(self.input(cx))).child(
                button(
                    "submit",
                    if self.session.busy {
                        "Проверяем…"
                    } else {
                        "Продолжить"
                    },
                )
                .on_click(cx.listener(|view, _, _, cx| view.submit(cx))),
            );
        }
        if stage == Stage::Phone && !self.session.busy {
            form = form.child(button("qr", "Войти по QR-коду").on_click(cx.listener(
                |view, _, _, cx| {
                    view.session.qr_login();
                    view.editor = Editor::default();
                    view.refresh(cx);
                },
            )));
        }
        if stage == Stage::Qr {
            form = form.child(qr_code(self.session.qr_link.as_deref()));
        }
        if self.session.resend_at.is_some() && !self.session.busy {
            form = form.child(
                button("resend", "Отправить код ещё раз").on_click(cx.listener(
                    |view, _, _, cx| {
                        view.session.resend();
                        view.refresh(cx);
                    },
                )),
            );
        }
        if let Some(message) = &self.session.error {
            form = form.child(div().text_color(rgb(0xffad98)).child(message.clone()));
        }
        div()
            .flex()
            .flex_1()
            .justify_center()
            .items_center()
            .child(form)
    }

    fn dialogs(&self, cx: &mut Context<Self>) -> Div {
        let view = cx.weak_entity();
        let items = list(self.chats.clone(), move |index, _, cx| {
            let weak = view.clone();
            view.read_with(cx, |shell, _| {
                let s = &shell.session;
                let Some(&id) = s.order.get(index) else {
                    return div().into_any_element();
                };
                let d = &s.dialogs[&id];
                let mut title = div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .child(div().truncate().child(d.title.clone()));
                if d.unread > 0 {
                    title = title.child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9fc6ff))
                            .child(d.unread.to_string()),
                    );
                }
                div()
                    .id(("chat", index))
                    .px_3()
                    .py_2()
                    .mx_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(if id == s.history.chat {
                        0x30456a
                    } else {
                        0x1a202a
                    }))
                    .hover(|style| style.bg(rgb(0x273650)))
                    .child(title)
                    .child(div().text_sm().truncate().text_color(rgb(0xafbdd0)).child(
                        if d.preview.is_empty() {
                            "—".to_owned()
                        } else {
                            d.preview.clone()
                        },
                    ))
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |shell, cx| shell.select(id, cx));
                    })
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        });
        let mut panel = div()
            .flex()
            .flex_col()
            .w(px(285.))
            .flex_shrink_0()
            .bg(rgb(0x1a202a))
            .gap_2()
            .py_2()
            .child(
                button(
                    "search",
                    if self.search_mode {
                        "Отменить поиск"
                    } else {
                        "Поиск чатов"
                    },
                )
                .on_click(cx.listener(|shell, _, _, cx| shell.toggle_search(cx))),
            );
        if self.search_mode {
            panel = panel
                .child(div().flex().px_2().child(self.input(cx)))
                .child(
                    button("find", "Найти")
                        .on_click(cx.listener(|shell, _, _, cx| shell.submit(cx))),
                );
        } else {
            panel = panel.child(
                button(
                    "list",
                    if self.session.archived {
                        "← Все чаты"
                    } else {
                        "Архив"
                    },
                )
                .on_click(cx.listener(|shell, _, _, cx| {
                    shell.session.switch_list();
                    shell.chats.reset(0);
                    shell.refresh(cx);
                })),
            );
        }
        panel = panel.child(div().flex().flex_1().min_h_0().child(items.size_full()));
        if self.session.searching {
            panel = panel.child("Ищем чаты…");
        } else if !self.search_mode && self.session.more_available() {
            panel = panel.child(button("more", "Загрузить ещё чаты").on_click(cx.listener(
                |shell, _, _, cx| {
                    shell.session.load_more();
                    shell.refresh(cx);
                },
            )));
        } else if self.session.order.is_empty() {
            panel = panel.child("Нет чатов для отображения");
        }
        panel
    }

    fn history(&self, cx: &mut Context<Self>) -> Div {
        let h = &self.session.history;
        let Some(chat) = self.session.dialogs.get(&h.chat) else {
            return div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child("Выберите чат");
        };
        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .py_2()
            .bg(rgb(0x202938))
            .child(div().truncate().child(chat.title.clone()));
        if h.loading {
            header = header.child("Загрузка…");
        } else if !h.end {
            header = header.child(button("older", "Показать раньше").on_click(cx.listener(
                |shell, _, _, cx| {
                    shell.session.older();
                    shell.refresh(cx);
                },
            )));
        }
        if h.has_newer {
            if !h.loading {
                header = header.child(button("newer", "Позже").on_click(cx.listener(
                    |shell, _, _, cx| {
                        shell.session.newer();
                        shell.refresh(cx);
                    },
                )));
            }
            header = header.child(button("latest", "К новым").on_click(cx.listener(
                |shell, _, _, cx| {
                    shell.session.latest();
                    shell.messages.reset(0);
                    shell.visible.clear();
                    shell.refresh(cx);
                },
            )));
        }
        let view = cx.weak_entity();
        let messages = list(self.messages.clone(), move |index, _, cx| {
            view.read_with(cx, |shell, _| {
                let Some(row) = shell.visible.get(index) else {
                    return div();
                };
                let sender = if row.outgoing {
                    Some("Вы")
                } else {
                    row.user
                        .and_then(|id| shell.session.users.get(&id).map(String::as_str))
                        .or_else(|| {
                            row.sender_chat.and_then(|id| {
                                shell.session.dialogs.get(&id).map(|d| d.title.as_str())
                            })
                        })
                };
                let mut bubble = div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(if row.outgoing { 0x29466a } else { 0x273141 }));
                if let Some(name) = sender {
                    bubble = bubble.child(
                        div()
                            .text_sm()
                            .text_color(rgb(0xa6c8ff))
                            .child(name.to_owned()),
                    );
                }
                div()
                    .px_4()
                    .py_1()
                    .child(bubble.child(row.body.clone()).child(
                        div().text_xs().text_color(rgb(0xafbdd0)).child(format!(
                            "{}  {}",
                            local_date(row.timestamp),
                            row.status
                        )),
                    ))
            })
            .unwrap_or_else(|_| div())
            .into_any_element()
        });
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(header)
            .child(div().flex().flex_1().min_h_0().child(messages.size_full()));
        if self.search_mode {
            return panel;
        }
        panel.child(
            div()
                .flex()
                .gap_2()
                .p_3()
                .items_center()
                .child(self.input(cx))
                .child(
                    button("send", "Отправить")
                        .on_click(cx.listener(|view, _, _, cx| view.submit(cx))),
                ),
        )
    }
}

impl Render for LiveWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .bg(rgb(0x171b23))
            .text_color(rgb(0xe5ebf5));
        if self.session.stage != Stage::Ready {
            return root.child(self.auth(cx));
        }
        let mut toolbar = div()
            .px_4()
            .py_2()
            .flex()
            .gap_3()
            .items_center()
            .justify_between()
            .child(format!("KomaruGram    {}", self.session.connection));
        if self.confirm_logout {
            toolbar = toolbar.child(button("cancel", "Отмена").on_click(cx.listener(
                |view, _, _, cx| {
                    view.confirm_logout = false;
                    cx.notify();
                },
            )));
        }
        toolbar = toolbar.child(
            button(
                "logout",
                if self.confirm_logout {
                    "Завершить сеанс"
                } else {
                    "Выйти"
                },
            )
            .on_click(cx.listener(|view, _, _, cx| {
                if view.confirm_logout {
                    view.session.logout();
                }
                view.confirm_logout = !view.confirm_logout;
                view.refresh(cx);
            })),
        );
        root = root.child(toolbar);
        if let Some(error) = &self.session.error {
            root = root.child(div().px_4().text_color(rgb(0xffad98)).child(error.clone()));
        }
        root.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(self.dialogs(cx))
                .child(self.history(cx)),
        )
    }
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .px_3()
        .py_2()
        .rounded_md()
        .flex_shrink_0()
        .bg(rgb(0x30456a))
        .hover(|s| s.bg(rgb(0x3e5988)))
        .child(label)
}

fn local_date(timestamp: i64) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = (timestamp.clamp(0, i32::MAX as i64) as u64 + 11644473600) * 10000000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    if unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    } {
        format!(
            "{:02}.{:02}.{}  {:02}:{:02}",
            local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute
        )
    } else {
        String::new()
    }
}

fn qr_code(link: Option<&str>) -> Div {
    use gpui::{Bounds, canvas, fill, point, size};
    let Some(qr) = link.and_then(|link| qrcode::QrCode::new(link).ok()) else {
        return div().child("Не удалось получить QR-код");
    };
    let width = qr.width();
    let module = px((232.0 / (width + 8) as f32).floor().max(1.0));
    let side = module * (width + 8) as f32;
    div().flex().justify_center().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.paint_quad(fill(bounds, rgb(0xffffff)));
                for y in 0..width {
                    for x in 0..width {
                        if qr[(x, y)] == qrcode::Color::Dark {
                            let origin = bounds.origin
                                + point(module * (x + 4) as f32, module * (y + 4) as f32);
                            window.paint_quad(fill(
                                Bounds::new(origin, size(module, module)),
                                rgb(0x000000),
                            ));
                        }
                    }
                }
            },
        )
        .w(side)
        .h(side),
    )
}

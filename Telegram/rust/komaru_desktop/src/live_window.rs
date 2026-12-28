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
    choosing_country: bool,
    selected_country: Option<usize>,
    badges: crate::peer_name::Badges,
}

impl LiveWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        let connection = Connection::start();
        cx.spawn(async move |view, cx| {
            loop {
                for developers in [true, false] {
                    let result = cx
                        .background_executor()
                        .spawn(async move { komaru_desktop::badges::fetch(developers) })
                        .await;
                    if view
                        .update(cx, |shell, cx| {
                            if let Some(list) = result {
                                let slot = if developers {
                                    &mut shell.badges.developers
                                } else {
                                    &mut shell.badges.supporters
                                };
                                if *slot != list {
                                    *slot = list;
                                    cx.notify();
                                }
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_secs(600))
                    .await;
                if view.upgrade().is_none() {
                    return;
                }
            }
        })
        .detach();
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
            choosing_country: false,
            selected_country: None,
            badges: Default::default(),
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
            self.choosing_country = false;
            self.selected_country = None;
            self.session.request_countries();
        }
        if changed {
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        for request in self.session.take_requests() {
            if request["@extra"]["kind"] == "auth"
                && let Some(seq) = request["@extra"]["seq"].as_u64()
            {
                cx.spawn(async move |view, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(30))
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        if view.session.expire_auth(seq) {
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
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
        } else if self.session.submit(&self.editor.value) && self.session.stage == Stage::Ready {
            self.editor = Editor::default();
        }
        self.refresh(cx);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.choosing_country {
            self.choosing_country = false;
        } else {
            self.session.back_to_phone();
            self.editor = Editor::default();
        }
        self.refresh(cx);
    }

    fn countries(&self, cx: &mut Context<Self>) -> Div {
        let rows = self
            .session
            .countries
            .iter()
            .enumerate()
            .map(|(i, country)| {
                div()
                    .id(("country", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .px_2()
                    .py_2()
                    .hover(|s| s.bg(rgb(0x232e3c)))
                    .child(div().truncate().child(country.name.clone()))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(rgb(0x6ab3f3))
                            .child(format!("+{}", country.code)),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        let Some(country) = view.session.countries.get(i) else {
                            return;
                        };
                        let digits = view
                            .editor
                            .value
                            .chars()
                            .filter(char::is_ascii_digit)
                            .collect::<String>();
                        let rest = view
                            .phone_country()
                            .and_then(|c| digits.strip_prefix(&c.code))
                            .unwrap_or(&digits);
                        let number = format!("+{} {}", country.code, rest);
                        view.selected_country = Some(i);
                        view.editor = Editor::default();
                        view.editor.replace(None, &number, false);
                        view.choosing_country = false;
                        view.session.error = None;
                        cx.notify();
                    }))
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_xl().child("Выберите страну"))
            .child(
                div()
                    .id("country-list")
                    .overflow_y_scroll()
                    .h(px(300.))
                    .children(rows),
            )
            .child(
                auth_link("cancel", "Назад").on_click(cx.listener(|view, _, _, cx| view.back(cx))),
            )
    }

    fn phone_country(&self) -> Option<&komaru_desktop::telegram::Country> {
        let digits = self
            .editor
            .value
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>();
        self.session
            .countries
            .iter()
            .enumerate()
            .filter(|(_, c)| digits.starts_with(&c.code))
            .max_by_key(|(i, c)| {
                (
                    c.code.len(),
                    Some(*i) == self.selected_country,
                    std::cmp::Reverse(*i),
                )
            })
            .map(|(_, c)| c)
    }

    fn auth(&self, cx: &mut Context<Self>) -> Div {
        let stage = self.session.stage;
        let busy = self.session.busy;
        let outer = div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(0x17212b))
            .px_4();
        let mut form = div().flex().flex_col().w(px(302.)).gap_4();
        if self.choosing_country {
            return outer.child(form.child(self.countries(cx)));
        }
        let title = match stage {
            Stage::Phone => "Ваш номер телефона",
            Stage::Qr => "Вход по QR-коду",
            Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password => stage.prompt(),
            _ => "KomaruGram",
        };
        if stage == Stage::Qr {
            form = form.child(qr_code(self.session.qr_link.as_deref()));
        }
        form = form.child(
            div()
                .text_center()
                .text_xl()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        );
        if title != stage.prompt() && (stage != Stage::Unsupported || self.session.error.is_none())
        {
            let hint = if stage == Stage::Phone {
                "Выберите страну и введите свой номер телефона."
            } else {
                stage.prompt()
            };
            form = form.child(
                div()
                    .text_center()
                    .text_color(rgb(0x8eabbf))
                    .text_sm()
                    .child(hint),
            );
        }
        if stage == Stage::Phone && !self.session.countries.is_empty() {
            let name = self
                .phone_country()
                .map(|c| c.name.as_str())
                .unwrap_or("Выберите страну");
            form = form.child(
                div()
                    .id("country")
                    .flex()
                    .justify_between()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(0x435665))
                    .child(div().truncate().child(name.to_owned()))
                    .child("⌄")
                    .when(!busy, |s| {
                        s.cursor_pointer().on_click(cx.listener(|view, _, _, cx| {
                            view.choosing_country = true;
                            cx.notify();
                        }))
                    }),
            );
        }
        if matches!(
            stage,
            Stage::Phone | Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password
        ) {
            form = form.child(div().flex().child(self.input(cx)));
            form = form.child(
                div()
                    .id("submit")
                    .h(px(44.))
                    .rounded_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .bg(rgb(0x5288c1))
                    .when(!busy, |s| {
                        s.cursor_pointer()
                            .hover(|s| s.bg(rgb(0x5b96d0)))
                            .on_click(cx.listener(|view, _, _, cx| view.submit(cx)))
                    })
                    .child(if busy {
                        "Проверяем…"
                    } else {
                        "Далее"
                    }),
            );
        }
        if let Some(message) = &self.session.error {
            form = form.child(
                div()
                    .text_center()
                    .text_sm()
                    .text_color(rgb(0xffad98))
                    .child(message.clone()),
            );
        }
        if !busy {
            if stage == Stage::Phone {
                form = form.child(auth_link("qr", "Войти по QR-коду").on_click(cx.listener(
                    |view, _, _, cx| {
                        view.session.qr_login();
                        view.refresh(cx);
                    },
                )));
            }
            if self.session.resend_at.is_some() {
                form = form.child(auth_link("resend", "Отправить код ещё раз").on_click(
                    cx.listener(|view, _, _, cx| {
                        view.session.resend();
                        view.refresh(cx);
                    }),
                ));
            }
            if matches!(
                stage,
                Stage::Qr | Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password
            ) {
                form = form.child(
                    auth_link("phone", "Войти по номеру телефона")
                        .on_click(cx.listener(|view, _, _, cx| view.back(cx))),
                );
            }
        }
        outer.child(form)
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
                    .child(
                        shell
                            .badges
                            .name(("dialog-name", id as usize), &d.title, d.peer_id),
                    );
                if d.unread > 0 {
                    title = title.child(
                        div()
                            .flex_shrink_0()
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
            .gap_2()
            .child(
                self.badges
                    .name(("header-name", h.chat as usize), &chat.title, chat.peer_id),
            );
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
                    let peer = if row.outgoing {
                        None
                    } else {
                        row.user.or_else(|| {
                            row.sender_chat
                                .and_then(|id| shell.session.dialogs.get(&id)?.peer_id)
                        })
                    };
                    bubble = bubble.child(
                        shell
                            .badges
                            .name(("sender-name", row.id as usize), name, peer)
                            .text_sm()
                            .text_color(rgb(0xa6c8ff)),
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

fn auth_link(id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .text_center()
        .text_color(rgb(0x6ab3f3))
        .cursor_pointer()
        .hover(|s| s.underline())
        .child(label)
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

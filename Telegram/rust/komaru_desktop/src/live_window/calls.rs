use super::visuals::*;
use super::*;
use gpui::FontWeight;

use komaru_desktop::telegram::{
    calls::{Notice, Phase},
    rtc::Endpoint,
};

impl LiveWindow {
    pub(super) fn call_panel(&self, cx: &mut Context<Self>) -> Div {
        let log = &self.session.calls;
        let mut panel = div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .h(px(HEADER))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .child(
                        action("calls-back", "back").on_click(cx.listener(|v, _, _, cx| {
                            v.session.call_log(false, false);
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.preferences.text("Звонки", "Calls")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .pb_3()
                    .children(
                        [
                            ("all-calls", self.preferences.text("Все", "All"), false),
                            (
                                "missed-calls",
                                self.preferences.text("Пропущенные", "Missed"),
                                true,
                            ),
                        ]
                        .map(|(id, label, missed)| {
                            auth_link(id, label)
                                .text_color(rgb(if missed == log.missed { colors::accent() } else { colors::muted() }))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.session.call_log(true, missed);
                                    v.refresh(cx);
                                }))
                        }),
                    ),
            );
        let weak = cx.weak_entity();
        if !log.rows.is_empty() {
            panel = panel.child(
                gpui::uniform_list(
                    ("call-list", log.missed as usize),
                    log.rows.len(),
                    move |range, _, cx| {
                        weak.read_with(cx, |v, _| {
                            range
                                .filter_map(|index| {
                                    let entry = v.session.calls.rows.get(index)?;
                                    let id = entry.chat;
                                    let chat = v.session.dialogs.get(&id);
                                    let name = chat
                                        .map(|d| d.title.clone())
                                        .or_else(|| v.session.users.get(&id).cloned())
                                        .unwrap_or_else(|| id.to_string());
                                    let handle = weak.clone();
                                    Some(
                                        div()
                                            .id(("call", index))
                                            .px_3()
                                            .h(px(74.))
                                            .flex()
                                            .gap_3()
                                            .items_center()
                                            .when(chat.is_some(), |s| {
                                                s.cursor_pointer().hover(|s| s.bg(rgb(colors::hover())))
                                            })
                                            .child(icon(
                                                "phone",
                                                20.,
                                                if entry.missed && !entry.outgoing {
                                                    0xef7777
                                                } else {
                                                    colors::accent()
                                                },
                                            ))
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .flex_1()
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .child(name),
                                                    )
                                                    .child(
                                                        div().text_size(px(13.)).truncate().child(
                                                            format!(
                                                                "{} {}",
                                                                if entry.outgoing {
                                                                    "↗"
                                                                } else {
                                                                    "↙"
                                                                },
                                                                if v.preferences.english {
                                                                    &entry.english_title
                                                                } else {
                                                                    &entry.title
                                                                }
                                                            ),
                                                        ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.))
                                                            .text_color(rgb(colors::muted()))
                                                            .child(local_date(entry.date)),
                                                    ),
                                            )
                                            .on_click(move |_, _, cx| {
                                                let _ = handle.update(cx, |v, cx| {
                                                    if v.session.dialogs.contains_key(&id) {
                                                        v.session.call_log(false, false);
                                                        v.select(id, cx);
                                                    }
                                                });
                                            }),
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                    },
                )
                .flex_1()
                .min_h_0(),
            );
        }
        if log.loading {
            panel.child(
                div()
                    .py_3()
                    .text_center()
                    .text_color(rgb(colors::muted()))
                    .child(self.preferences.text("Загрузка…", "Loading…")),
            )
        } else if log.failed || !log.offset.is_empty() {
            panel.child(
                auth_link(
                    "more-calls",
                    if log.failed {
                        self.preferences.text("Повторить запрос", "Retry")
                    } else {
                        self.preferences.text("Показать ещё", "Show more")
                    },
                )
                .py_3()
                .on_click(cx.listener(|v, _, _, cx| {
                    v.session.more_calls();
                    v.refresh(cx);
                })),
            )
        } else if log.rows.is_empty() {
            panel.child(
                div()
                    .text_center()
                    .py_3()
                    .text_color(rgb(colors::muted()))
                    .child(self.preferences.text("Нет звонков", "No calls")),
            )
        } else {
            panel
        }
    }
}

pub(super) struct Ringtone;
impl Drop for Ringtone {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Media::Audio::PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
        }
    }
}

pub(super) struct CallView {
    ticket: u64,
    engine: Endpoint,
    frame: Option<Arc<gpui::RenderImage>>,
}

impl LiveWindow {
    fn drop_call(&mut self) {
        if let Some(view) = self.call.take()
            && let Some(frame) = view.frame
        {
            widgets::bury(frame);
        }
    }

    pub(super) fn sync_ringtone(&mut self) {
        use windows_sys::Win32::Media::Audio::{
            PlaySoundW, SND_ALIAS, SND_ASYNC, SND_LOOP, SND_NODEFAULT,
        };
        if self.connection.is_none()
            || self.preferences.silent_calls
            || self.session.active.is_some()
            || self.session.stage != Stage::Ready
            || !self.session.incoming.is_some_and(|c| !c.declining)
        {
            self.ringtone = None;
        } else if self.ringtone.is_none() {
            unsafe {
                PlaySoundW(
                    windows_sys::core::w!("Notification.Looping.Call"),
                    std::ptr::null_mut(),
                    SND_ALIAS | SND_ASYNC | SND_LOOP | SND_NODEFAULT,
                );
            }
            self.ringtone = Some(Ringtone);
        }
    }

    pub(super) fn sync_call(&mut self, cx: &mut Context<Self>) {
        self.sync_ringtone();
        let Some(ticket) = self
            .session
            .active
            .as_ref()
            .map(|c| c.state().ticket)
            .filter(|_| self.connection.is_some() && self.session.stage == Stage::Ready)
        else {
            self.drop_call();
            return;
        };
        if self.call.as_ref().is_none_or(|v| v.ticket != ticket) {
            self.drop_call();
            let engine = Endpoint::start(
                self.session
                    .active
                    .as_ref()
                    .is_some_and(|c| c.state().video),
            );
            let events = engine.events.clone();
            let pictures = engine.pictures.clone();
            self.call = Some(CallView {
                ticket,
                engine,
                frame: None,
            });
            cx.spawn(async move |view, cx| {
                loop {
                    let event = events.recv().await;
                    let closed = event.is_err();
                    if view
                        .update(cx, |v, cx| {
                            if v.call.as_ref().is_none_or(|call| call.ticket != ticket) {
                                return false;
                            }
                            v.session.notice(
                                ticket,
                                event.unwrap_or(Notice::Failed("WebRTC остановлен")),
                            );
                            v.refresh(cx);
                            true
                        })
                        .ok()
                        != Some(true)
                        || closed
                    {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn(async move |view, cx| {
                while let Ok(p) = pictures.recv().await {
                    let Some(data) = image::RgbaImage::from_raw(p.width, p.height, p.pixels) else {
                        continue;
                    };
                    if view
                        .update(cx, |v, cx| {
                            let Some(call) = v.call.as_mut().filter(|c| c.ticket == ticket) else {
                                return false;
                            };
                            if v.session
                                .active
                                .as_ref()
                                .is_some_and(|c| c.state().remote_hidden)
                            {
                                return true;
                            }
                            let frame = Arc::new(gpui::RenderImage::new([image::Frame::new(data)]));
                            if let Some(old) = call.frame.replace(frame) {
                                widgets::bury(old);
                            }
                            cx.notify();
                            true
                        })
                        .ok()
                        != Some(true)
                    {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if view
                        .update(cx, |v, cx| {
                            if v.call.as_ref().is_none_or(|call| call.ticket != ticket) {
                                return false;
                            }
                            v.session.tick_call(ticket);
                            if v.session.active.is_none() {
                                v.refresh(cx);
                            } else {
                                cx.notify();
                            }
                            true
                        })
                        .ok()
                        != Some(true)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        if self
            .session
            .active
            .as_ref()
            .is_some_and(|c| c.state().remote_hidden)
            && let Some(frame) = self.call.as_mut().and_then(|call| call.frame.take())
        {
            widgets::bury(frame);
        }
        let Some(call) = &self.call else {
            return;
        };
        if let Some(active) = &mut self.session.active
            && active
                .take_commands()
                .into_iter()
                .any(|cmd| !call.engine.send(cmd))
        {
            self.session
                .hangup(ticket, Some("Не удалось передать данные WebRTC"));
            self.flush_requests(cx);
            self.drop_call();
        }
    }

    pub(super) fn dial_peer(
        &mut self,
        user: i64,
        video: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connection.is_none() || !self.session.can_dial(user) {
            return;
        }
        let Some(dialog) = self.session.dialogs.get(&self.session.history.chat) else {
            return;
        };
        let question = format!(
            "{} · {}",
            if video {
                self.preferences.text("Видеозвонок", "Video Call")
            } else {
                self.preferences.text("Аудиозвонок", "Voice Call")
            },
            dialog.title
        );
        let devices = match (cfg!(feature = "synthetic-calls"), video) {
            (true, true) => self.preferences.text(
                "Тестовый звонок с тоном и движущейся таблицей. Микрофон и камера выключены.",
                "Test call with a tone and moving pattern. The microphone and camera stay off.",
            ),
            (true, false) => self.preferences.text(
                "Тестовый звонок с тоном. Микрофон выключен.",
                "Test call with a tone. The microphone stays off.",
            ),
            (false, true) => self.preferences.text(
                "При соединении включатся микрофон и камера.",
                "Your microphone and camera will turn on when the call connects.",
            ),
            (false, false) => self.preferences.text(
                "При соединении включится микрофон.",
                "Your microphone will turn on when the call connects.",
            ),
        };
        self.ask(
            format!("{question}\n\n{devices}"),
            self.preferences.text("Позвонить", "Call"),
            move |v, cx| {
                let chat = v.session.dialogs.get(&v.session.history.chat);
                if chat.is_some_and(|chat| chat.private && chat.peer_id == Some(user)) && v.session.can_dial(user) {
                    v.session.dial(user, video);
                    v.stop_playback_for_call(cx);
                    v.refresh(cx);
                }
            },
            cx,
        );
    }

    fn stop_playback_for_call(&mut self, cx: &mut Context<Self>) {
        self.viewer.clear(cx);
        self.session.gifs(false);
        self.session.stop_media();
    }

    fn answer_call(&mut self, id: i64, camera: bool, cx: &mut Context<Self>) {
        if self.connection.is_none() {
            return;
        }
        self.session.answer(id, camera);
        if self.session.active.is_some() {
            self.stop_playback_for_call(cx);
        }
        self.refresh(cx);
    }

    pub(super) fn incoming(&self, cx: &mut Context<Self>) -> Div {
        let Some(c) = self.session.incoming else {
            return div();
        };
        let name = self
            .session
            .users
            .get(&c.user)
            .cloned()
            .unwrap_or_else(|| "Telegram".into());
        let kind = if c.video {
            self.preferences
                .text("Входящий видеозвонок", "Incoming video call")
        } else {
            self.preferences.text("Входящий звонок", "Incoming call")
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .flex_shrink_0()
            .bg(rgb(colors::field()))
            .gap_2()
            .px_3()
            .py_2()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(colors::muted()))
                            .truncate()
                            .child(kind),
                    ),
            )
            .when(!c.declining, |s| {
                s.child(
                    button(
                        "answer",
                        if c.video {
                            self.preferences.text("Без видео", "Audio only")
                        } else {
                            self.preferences.text("Ответить", "Answer")
                        },
                    )
                    .bg(rgb(0x298965))
                    .on_click(cx.listener(move |v, _, _, cx| v.answer_call(c.id, false, cx))),
                )
            })
            .when(c.video && !c.declining, |s| {
                s.child(
                    button(
                        "answer-video",
                        self.preferences.text("С видео", "With video"),
                    )
                    .bg(rgb(0x298965))
                    .on_click(cx.listener(move |v, _, _, cx| v.answer_call(c.id, true, cx))),
                )
            })
            .child(
                button(
                    "decline",
                    if c.declining {
                        self.preferences.text("Отклоняем…", "Declining…")
                    } else {
                        self.preferences.text("Отклонить", "Decline")
                    },
                )
                .bg(rgb(0xb44251))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.session.decline(c.id);
                    v.refresh(cx);
                })),
            )
    }

    pub(super) fn active_call(&self, cx: &mut Context<Self>) -> Div {
        let Some(c) = &self.session.active else {
            return div();
        };
        let status = komaru_desktop::telegram::calls::localized_status(c, self.preferences.english);
        let c = c.state();
        #[cfg(feature = "synthetic-calls")]
        let status = format!("TEST · {status}");
        let ticket = c.ticket;
        let name = self
            .session
            .users
            .get(&c.user)
            .cloned()
            .unwrap_or_else(|| c.user.to_string());
        let strip = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(div().text_sm().truncate().child(status)),
            )
            .when(c.remote_muted, |s| s.child(icon("mic-off", 18., 0xffffff)))
            .when(c.video && c.phase == Phase::Connected, |s| {
                s.child(
                    action(
                        "call-camera",
                        if c.camera { "camera" } else { "camera-off" },
                    )
                    .bg(rgb(if c.camera { colors::field() } else { 0xb44251 }))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.toggle_camera(ticket);
                        v.refresh(cx);
                    })),
                )
            })
            .when(c.phase == Phase::Connected, |s| {
                s.child(
                    action("call-mic", if c.muted { "mic-off" } else { "mic" })
                        .bg(rgb(if c.muted { 0xb44251 } else { colors::field() }))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.session.toggle_mute(ticket);
                            v.refresh(cx);
                        })),
                )
            })
            .child(
                button("hang-up", self.preferences.text("Завершить", "End call"))
                    .bg(rgb(0xb44251))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.session.hangup(ticket, None);
                        v.refresh(cx);
                    })),
            );
        let mut panel = div()
            .flex()
            .flex_col()
            .bg(rgb(0x23795e))
            .max_h(gpui::relative(0.65))
            .child(strip);
        if !c.remote_hidden
            && let Some(frame) = self.call.as_ref().and_then(|call| call.frame.clone())
        {
            panel = panel.child(
                div().h(px(360.)).min_h_0().bg(rgb(0)).child(
                    gpui::img(frame)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                ),
            );
        }
        panel
    }
}

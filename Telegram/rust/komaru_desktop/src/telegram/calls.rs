use super::{Session, Stage, number, text};
use base64::{Engine, engine::general_purpose::STANDARD};
use komaru_calls::{End, Update};
use serde_json::{Value, json};
use std::time::Instant;

#[derive(Clone, Copy)]
pub struct Incoming {
    pub id: i64,
    pub user: i64,
    pub video: bool,
    pub declining: bool,
}

impl Session {
    pub fn decline(&mut self, id: i64) {
        if let Some(c) = &mut self.incoming
            && c.id == id
            && !c.declining
            && self.stage == Stage::Ready
        {
            c.declining = true;
            self.requests.push(
                json!({"@type":"discardCall","call_id":id,"is_disconnected":false,
                "invite_link":"","duration":0,"is_video":c.video,"connection_id":"0",
                "@extra":{"kind":"decline","call":id}}),
            );
        }
    }
}

pub(super) fn description(content: &Value) -> String {
    localized_description(content, false)
}
fn localized_description(content: &Value, english: bool) -> String {
    let name = if content["is_video"] == true {
        if english {
            "Video call"
        } else {
            "Видеозвонок"
        }
    } else {
        if english {
            "Voice call"
        } else {
            "Звонок"
        }
    };
    let duration = number(&content["duration"]);
    let reason = match text(&content["discard_reason"]["@type"]) {
        "callDiscardReasonMissed" => {
            if english {
                "missed"
            } else {
                "без ответа"
            }
        }
        "callDiscardReasonDeclined" => {
            if english {
                "declined"
            } else {
                "отклонён"
            }
        }
        "callDiscardReasonDisconnected" => {
            if english {
                "disconnected"
            } else {
                "связь прервана"
            }
        }
        _ => "",
    };
    if duration > 0 {
        format!("{name} · {}:{:02}", duration / 60, duration % 60)
    } else if !reason.is_empty() {
        format!("{name} · {reason}")
    } else {
        name.to_owned()
    }
}

#[derive(Default)]
pub struct CallLog {
    pub open: bool,
    pub loading: bool,
    pub missed: bool,
    pub rows: Vec<CallEntry>,
    pub offset: String,
    pub failed: bool,
    token: u64,
}

pub struct CallEntry {
    pub chat: i64,
    pub date: i64,
    pub title: String,
    pub english_title: String,
    pub outgoing: bool,
    pub missed: bool,
}

impl Session {
    pub fn call_log(&mut self, open: bool, missed: bool) {
        self.calls = CallLog {
            open: open && self.stage == Stage::Ready,
            missed,
            token: self.calls.token + 1,
            ..Default::default()
        };
        if self.calls.open {
            self.more_calls();
        }
    }

    pub fn more_calls(&mut self) {
        let log = &mut self.calls;
        if !log.open || log.loading || (log.offset.is_empty() && !log.rows.is_empty()) {
            return;
        }
        log.token += 1;
        log.loading = true;
        log.failed = false;
        self.requests.push(
            json!({"@type":"searchCallMessages","offset":log.offset,"limit":35,
            "only_missed":log.missed,"@extra":{"kind":"calls","token":log.token}}),
        );
    }

    pub(super) fn call_results(&mut self, event: &Value) {
        let log = &mut self.calls;
        if !log.open || !log.loading || event["@extra"]["token"] != log.token {
            return;
        }
        log.loading = false;
        let Some(messages) = event["messages"].as_array() else {
            log.failed = true;
            return;
        };
        let next = text(&event["next_offset"]);
        log.offset = if log.offset == next {
            String::new()
        } else {
            next.to_owned()
        };
        for message in messages {
            let content = &message["content"];
            if content["@type"] != "messageCall" {
                continue;
            }
            log.rows.push(CallEntry {
                chat: number(&message["chat_id"]),
                date: number(&message["date"]),
                title: description(content),
                english_title: localized_description(content, true),
                outgoing: message["is_outgoing"] == true,
                missed: matches!(
                    text(&content["discard_reason"]["@type"]),
                    "callDiscardReasonMissed" | "callDiscardReasonDeclined"
                ),
            });
        }
    }
}

pub use komaru_calls::Phase;
pub type Command = komaru_calls::Command<Value>;
pub type Active = komaru_calls::Call<Value>;

pub enum Notice {
    Prepared(Value),
    Signal(Vec<u8>),
    Media(komaru_calls::MediaEvent),
    Failed(&'static str),
}

pub fn status(call: &Active) -> String {
    localized_status(call, false)
}
pub fn localized_status(call: &Active, english: bool) -> String {
    match call.state().phase {
        Phase::Preparing => {
            if english {
                "Preparing call…"
            } else {
                "Подготовка звонка…"
            }
        }
        Phase::Calling => {
            if english {
                "Calling…"
            } else {
                "Вызов…"
            }
        }
        Phase::Ringing => {
            if english {
                "Ringing…"
            } else {
                "Ожидание ответа…"
            }
        }
        Phase::Exchanging => {
            if english {
                "Exchanging keys…"
            } else {
                "Обмен ключами…"
            }
        }
        Phase::Connecting => {
            if english {
                "Connecting…"
            } else {
                "Соединение…"
            }
        }
        Phase::Connected => {
            return format!(
                "{:02}:{:02}  {}",
                call.duration() / 60,
                call.duration() % 60,
                call.state().verification
            );
        }
        Phase::Ended => {
            if english {
                "Call ended"
            } else {
                "Звонок завершён"
            }
        }
    }
    .into()
}

fn discard(id: i64, video: bool, duration: u64, failed: bool) -> Value {
    json!({"@type":"discardCall","call_id":id,"is_disconnected":failed,
        "invite_link":"","duration":duration,"is_video":video,"connection_id":"0",
        "@extra":{"kind":"hangup","call":id}})
}

impl Session {
    pub fn can_dial(&self, user: i64) -> bool {
        user > 0
            && self.stage == Stage::Ready
            && !self.busy
            && self.active.is_none()
            && self.incoming.is_none()
            && user != self.my_id
            && self.presence(user) != super::Presence::Bot
            && user != 777000
    }

    pub fn dial(&mut self, user: i64, video: bool) {
        if self.can_dial(user) {
            self.error = None;
            self.active = Some(Active::outgoing(user, video));
        }
    }

    pub fn answer(&mut self, id: i64, camera: bool) {
        if self.stage != Stage::Ready || self.active.is_some() || self.busy {
            return;
        }
        if let Some(call) = self.incoming
            && call.id == id
            && !call.declining
        {
            self.active = Active::incoming(call.user, id, call.video, camera);
            self.error = None;
        }
    }

    pub fn hangup(&mut self, ticket: u64, reason: Option<&'static str>) {
        let Some(call) = self.active.take_if(|c| c.state().ticket == ticket) else {
            return;
        };
        let s = call.state();
        if s.id > 0 && (s.phase != Phase::Preparing || reason.is_none()) {
            self.requests
                .push(discard(s.id, s.video, call.duration(), reason.is_some()));
            if self.incoming.is_some_and(|c| c.id == s.id) {
                self.incoming = None;
            }
        }
        if let Some(reason) = reason {
            self.error = Some(reason.into());
        }
    }

    fn current_call(&mut self, ticket: u64) -> Option<&mut Active> {
        self.active.as_mut().filter(|c| c.state().ticket == ticket)
    }

    pub fn tick_call(&mut self, ticket: u64) {
        if self
            .current_call(ticket)
            .is_some_and(|c| c.timed_out(Instant::now()))
        {
            self.hangup(ticket, Some("Время ожидания звонка истекло"));
        }
    }

    pub fn toggle_mute(&mut self, ticket: u64) {
        if let Some(c) = self.current_call(ticket) {
            c.toggle_mute();
        }
    }

    pub fn toggle_camera(&mut self, ticket: u64) {
        if let Some(c) = self.current_call(ticket) {
            c.toggle_camera();
        }
    }

    pub fn notice(&mut self, ticket: u64, notice: Notice) {
        let Some(call) = self.current_call(ticket) else {
            return;
        };
        match notice {
            Notice::Prepared(protocol) => {
                if !call.prepared() {
                    return;
                }
                let c = call.state();
                let request = if c.outgoing {
                    json!({"@type":"createCall","user_id":c.user,"is_video":c.video,"protocol":protocol,
                        "@extra":{"kind":"dial","ticket":ticket,"video":c.video}})
                } else {
                    let id = c.id;
                    self.incoming = None;
                    json!({"@type":"acceptCall","call_id":id,"protocol":protocol,"@extra":{"kind":"answer","ticket":ticket}})
                };
                self.requests.push(request);
            }
            Notice::Signal(data) if call.state().id > 0 => {
                let id = call.state().id;
                self.requests.push(json!({"@type":"sendCallSignalingData","call_id":id,"data":STANDARD.encode(data),
                    "@extra":{"kind":"signal","ticket":ticket}}));
            }
            Notice::Media(event) => {
                if call.media(event).is_err() {
                    self.error = Some("Камера недоступна".into());
                }
            }
            Notice::Failed(message) => self.hangup(ticket, Some(message)),
            _ => {}
        }
    }

    fn end_call(&mut self, reason: End) {
        if let Some(call) = &self.active
            && matches!(reason, End::Overloaded | End::InvalidPacket)
        {
            self.hangup(call.state().ticket, Some("Ошибка обмена данными звонка"));
            return;
        }
        self.active = None;
        let label = match reason {
            End::Declined => "Вызов отклонён",
            End::Missed => "Нет ответа",
            End::Disconnected => "Связь прервана",
            End::Failed => "Ошибка звонка Telegram",
            _ => return,
        };
        self.error = Some(label.into());
    }

    pub(super) fn call_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let ticket = extra["ticket"].as_u64().unwrap_or_default();
        let id = number(&event["id"]);
        if extra["kind"] == "hangup" {
            if event["@type"] == "error" {
                self.error = Some("Telegram не подтвердил завершение звонка".into());
            }
            return;
        }
        let Some(c) = self.current_call(ticket) else {
            if extra["kind"] == "dial"
                && id > 0
                && self.active.as_ref().is_none_or(|c| c.state().id != id)
            {
                self.requests
                    .push(discard(id, extra["video"] == true, 0, false));
            }
            return;
        };
        if event["@type"] == "error" {
            let label = match text(&event["message"]) {
                "USER_PRIVACY_RESTRICTED" => "Звонки запрещены настройками приватности",
                "PARTICIPANT_VERSION_OUTDATED" => "Собеседнику нужно обновить Telegram",
                "USER_ALREADY_IN_CALL" => "Собеседник занят",
                _ => "Не удалось установить звонок",
            };
            if extra["kind"] == "answer" {
                self.active = None;
                self.error = Some(label.into());
            } else {
                self.hangup(ticket, Some(label));
            }
        } else if extra["kind"] == "dial" {
            if c.state().id == 0 {
                if let Err(reason) = c.bind(id) {
                    self.end_call(reason);
                }
            } else if c.state().id != id && id > 0 {
                let video = c.state().video;
                self.requests.push(discard(id, video, 0, false));
            }
        }
    }

    pub(super) fn signaling(&mut self, event: &Value) {
        let Some(c) = &mut self.active else {
            return;
        };
        let id = number(&event["call_id"]);
        if id <= 0 || (c.state().id != 0 && c.state().id != id) {
            return;
        }
        let data = text(&event["data"]);
        let bytes = if data.len() <= komaru_calls::MAX_PACKET.div_ceil(3) * 4 {
            STANDARD.decode(data).unwrap_or_default()
        } else {
            Vec::new()
        };
        if let Err(reason) = c.update(id, Update::Signal(bytes)) {
            self.end_call(reason);
        }
    }

    pub(super) fn call_update(&mut self, call: &Value) {
        let id = number(&call["id"]);
        if self.stage != Stage::Ready || id <= 0 {
            return;
        }
        let user = number(&call["user_id"]);
        let state = &call["state"];
        let kind = text(&state["@type"]);
        let outgoing = call["is_outgoing"] == true;
        if self.incoming.is_some_and(|c| c.id == id) && kind != "callStatePending" {
            self.incoming = None;
        }
        let Some(c) = self.active.as_mut().filter(|c| {
            let s = c.state();
            s.id == id || (s.id == 0 && s.outgoing && outgoing && s.user == user)
        }) else {
            if kind == "callStatePending" && call["is_outgoing"] == false && user > 0 {
                self.incoming = Some(Incoming {
                    id,
                    user,
                    video: call["is_video"] == true,
                    declining: self.incoming.is_some_and(|c| c.id == id && c.declining),
                });
            }
            return;
        };
        if user != 0 && user != c.state().user {
            return;
        }
        let update = match kind {
            "callStatePending" if state["is_received"] == true => Update::Ringing,
            "callStateExchangingKeys" => Update::Exchanging,
            "callStateReady" if c.state().outgoing == outgoing => {
                let verification = state["emojis"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(" ");
                Update::Ready {
                    config: state.clone(),
                    verification,
                }
            }
            "callStateHangingUp" | "callStateDiscarded" | "callStateError" => {
                Update::End(match text(&state["reason"]["@type"]) {
                    "callDiscardReasonDeclined" => End::Declined,
                    "callDiscardReasonMissed" => End::Missed,
                    "callDiscardReasonDisconnected" => End::Disconnected,
                    _ if kind == "callStateError" => End::Failed,
                    _ => End::Finished,
                })
            }
            _ => return,
        };
        if let Err(reason) = c.update(id, update) {
            self.end_call(reason);
        }
    }
}

#[test]
fn localized_call_labels() {
    let video = json!({"is_video":true,"discard_reason":{"@type":"callDiscardReasonMissed"}});
    assert_eq!(localized_description(&video, true), "Video call · missed");
    assert_eq!(description(&video), "Видеозвонок · без ответа");
    let call = Active::outgoing(42, false);
    assert_eq!(localized_status(&call, true), "Preparing call…");
    assert_eq!(status(&call), "Подготовка звонка…");
}

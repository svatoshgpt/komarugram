mod auth;
#[cfg(all(windows, feature = "portable"))]
mod bundle;
mod dialogs;
mod history;
#[cfg(windows)]
mod native;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod worker;

pub use auth::{Country, Stage};
pub use dialogs::Dialog;
pub use history::{History, Row};
#[cfg(all(windows, feature = "portable"))]
pub use native::verify_login;
use serde_json::{Value, json};
use std::collections::HashMap;
#[cfg(windows)]
pub use worker::Connection;

fn number(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

#[derive(Default)]
struct Page {
    loading: bool,
    end: bool,
}

#[derive(Default)]
pub struct Session {
    pub stage: Stage,
    pub busy: bool,
    pub qr_link: Option<String>,
    pub countries: Vec<Country>,
    pub resend_at: Option<std::time::Instant>,
    pub error: Option<String>,
    pub connection: &'static str,
    pub archived: bool,
    pub dialogs: HashMap<i64, Dialog>,
    pub users: HashMap<i64, String>,
    pub history: History,
    pub order: Vec<i64>,
    reorder: bool,
    search_sequence: u64,
    search_results: Option<Vec<i64>>,
    pub searching: bool,
    pages: [Page; 2],
    auth_sequence: u64,
    requests: Vec<Value>,
}

impl Session {
    fn reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let error = event["@type"] == "error";
        let code = number(&event["code"]);
        match text(&extra["kind"]) {
            "countries" => {
                if !error && self.stage == Stage::Phone {
                    self.countries = auth::countries(&event["countries"]);
                }
                return;
            }
            "auth" if extra["seq"] == self.auth_sequence => self.busy = false,
            "parameters" if error => self.stage = Stage::Unsupported,
            "logout" => self.busy = false,
            "search" if extra["seq"] == self.search_sequence && self.searching => {
                self.searching = false;
                self.search_results = Some(
                    event["chat_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_i64)
                        .collect(),
                );
                self.reorder = true;
            }
            "chats" => {
                let Some(page) = self.pages.get_mut(number(&extra["page"]) as usize) else {
                    return;
                };
                page.loading = false;
                if error && code == 404 {
                    page.end = true;
                    return;
                }
            }
            "history" if extra["generation"] == self.history.generation => {
                if self.history.finish(event) {
                    self.older();
                }
            }
            "send" if extra["generation"] == self.history.generation => {
                if !error && event["chat_id"] == self.history.chat {
                    self.history.insert(event);
                }
            }
            "open" if extra["generation"] == self.history.generation => {}
            _ => return,
        }
        if error {
            let label = match text(&event["message"]) {
                "PHONE_NUMBER_INVALID" => "Проверьте номер телефона",
                "PHONE_CODE_INVALID" | "CODE_INVALID" | "EMAIL_CODE_INVALID" => "Неверный код",
                "PHONE_CODE_EXPIRED" => "Код истёк",
                "PASSWORD_HASH_INVALID" => "Неверный пароль",
                "API_ID_INVALID" => "Telegram отклонил параметры приложения",
                _ if code == 429 => "Слишком много попыток. Попробуйте позже",
                _ if extra["kind"] == "parameters" => "Не удалось открыть профиль TDLib",
                _ if extra["kind"] == "send" => "Сообщение не отправлено",
                _ => "Ошибка запроса Telegram",
            };
            self.error = Some(format!("{label} ({code})"));
        }
    }

    pub fn apply(&mut self, event: &Value) -> bool {
        if event.get("@extra").is_some() {
            self.reply(event);
            return true;
        }
        let kind = text(&event["@type"]);
        let id = number(&event["chat_id"]);
        match kind {
            "updateAuthorizationState" => self.authorize(&event["authorization_state"]),
            "updateConnectionState" => {
                self.connection = match text(&event["state"]["@type"]) {
                    "connectionStateReady" => "В сети",
                    "connectionStateUpdating" => "Синхронизация…",
                    "connectionStateWaitingForNetwork" => "Нет сети",
                    _ => "Подключение…",
                }
            }
            _ if matches!(self.stage, Stage::Closing | Stage::Closed) => return false,
            "updateUser" => {
                let u = &event["user"];
                let name = format!("{} {}", text(&u["first_name"]), text(&u["last_name"]));
                self.users.insert(number(&u["id"]), name.trim().to_owned());
            }
            "updateNewMessage" | "updateMessageSendSucceeded" | "updateMessageSendFailed" => {
                let message = &event["message"];
                if message["chat_id"] != self.history.chat || self.history.chat == 0 {
                    return false;
                }
                if let Some(old) = event["old_message_id"].as_i64() {
                    self.history.remove(old);
                }
                self.history.insert(message);
                if kind == "updateMessageSendFailed" {
                    self.error = Some("Сообщение не отправлено".into());
                }
            }
            "updateMessageContent" => {
                let mid = number(&event["message_id"]);
                if let Some(d) = self.dialogs.get_mut(&id)
                    && mid == d.last_id
                {
                    d.preview = history::preview(&event["new_content"]);
                }
                if id == self.history.chat {
                    self.history.edit(mid, &event["new_content"]);
                }
            }
            "updateDeleteMessages" if event["from_cache"] != true => {
                for mid in event["message_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(number)
                {
                    if let Some(d) = self.dialogs.get_mut(&id)
                        && d.last_id == mid
                    {
                        d.preview.clear();
                    }
                    if id == self.history.chat {
                        self.history.remove(mid);
                    }
                }
            }
            _ => return self.update_dialog(kind, event),
        }
        true
    }
}

use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Stage {
    #[default]
    Starting,
    Phone,
    Qr,
    Code,
    Email,
    EmailCode,
    Password,
    Ready,
    Closing,
    Closed,
    Unsupported,
}

impl Stage {
    pub fn prompt(self) -> &'static str {
        match self {
            Self::Starting => "Открываем Telegram…",
            Self::Qr => "Telegram на телефоне → Настройки → Устройства → Подключить устройство",
            Self::Phone => "Номер телефона с кодом страны",
            Self::Code => "Код входа в Telegram",
            Self::Email => "Адрес электронной почты",
            Self::EmailCode => "Код из письма",
            Self::Password => "Облачный пароль",
            Self::Ready => "Сообщение",
            Self::Closing => "Завершаем сеанс…",
            Self::Closed => "Сеанс завершён. Перезапустите клиент для входа.",
            Self::Unsupported => "Для этого шага нужен официальный клиент Telegram",
        }
    }

    pub fn secret(self) -> bool {
        matches!(self, Self::Code | Self::EmailCode | Self::Password)
    }
}

impl Session {
    fn authenticate(&mut self, mut request: Value) {
        self.busy = true;
        self.error = None;
        self.auth_sequence += 1;
        request["@extra"] = json!({"kind":"auth","seq":self.auth_sequence});
        self.requests.push(request);
    }

    pub fn submit(&mut self, input: &str) -> bool {
        if self.busy || input.is_empty() {
            return false;
        }
        let value = input.trim();
        let request = match self.stage {
            Stage::Phone => {
                json!({"@type":"setAuthenticationPhoneNumber","phone_number":value,"settings":{"@type":"phoneNumberAuthenticationSettings"}})
            }
            Stage::Email => json!({"@type":"setAuthenticationEmailAddress","email_address":value}),
            Stage::EmailCode => {
                json!({"@type":"checkAuthenticationEmailCode","code":{"@type":"emailAddressAuthenticationCode","code":value}})
            }
            Stage::Code => json!({"@type":"checkAuthenticationCode","code":value}),
            Stage::Password => json!({"@type":"checkAuthenticationPassword","password":input}),
            Stage::Ready if self.history.chat != 0 && !value.is_empty() => {
                if input.chars().count() > 4096 {
                    self.error = Some("Максимум 4096 символов в сообщении".into());
                    return false;
                }
                if self.history.has_newer {
                    self.latest();
                }
                self.requests
                    .push(json!({"@type":"sendMessage","chat_id":self.history.chat,
                    "input_message_content":{"@type":"inputMessageText",
                    "text":{"@type":"formattedText","text":input,"entities":[]}},
                    "@extra":{"kind":"send","generation":self.history.generation}}));
                self.error = None;
                return true;
            }
            _ => return false,
        };
        self.authenticate(request);
        true
    }

    pub fn qr_login(&mut self) {
        if self.stage == Stage::Phone && !self.busy {
            self.authenticate(json!({"@type":"requestQrCodeAuthentication","other_user_ids":[]}));
        }
    }

    pub fn resend(&mut self) {
        if self.busy {
            return;
        }
        if let Some(at) = self.resend_at {
            let now = Instant::now();
            if at > now {
                let wait = at.duration_since(now).as_secs() + 1;
                self.error = Some(format!("Повторите через {wait} с"));
            } else {
                self.authenticate(json!({"@type":"resendAuthenticationCode","reason":{"@type":"resendCodeReasonUserRequest"}}));
            }
        }
    }

    pub fn logout(&mut self) {
        if self.stage == Stage::Ready && !self.busy {
            self.busy = true;
            self.requests
                .push(json!({"@type":"logOut","@extra":{"kind":"logout"}}));
        }
    }

    pub(super) fn authorize(&mut self, state: &Value) {
        let next = match text(&state["@type"]) {
            "authorizationStateWaitTdlibParameters" => Stage::Starting,
            "authorizationStateWaitPhoneNumber" => Stage::Phone,
            "authorizationStateWaitOtherDeviceConfirmation" => Stage::Qr,
            "authorizationStateWaitEmailAddress" => Stage::Email,
            "authorizationStateWaitEmailCode" => Stage::EmailCode,
            "authorizationStateWaitCode" => Stage::Code,
            "authorizationStateWaitPassword" => Stage::Password,
            "authorizationStateReady" => Stage::Ready,
            "authorizationStateLoggingOut" | "authorizationStateClosing" => Stage::Closing,
            "authorizationStateClosed" => Stage::Closed,
            _ => Stage::Unsupported,
        };
        if next == self.stage && !matches!(next, Stage::Qr | Stage::Code | Stage::EmailCode) {
            return;
        }
        if matches!(next, Stage::Closing | Stage::Closed) || self.stage == Stage::Ready {
            *self = Self::default();
        }
        self.qr_link = if next == Stage::Qr {
            state["link"]
                .as_str()
                .filter(|s| s.starts_with("tg://login?token=") && s.len() <= 512)
                .map(str::to_owned)
        } else {
            None
        };
        self.resend_at = match next {
            Stage::Code if !state["code_info"]["next_type"].is_null() => Some(
                Instant::now()
                    + Duration::from_secs(
                        state["code_info"]["timeout"]
                            .as_u64()
                            .unwrap_or_default()
                            .min(86400),
                    ),
            ),
            Stage::EmailCode => Some(Instant::now()),
            _ => None,
        };
        self.stage = next;
        self.auth_sequence += 1;
        self.busy = false;
        self.error = None;
        if next == Stage::Ready {
            self.load_more();
        }
    }
}

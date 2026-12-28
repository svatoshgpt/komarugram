use super::*;
use std::time::{Duration, Instant};

pub struct Country {
    iso: String,
    search: String,
    pub name: String,
    pub code: String,
}

impl Country {
    pub fn search<'a>(list: &'a [Self], query: &str) -> impl Iterator<Item = (usize, &'a Self)> {
        let q = query.trim().to_lowercase();
        let exact = !q.is_empty() && list.iter().any(|c| c.iso.eq_ignore_ascii_case(&q));
        list.iter().enumerate().filter(move |(_, c)| {
            if exact {
                c.iso.eq_ignore_ascii_case(&q)
            } else {
                c.search.contains(&q) || c.code.starts_with(q.strip_prefix('+').unwrap_or(&q))
            }
        })
    }

    pub fn is(&self, iso: &str) -> bool {
        self.iso.eq_ignore_ascii_case(iso)
    }

    pub fn prefix<'a>(list: &'a [Self], digits: &str) -> Option<&'a str> {
        list.iter()
            .map(|c| c.code.as_str())
            .filter(|code| digits.starts_with(code))
            .max_by_key(|code| code.len())
    }

    pub fn resolve<'a>(
        list: &'a [Self],
        digits: &str,
        selected: Option<usize>,
    ) -> Option<&'a Self> {
        let code = Self::prefix(list, digits)?;
        if let Some(country) = selected
            .and_then(|i| list.get(i))
            .filter(|c| c.code == code)
        {
            return Some(country);
        }
        let mut candidates = list.iter().filter(|c| c.code == code);
        let first = candidates.next()?;
        if candidates.next().is_none() {
            return Some(first);
        }
        let iso = match (code, digits.as_bytes().get(1)?) {
            ("7", b'3' | b'4' | b'8' | b'9') => "RU",
            ("7", b'6' | b'7') => "KZ",
            _ => return None,
        };
        list.iter().find(|c| c.code == code && c.iso == iso)
    }
}

pub(super) fn countries(data: &Value) -> Vec<Country> {
    let mut result = Vec::new();
    for country in data.as_array().into_iter().flatten() {
        let name = text(&country["name"]);
        if name.is_empty() || country["is_hidden"] == true {
            continue;
        }
        for code in country["calling_codes"].as_array().into_iter().flatten() {
            let code = text(code);
            if !code.is_empty() && code.bytes().all(|c| c.is_ascii_digit()) {
                let iso = text(&country["country_code"]).to_uppercase();
                let aliases = match iso.as_str() {
                    "RU" => "россия рф russia",
                    "KZ" => "казахстан қазақстан kazakhstan",
                    _ => "",
                };
                result.push(Country {
                    iso,
                    search: format!("{name} {} {aliases}", text(&country["english_name"]))
                        .to_lowercase(),
                    name: name.into(),
                    code: code.into(),
                });
            }
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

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

/// What Telegram tells about the current step.
#[derive(Default)]
pub struct Details {
    pub phone: String,
    pub by_telegram: bool,
    pub length: usize,
    pub email: String,
    pub hint: String,
    pub can_recover: bool,
    /// The code from the email is asked instead of the password.
    pub recovering: bool,
}

impl Details {
    fn read(stage: Stage, state: &Value) -> Self {
        let code = &state["code_info"];
        let length = |v: &Value| usize::try_from(number(v)).unwrap_or(0).min(12);
        match stage {
            Stage::Code => Self {
                phone: text(&code["phone_number"]).to_owned(),
                by_telegram: code["type"]["@type"] == "authenticationCodeTypeTelegramMessage",
                length: length(&code["type"]["length"]),
                ..Self::default()
            },
            Stage::EmailCode => Self {
                email: text(&code["email_address_pattern"]).to_owned(),
                length: length(&code["length"]),
                ..Self::default()
            },
            Stage::Password => {
                let email = text(&state["recovery_email_address_pattern"]);
                Self {
                    hint: text(&state["password_hint"]).to_owned(),
                    can_recover: state["has_recovery_email_address"] == true,
                    recovering: !email.is_empty(),
                    email: email.to_owned(),
                    ..Self::default()
                }
            }
            _ => Self::default(),
        }
    }
}

impl Stage {
    pub fn prompt(self, english: bool) -> &'static str {
        if english {
            return match self {
                Self::Starting => "Opening Telegram…",
                Self::Qr => {
                    "On your phone, open Telegram → Settings → Devices → Link Desktop Device"
                }
                Self::Phone => "Phone number with country code",
                Self::Code => "Telegram login code",
                Self::Email => "Email address",
                Self::EmailCode => "Code from your email",
                Self::Password => "Cloud password",
                Self::Ready => "Message",
                Self::Closing => "Signing out…",
                Self::Closed => "Signed out. Restart the app to log in.",
                Self::Unsupported => "Use the official Telegram app for this step",
            };
        }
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

fn read_link(state: &Value) -> Option<String> {
    state["link"]
        .as_str()
        .filter(|s| s.starts_with("tg://login?token=") && s.len() <= 512)
        .map(str::to_owned)
}

impl Session {
    pub fn request_countries(&mut self) {
        if self.stage == Stage::Phone && self.countries.is_empty() {
            self.requests
                .push(json!({"@type":"getCountries","@extra":{"kind":"countries"}}));
            self.requests
                .push(json!({"@type":"getCountryCode","@extra":{"kind":"country"}}));
        }
    }

    /// Asks how to show a number.
    pub fn format_phone(&mut self, digits: &str) {
        self.requests.push(json!({"@type":"getPhoneNumberInfo","phone_number_prefix":digits,
            "@extra":{"kind":"phone","digits":digits}}));
    }

    pub fn recover_password(&mut self) {
        if self.stage == Stage::Password && !self.busy {
            self.authenticate(json!({"@type":"requestAuthenticationPasswordRecovery"}));
        }
    }

    pub fn expire_auth(&mut self, sequence: u64) -> bool {
        if self.busy && self.auth_sequence == sequence && self.stage != Stage::Ready {
            self.auth_sequence += 1;
            self.busy = false;
            self.error =
                Some("Telegram не ответил. Проверьте соединение и повторите попытку.".into());
            return true;
        }
        false
    }

    pub fn back_to_phone(&mut self) {
        if self.busy {
            return;
        }
        if self.stage == Stage::Qr {
            // The number can be sent from this step too, so TDLib stays on it.
            self.stage = Stage::Phone;
            self.request_countries();
        } else if matches!(
            self.stage,
            Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password
        ) {
            self.stage = Stage::Phone;
            self.resend_at = None;
            self.request_countries();
        } else {
            return;
        }
        self.auth_sequence += 1;
        self.error = None;
    }

    fn authenticate(&mut self, mut request: Value) {
        self.qr_pending = false;
        self.busy = true;
        self.error = None;
        self.auth_sequence += 1;
        request["@extra"] = json!({"kind":"auth","seq":self.auth_sequence});
        self.requests.push(request);
    }

    pub fn submit(&mut self, input: &str) -> bool {
        if self.busy
            || input.is_empty()
            || (input.trim().is_empty() && self.stage != Stage::Password)
        {
            return false;
        }
        let value = input.trim();
        let request = match self.stage {
            Stage::Phone => {
                let raw = value.strip_prefix('+').unwrap_or(value);
                let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
                if !(3..=15).contains(&digits.len())
                    || raw.chars().any(|c| {
                        !c.is_ascii_digit() && !c.is_whitespace() && !matches!(c, '(' | ')' | '-')
                    })
                {
                    self.error = Some("Введите номер телефона с кодом страны".into());
                    return false;
                }
                json!({"@type":"setAuthenticationPhoneNumber","phone_number":format!("+{digits}"),"settings":{"@type":"phoneNumberAuthenticationSettings"}})
            }
            Stage::Email => json!({"@type":"setAuthenticationEmailAddress","email_address":value}),
            Stage::EmailCode => {
                json!({"@type":"checkAuthenticationEmailCode","code":{"@type":"emailAddressAuthenticationCode","code":value}})
            }
            Stage::Code => json!({"@type":"checkAuthenticationCode","code":value}),
            Stage::Password if self.details.recovering => {
                json!({"@type":"recoverAuthenticationPassword","recovery_code":value,
                    "new_password":"","new_hint":""})
            }
            Stage::Password => json!({"@type":"checkAuthenticationPassword","password":input}),
            Stage::Ready if self.history.chat != 0 && !value.is_empty() && self.can_write() => {
                if input.chars().count() > 4096 {
                    self.error = Some("Максимум 4096 символов в сообщении".into());
                    return false;
                }
                if self.history.has_newer {
                    self.latest();
                }
                let entities = self.draft().filter(|draft| draft.text == input)
                    .map(Draft::entities).unwrap_or_default();
                let (reply, clear, seq) = self.prepare_text(input);
                let reply = self.keyboard_target(reply);
                self.requests.push(
                    json!({"@type":"sendMessage","chat_id":self.history.chat,"topic_id":self.place(),"reply_to":reply,
                    "input_message_content":{"@type":"inputMessageText","clear_draft":clear,
                    "text":{"@type":"formattedText","text":input,"entities":entities}},
                    "@extra":{"kind":"send","generation":self.history.generation,"seq":seq}}),
                );
                self.error = None;
                return true;
            }
            _ => return false,
        };
        self.authenticate(request);
        true
    }

    pub fn qr_login(&mut self) {
        if self.stage == Stage::Phone && !self.busy && self.qr_link.is_some() {
            self.stage = Stage::Qr;
            self.error = None;
        } else if self.stage == Stage::Phone && !self.busy {
            self.authenticate(json!({"@type":"requestQrCodeAuthentication","other_user_ids":[]}));
            self.qr_pending = true;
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
        if let Some(c) = &self.active {
            self.hangup(c.state().ticket, None);
        }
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
        let repeats =
            matches!(next, Stage::Qr | Stage::Code | Stage::EmailCode | Stage::Password);
        if next == self.stage && !repeats {
            return;
        }
        // The code changes from time to time while the number is entered.
        if next == Stage::Qr && self.stage == Stage::Phone && self.qr_link.is_some() {
            self.qr_link = read_link(state);
            return;
        }
        if matches!(next, Stage::Closing | Stage::Closed) || self.stage == Stage::Ready {
            *self = Self::default();
        }
        self.qr_link = if next == Stage::Qr {
            read_link(state)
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
        self.details = Details::read(next, state);
        self.qr_pending = false;
        self.stage = next;
        self.auth_sequence += 1;
        self.busy = false;
        self.error = None;
        if next == Stage::Ready {
            self.countries.clear();
            self.load_more();
            // Its names are seen in the main list.
            self.load_list(ARCHIVE);
        }
    }
}

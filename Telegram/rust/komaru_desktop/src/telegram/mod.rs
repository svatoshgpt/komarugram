pub mod account;
mod actions;
pub mod chosen;
mod dates;
mod auth;
pub mod keyboard;
#[cfg(all(windows, feature = "portable"))]
mod bundle;
pub mod calls;
mod custom;
mod dialogs;
mod drafts;
mod forums;
mod gallery;
mod gifts;
mod pins;
mod presence;
mod stickers;
mod profile;
mod attached;
mod poll;
mod wallet_pill;
mod proxy;
mod rights;
mod search;
pub mod share;
pub mod manage;
pub mod create;
pub mod suggest;
mod stories;
pub use custom::CustomEmoji;
pub use drafts::Draft;
pub use forums::{Forum, Topic};
pub use presence::{Doing, Face, Presence};
pub use profile::{Member, Part, Profile, Rank, Shared, Shown};
pub use rights::{REPLIES, Writing};
pub use search::{Hit, Search, SearchTab};
pub use stories::{Audience, NewStory};
pub use stickers::{StickerSet, Stickers};
pub use proxy::{Ping, ProxyEntry, Source, system_proxy};
#[cfg(windows)]
pub mod bridge;
mod history;
mod links;
mod media;
mod mine;
#[cfg(windows)]
pub mod rtc;
pub use calls::{CallEntry, CallLog, Incoming};
pub use media::{Attachments, Kind, Media};
pub use mine::{Backdrop, Mine, Shelf};
#[cfg(windows)]
mod native;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod worker;

use account::Account;
pub use actions::{Editing, MessageMenu};
pub use auth::{Country, Details, Stage};
pub use dialogs::{ARCHIVE, ChatTarget, Dialog, MAIN, ManagingBot};
pub use history::{
    CallNote, Content, Edit, Forward, History, Interaction, Mark, Marks, Once, Page as LinkPage, Peer, Press, Reaction, Row,
};
pub use gifts::{Gift, GiftFilter, Gifts, Trait, Unique};
pub use attached::{ContactNote, Detail, PlaceNote};
pub use poll::{Poll, PollOption, PollVoters, Refusal, Voters};
pub use links::{Answer, username};
#[cfg(all(windows, feature = "portable"))]
pub use native::verify_login;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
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
    /// The country by the address of the connection.
    pub country: Option<String>,
    pub details: Details,
    pub qr_pending: bool,
    /// Digits of a number and how it is shown without the code.
    pub shown_phone: Option<(String, String)>,
    pub resend_at: Option<std::time::Instant>,
    pub error: Option<String>,
    pub connection: &'static str,
    pub archived: bool,
    /// The folder that is shown when it is not the archive.
    pub folder: i64,
    /// A chat and a message that are opened by a link.
    pub opened: Option<(i64, Option<i64>)>,
    /// What a bot has answered to a button.
    pub bot_answer: Option<Answer>,
    /// Buttons that wait for an answer, by messages and their places.
    pub pressed: std::collections::HashSet<(i64, usize, usize)>,
    pub dialogs: HashMap<i64, Dialog>,
    pub users: HashMap<i64, String>,
    usernames: HashMap<i64, Box<str>>,
    presences: HashMap<i64, Presence>,
    pub faces: HashMap<i64, Face>,
    /// By the numbers of groups.
    members: HashMap<i64, i64>,
    online_members: HashMap<i64, i64>,
    doings: HashMap<i64, Doing>,
    loading_photos: HashMap<(i64, i64), u64>,
    photo_token: u64,
    pub history: History,
    pub pinned: Option<(i64, String)>,
    pub profile: Profile,
    pub mine: Mine,
    pub gifts: Gifts,
    pin_seq: u64,
    draft_seq: u64,
    action_seq: u64,
    proxy_seq: u64,
    pub proxies: Vec<ProxyEntry>,
    pub proxies_known: bool,
    pub message_menu: Option<MessageMenu>,
    day_seq: u64,
    day_before: i64,
    day_found: Option<i64>,
    rights: std::collections::HashMap<(i64, i64), chosen::Rights>,
    rights_asked: std::collections::HashSet<(i64, i64)>,
    pub editing: Option<Editing>,
    sending: HashMap<u64, (i64, Draft)>,
    pub attachments: Attachments,
    gallery: gallery::Gallery,
    /// Emoji with their own images, nothing for the ones that are asked for.
    pub custom: HashMap<i64, Option<CustomEmoji>>,
    /// Chats that were asked for by their numbers.
    asked_chats: std::collections::HashSet<i64>,
    pub stickers: Stickers,
    pub voters: PollVoters,
    /// Pictures of maps by their places.
    maps: HashMap<(i64, i64), Option<Media>>,
    /// Answers to requests of agents by numbers of their calls.
    pub agent_answers: Vec<(u64, Value)>,
    pub incoming: Option<Incoming>,
    pub calls: CallLog,
    pub active: Option<calls::Active>,
    my_id: i64,
    pub account: Account,
    pub order: Vec<i64>,
    reorder: bool,
    group_usernames: HashMap<i64, String>,
    web_apps: HashMap<i64, i64>,
    search_sequence: u64,
    search_results: Option<Vec<i64>>,
    pub searching: bool,
    pub message_hits: Vec<Hit>,
    pub search: Search,
    pub share: share::Share,
    pub manage: manage::Manage,
    pub creation: create::Creation,
    pub suggestions: suggest::Suggestions,
    keyboards: keyboard::Keyboards,
    pub forums: HashMap<i64, Forum>,
    /// Topics of texts that are being sent.
    sending_topics: HashMap<u64, i64>,
    /// By the numbers of groups.
    groups: HashMap<i64, rights::Group>,
    pages: HashMap<i64, Page>,
    auth_sequence: u64,
    requests: Vec<Value>,
}

impl Session {
    /// Asks something for an agent.
    pub fn request(&mut self, mut request: Value, call: u64) {
        request["@extra"] = json!({"kind":"agent","call":call});
        self.requests.push(request);
    }

    /// Asks for chats that messages were forwarded from, their names can be unknown.
    pub fn ask_authors(&mut self) {
        for row in self.history.rows.values() {
            if let Some(Peer::Chat(id)) = row.forward.as_ref().and_then(|forward| forward.peer)
                && !self.dialogs.contains_key(&id)
                && self.asked_chats.insert(id)
            {
                self.requests.push(json!({"@type":"getChat","chat_id":id,"@extra":{"kind":"chat"}}));
            }
        }
    }

    fn reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let error = event["@type"] == "error";
        let code = number(&event["code"]);
        if extra["kind"] == "send" {
            self.sent_text(extra, error);
        }
        match text(&extra["kind"]) {
            "draft" => return self.draft_result(extra, error),
            "account" => return self.account_reply(event),
            "pin" => return self.pin_result(event),
            "map" => return self.map_reply(event),
            "poll" => return self.poll_reply(event),
            "available_reactions" => return self.available_reactions(event),
            "properties" => return self.message_properties(event),
            "day" => return self.day_reply(event),
            "rights" => return self.rights_reply(event),
            "proxy" | "proxies" | "ping" => return self.proxy_reply(event),
            "edit" => return self.edit_result(event),
            "delete" => {
                if error {
                    self.error = Some("Не удалось удалить сообщение".into());
                }
                return;
            }
            "profile" => return self.profile_reply(event),
            "mine" => return self.mine_reply(event),
            "gifts_list" => return self.gifts_reply(event),
            "story" => return self.story_reply(event),
            "gifs" | "media" | "preview" => return self.media_reply(event),
            "agent" => {
                self.agent_answers.push((extra["call"].as_u64().unwrap_or(0), event.clone()));
                return;
            }
            "stickers" => return self.stickers_reply(event),
            "custom" => return self.custom_reply(event),
            "gallery" => return self.gallery_reply(event),
            "topics" => return self.topics_reply(event),
            "keyboard" => return self.keyboard_reply(event),
            "suggest" => return self.suggest_reply(event),
            "creation" => return self.creation_reply(event),
            "manage" => return self.manage_reply(event),
            "share" => return self.share_reply(event),
            "found" => return self.found_reply(event),
            "join" => {
                if error {
                    self.account.notice = Some(["Не удалось вступить", "Could not join"]);
                }
                return;
            }
            "chat" => {
                if !error {
                    self.update_dialog("updateNewChat", &json!({"chat":event}));
                }
                return;
            }
            "username" => return self.username_reply(event),
            "button" => return self.button_reply(event),
            "calls" => return self.call_results(event),
            "answer" | "dial" | "hangup" | "signal" => return self.call_reply(event),
            "decline" => {
                if let Some(c) = &mut self.incoming
                    && extra["call"] == c.id
                {
                    if error {
                        c.declining = false;
                        self.error = Some("Не удалось отклонить звонок".into());
                    } else {
                        self.incoming = None;
                    }
                }
                return;
            }
            "avatar" => return self.finish_photo(event),
            "countries" => {
                if !error && self.stage == Stage::Phone {
                    self.countries = auth::countries(&event["countries"]);
                }
                return;
            }
            "country" => {
                if !error {
                    self.country = Some(text(&event["text"]).to_owned());
                }
                return;
            }
            "phone" => {
                if !error {
                    let shown = text(&event["formatted_phone_number"]);
                    self.shown_phone = Some((text(&extra["digits"]).to_owned(), shown.to_owned()));
                }
                return;
            }
            "auth" if extra["seq"] == self.auth_sequence => {
                self.busy = false;
                self.qr_pending &= !error;
            }
            "parameters" if error => self.stage = Stage::Unsupported,
            "logout" => self.busy = false,
            "message_search" | "search" => return self.found_reply(event),
            "chats" => {
                let Some(page) = self.pages.get_mut(&number(&extra["page"])) else {
                    return;
                };
                page.loading = false;
                if error && code == 404 {
                    page.end = true;
                    return;
                }
            }
            "history" if extra["generation"] == self.history.generation => {
                let jump = self.history.jump;
                let more = self.history.finish(event);
                if jump.is_some_and(|id| !self.history.rows.contains_key(&id)) {
                    self.history.jump = None;
                    self.error = Some("Сообщение недоступно".into());
                    if self.history.rows.is_empty() {
                        self.latest();
                    }
                } else if more && jump.is_none() {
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
        self.share_update(event);
        self.creation_update(event);
        self.keyboard_update(event);
        self.account_update(event);
        let told = self.profile_update(event);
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
            "updateChatReplyMarkup" => self.keyboard_markup(id, number(&event["reply_markup_message_id"])),
            "updateChatFolders" => self.folders_changed(),
            "updateCall" => self.call_update(&event["call"]),
            "updateMessageIsPinned" if id == self.history.chat => {
                self.history.touch(number(&event["message_id"]), |row| row.pinned = event["is_pinned"] == true);
                self.reload_pin();
            }
            "updateNewCallSignalingData" => self.signaling(event),
            "updateOption" if event["name"] == "my_id" => {
                let value = &event["value"]["value"];
                self.my_id = text(value).parse().unwrap_or_else(|_| number(value));
            }
            "updateSavedAnimations" if self.attachments.open && !self.attachments.loading => {
                self.gifs(true)
            }
            "updateInstalledStickerSets" | "updateFavoriteStickers" | "updateRecentStickers"
                if self.stickers.loaded =>
            {
                self.load_stickers();
            }
            "updateStoryPostSucceeded" => self.story_update(true),
            "updateStoryPostFailed" => self.story_update(false),
            "updateProfileAccentColors" => self.profile_colors(event),
            "updateUserFullInfo" => {
                if self.my_id != 0 && event["user_id"] == self.my_id {
                    self.mine.full(&event["user_full_info"]);
                    return true;
                }
                return told;
            }
            "updateUser" => {
                let u = &event["user"];
                let name = if u["type"]["@type"] == "userTypeDeleted" {
                    "Удалённый аккаунт".to_owned()
                } else {
                    format!("{} {}", text(&u["first_name"]), text(&u["last_name"]))
                };
                let id = number(&u["id"]);
                self.users.insert(id, name.trim().to_owned());
                match text(&u["usernames"]["active_usernames"][0]) {
                    "" => self.usernames.remove(&id),
                    username => self.usernames.insert(id, username.into()),
                };
                if id == self.my_id {
                    self.mine.user(u);
                }
                self.user_update(u);
            }
            "updateMessageInteractionInfo" if id == self.history.chat => {
                let info = &event["interaction_info"];
                return self.history.interacted(number(&event["message_id"]), info);
            }
            "updateMessageEdited" if id == self.history.chat => {
                let edited = number(&event["edit_date"]) > 0;
                return self.history.touch(number(&event["message_id"]), |row| {
                    row.edited = edited;
                    row.changed = number(&event["edit_date"]);
                    row.set_buttons(&event["reply_markup"]);
                });
            }
            "updateNewMessage" | "updateMessageSendSucceeded" | "updateMessageSendFailed" => {
                let message = &event["message"];
                if kind == "updateNewMessage" {
                    self.doings.remove(&number(&message["chat_id"]));
                    self.topic_message(message);
                }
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
            "updatePoll" => return self.poll_update(&event["poll"]),
            "updateMessageContentOpened" if id == self.history.chat => {
                return self.history.touch(number(&event["message_id"]), |row| {
                    if let Some(once) = &mut row.once {
                        once.opened();
                    }
                });
            }
            "updateMessageContent" => {
                let mid = number(&event["message_id"]);
                if let Some(d) = self.dialogs.get_mut(&id)
                    && mid == d.last_id
                {
                    d.content(&event["new_content"]);
                }
                if id == self.history.chat {
                    // What is seen only once stays until it is closed.
                    let seen = self.attachments.ready.is_some() && self.attachments.active.as_ref().is_some_and(|own| own.secret);
                    if self.attachments.origin == Some(mid) && !seen {
                        self.stop_media();
                    }
                    if self.pinned.as_ref().is_some_and(|p| p.0 == mid) {
                        self.pinned = Some((mid, history::preview(&event["new_content"])));
                        self.reload_pin();
                    }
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
                        d.last_date = 0;
                        d.last_outgoing = false;
                    }
                    if id == self.history.chat {
                        self.forget_message(mid);
                        if self.attachments.origin == Some(mid) {
                            self.stop_media();
                        }
                        if self.pinned.as_ref().is_some_and(|p| p.0 == mid) {
                            self.pinned = None;
                            self.reload_pin();
                        }
                        self.history.remove(mid);
                    }
                }
            }
            _ => {
                return self.topic_update(kind, event)
                    || self.presence_update(kind, event)
                    || self.update_dialog(kind, event);
            }
        }
        true
    }
}

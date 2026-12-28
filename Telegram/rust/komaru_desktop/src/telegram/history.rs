use super::{Media, number, text};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

const MAX_HISTORY: usize = 1000;

#[derive(Clone, Default)]
pub enum Edit {
    #[default]
    Unavailable,
    Formatted,
    Plain(Value),
}

impl Edit {
    fn parse(content: &Value) -> Self {
        if content["@type"] != "messageText" {
            return Self::Unavailable;
        }
        let automatic = |entity: &Value| {
            matches!(
                text(&entity["type"]["@type"]),
                "textEntityTypeMention"
                    | "textEntityTypeHashtag"
                    | "textEntityTypeCashtag"
                    | "textEntityTypeBotCommand"
                    | "textEntityTypeUrl"
                    | "textEntityTypeEmailAddress"
                    | "textEntityTypePhoneNumber"
                    | "textEntityTypeBankCardNumber"
                    | "textEntityTypeMediaTimestamp"
            )
        };
        if content["text"]["entities"]
            .as_array()
            .is_some_and(|list| !list.iter().all(automatic))
        {
            Self::Formatted
        } else {
            Self::Plain(content["link_preview_options"].clone())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Peer {
    User(i64),
    Chat(i64),
}

impl Peer {
    pub(super) fn sender(value: &Value) -> Option<Self> {
        let user = value["user_id"].as_i64().map(Peer::User);
        user.or_else(|| value["chat_id"].as_i64().map(Peer::Chat))
    }
}

/// How a part of a text looks and what it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
    Mono,
    Quote,
    Spoiler,
    Link(String),
    /// A user of Telegram without a name for links.
    User(i64),
    Hashtag,
    /// An emoji with its own image.
    Custom(i64),
}

pub type Marks = Vec<(Range<usize>, Mark)>;

/// Places in the text of Telegram are counted in UTF-16.
pub fn marks(formatted: &Value) -> Marks {
    let source = text(&formatted["text"]);
    let mut places = Vec::with_capacity(source.len() + 1);
    for (i, c) in source.char_indices() {
        places.extend(std::iter::repeat_n(i, c.len_utf16()));
    }
    places.push(source.len());
    let place = |value: i64| {
        let i = usize::try_from(value).unwrap_or(0).min(places.len() - 1);
        places[i]
    };
    let mut result: Marks = formatted["entities"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entity| {
            let from = number(&entity["offset"]);
            let range = place(from)..place(from + number(&entity["length"]));
            let kind = &entity["type"];
            let own = source.get(range.clone())?;
            let mark = match text(&kind["@type"]) {
                "textEntityTypeBold" => Mark::Bold,
                "textEntityTypeItalic" => Mark::Italic,
                "textEntityTypeUnderline" => Mark::Underline,
                "textEntityTypeStrikethrough" => Mark::Strike,
                "textEntityTypeCode" | "textEntityTypePre" | "textEntityTypePreCode" => Mark::Mono,
                "textEntityTypeBlockQuote" | "textEntityTypeExpandableBlockQuote" => Mark::Quote,
                "textEntityTypeSpoiler" => Mark::Spoiler,
                "textEntityTypeTextUrl" => Mark::Link(text(&kind["url"]).to_owned()),
                "textEntityTypeUrl" if own.contains("://") => Mark::Link(own.to_owned()),
                "textEntityTypeUrl" => Mark::Link(format!("https://{own}")),
                "textEntityTypeEmailAddress" => Mark::Link(format!("mailto:{own}")),
                "textEntityTypeMention" => {
                    Mark::Link(format!("https://t.me/{}", own.trim_start_matches('@')))
                }
                "textEntityTypeCustomEmoji" => Mark::Custom(text(&kind["custom_emoji_id"]).parse().ok()?),
                "textEntityTypeMentionName" => Mark::User(number(&kind["user_id"])),
                "textEntityTypeHashtag" | "textEntityTypeCashtag" | "textEntityTypeBotCommand"
                | "textEntityTypePhoneNumber" => Mark::Hashtag,
                _ => return None,
            };
            (!range.is_empty()).then_some((range, mark))
        })
        .collect();
    result.sort_by_key(|(range, _)| range.start);
    result
}

/// What is known about a link of a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub url: String,
    pub site: String,
    pub title: String,
    pub about: String,
    pub picture: Option<Media>,
    /// The picture is under the text and not at its side.
    pub large: bool,
    /// It stands over the text of the message.
    pub above: bool,
}

impl Page {
    fn parse(page: &Value) -> Option<Self> {
        let url = page["url"].as_str().filter(|url| !url.is_empty())?;
        let kind = &page["type"];
        let photo = [&kind["photo"], &kind["cover"], &kind["thumbnail"], &kind["media"][0]["photo"]]
            .into_iter()
            .find(|photo| photo["sizes"].is_array());
        let picture = photo
            .and_then(|photo| Media::parse(&json!({"@type":"messagePhoto","photo":photo})))
            .or_else(|| {
                let video = kind["video"].is_object();
                let (name, field) = if video { ("messageVideo", "video") } else { ("messageAnimation", "animation") };
                Media::parse(&json!({"@type":name,field:kind[field]}))
            });
        let title = [&page["title"], &page["author"]].into_iter().map(text).find(|title| !title.is_empty());
        Some(Self {
            url: url.to_owned(),
            site: text(&page["site_name"]).to_owned(),
            title: title.unwrap_or_default().replace('\n', " "),
            about: text(&page["description"]["text"]).chars().take(600).collect(),
            large: page["show_large_media"] == true,
            above: page["show_above_text"] == true,
            picture,
        })
    }
}

/// What a button under a message does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Url(String),
    /// Data for the bot, as it was received.
    Callback(String),
    User(i64),
    Copy(String),
    Unknown,
}

fn buttons(markup: &Value) -> Vec<Vec<(String, Press)>> {
    if markup["@type"] != "replyMarkupInlineKeyboard" {
        return Vec::new();
    }
    let rows = markup["rows"].as_array().into_iter().flatten();
    rows.map(|row| {
        let row = row.as_array().into_iter().flatten();
        row.map(|button| {
            let kind = &button["type"];
            let press = match text(&kind["@type"]) {
                "inlineKeyboardButtonTypeUrl" => Press::Url(text(&kind["url"]).to_owned()),
                "inlineKeyboardButtonTypeCallback" => Press::Callback(text(&kind["data"]).to_owned()),
                "inlineKeyboardButtonTypeUser" => Press::User(number(&kind["user_id"])),
                "inlineKeyboardButtonTypeCopyText" => Press::Copy(text(&kind["text"]).to_owned()),
                _ => Press::Unknown,
            };
            (text(&button["text"]).replace('\n', " "), press)
        })
        .collect::<Vec<_>>()
    })
    .filter(|row| !row.is_empty())
    .collect()
}

/// A call that has ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallNote {
    pub video: bool,
    pub missed: bool,
    pub declined: bool,
    pub duration: i64,
}

impl CallNote {
    fn parse(content: &Value) -> Option<Self> {
        let reason = text(&content["discard_reason"]["@type"]);
        let (missed, declined) = (reason == "callDiscardReasonMissed", reason == "callDiscardReasonDeclined");
        (content["@type"] == "messageCall").then(|| Self {
            video: content["is_video"] == true,
            missed,
            declined,
            duration: if missed || declined { 0 } else { number(&content["duration"]) },
        })
    }
}

/// The text of a message or what it is instead of a text.
#[derive(Clone, Default)]
pub struct Content {
    pub body: String,
    /// The body is only a name of what was sent.
    pub label: bool,
    pub marks: Marks,
    pub media: Option<Media>,
    pub edit: Edit,
    pub page: Option<std::sync::Arc<Page>>,
    pub call: Option<CallNote>,
    pub poll: Option<Arc<super::Poll>>,
    pub contact: Option<Arc<super::ContactNote>>,
    pub place: Option<Arc<super::PlaceNote>>,
    /// Something that happened in the chat.
    pub service: bool,
}

impl Content {
    pub fn parse(content: &Value) -> Self {
        let kind = text(&content["@type"]);
        let own = if kind == "messageText" { &content["text"] } else { &content["caption"] };
        let mut result = Self {
            body: text(&own["text"]).to_owned(),
            marks: marks(own),
            media: Media::parse(content),
            edit: Edit::parse(content),
            page: Page::parse(&content["link_preview"]).map(Arc::new),
            call: CallNote::parse(content),
            poll: super::Poll::parse(content).map(Arc::new),
            contact: super::ContactNote::parse(content).map(Arc::new),
            place: super::PlaceNote::parse(content).map(Arc::new),
            ..Self::default()
        };
        if !result.body.is_empty() || matches!(kind, "" | "messageText") {
            return result;
        }
        result.label = true;
        let label = match kind {
            "messagePhoto" => "Фотография",
            "messageVideo" => "Видео",
            "messageVideoNote" => "Видеосообщение",
            "messageVoiceNote" => "Голосовое сообщение",
            "messageSticker" => {
                result.body = format!("Стикер {}", text(&content["sticker"]["emoji"])).trim_end().to_owned();
                return result;
            }
            "messageAnimatedEmoji" => {
                result.label = false;
                result.body = text(&content["emoji"]).to_owned();
                return result;
            }
            "messageDice" => {
                result.body = format!("{} {}", text(&content["emoji"]), number(&content["value"]));
                return result;
            }
            "messageAnimation" => "GIF",
            "messageDocument" | "messageAudio" => {
                let media = result.media.as_ref().map(|media| media.title.clone());
                let label = if kind == "messageAudio" { "Аудиофайл" } else { "Файл" };
                result.body = media.filter(|title| !title.is_empty()).unwrap_or_else(|| label.into());
                return result;
            }
            "messageCall" => {
                result.body = super::calls::description(content);
                return result;
            }
            "messagePoll" => {
                result.body = format!("📊 {}", text(&content["poll"]["question"]["text"]));
                return result;
            }
            "messageLiveLocation" | "messageLocation" | "messageVenue" => "Геопозиция",
            "messageContact" => "Контакт",
            "messageStory" => "История",
            "messageGame" => "Игра",
            "messageInvoice" => "Счёт",
            "messageExpiredPhoto" | "messageExpiredVideo" | "messageExpiredVideoNote"
            | "messageExpiredVoiceNote" => "Срок действия истёк",
            _ => {
                let title = text(&content["title"]);
                result.service = true;
                result.body = match kind {
                    "messageChatAddMembers" => "Новый участник в группе".into(),
                    "messageChatJoinByLink" => "Участник вошёл в группу по ссылке".into(),
                    "messageChatJoinByRequest" => "Заявка на вступление принята".into(),
                    "messageChatDeleteMember" => "Участник покинул группу".into(),
                    "messageChatChangeTitle" => format!("Новое название: {title}"),
                    "messageBasicGroupChatCreate" | "messageSupergroupChatCreate" => {
                        format!("Чат «{title}» создан")
                    }
                    "messageChatChangePhoto" => "Обновлена фотография чата".into(),
                    "messageChatDeletePhoto" => "Фотография чата удалена".into(),
                    "messagePinMessage" => "Сообщение закреплено".into(),
                    "messageScreenshotTaken" => "Сделан снимок экрана".into(),
                    "messageChatSetMessageAutoDeleteTime" => "Изменено автоудаление сообщений".into(),
                    "messageChatSetTheme" => "Изменена тема чата".into(),
                    "messageChatSetBackground" => "Изменён фон чата".into(),
                    "messageChatBoost" => "Группа получила голос".into(),
                    "messageContactRegistered" => "Контакт теперь в Telegram".into(),
                    "messageForumTopicCreated" => {
                        format!("Тема «{}» создана", text(&content["name"]))
                    }
                    "messageVideoChatStarted" => "Начался видеочат".into(),
                    "messageVideoChatEnded" => "Видеочат завершён".into(),
                    "messageChatUpgradeTo" | "messageChatUpgradeFrom" => {
                        "Группа стала супергруппой".into()
                    }
                    "messageCustomServiceAction" => text(&content["text"]).to_owned(),
                    "messageGift" | "messageUpgradedGift" => "Подарок".into(),
                    "messageUnsupported" => {
                        result.service = false;
                        "Сообщение не поддерживается этой версией".into()
                    }
                    _ => "Сообщение".into(),
                };
                return result;
            }
        };
        result.body = label.to_owned();
        result
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forward {
    pub peer: Option<Peer>,
    /// A name when there is no peer, or the author of a post.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub emoji: String,
    pub custom: Option<i64>,
    pub paid: bool,
    pub count: i64,
    pub chosen: bool,
}

/// What others did with a message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Interaction {
    pub views: i64,
    pub reactions: Vec<Reaction>,
}

impl Interaction {
    fn parse(info: &Value) -> Self {
        let reactions = info["reactions"]["reactions"].as_array();
        Self {
            views: number(&info["view_count"]),
            reactions: reactions
                .into_iter()
                .flatten()
                .filter_map(|reaction| {
                    let mut item = Reaction::parse(&reaction["type"])?;
                    item.count = number(&reaction["total_count"]);
                    item.chosen = reaction["is_chosen"] == true;
                    Some(item)
                })
                .collect(),
        }
    }
}

/// A message that is destroyed after it was opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Once {
    /// Seconds that it is shown for, 0 is a single view.
    pub seconds: i32,
    /// Unix time in milliseconds when it is destroyed.
    pub until: Option<i64>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as i64
}

impl Once {
    fn parse(message: &Value) -> Option<Self> {
        let kind = &message["self_destruct_type"];
        let seconds = match text(&kind["@type"]) {
            "messageSelfDestructTypeTimer" => number(&kind["self_destruct_time"]).clamp(1, i32::MAX.into()) as i32,
            "messageSelfDestructTypeImmediately" => 0,
            _ => return None,
        };
        let left = message["self_destruct_in"].as_f64().filter(|left| *left > 0.);
        Some(Self { seconds, until: left.map(|left| now_ms() + (left * 1000.) as i64) })
    }

    pub(super) fn opened(&mut self) {
        if self.seconds > 0 && self.until.is_none() {
            self.until = Some(now_ms() + i64::from(self.seconds) * 1000);
        }
    }
}

#[derive(Clone, Default)]
pub struct Row {
    pub id: i64,
    pub user: Option<i64>,
    pub sender_chat: Option<i64>,
    pub outgoing: bool,
    pub content: Content,
    pub reply: Option<i64>,
    pub quote: String,
    pub timestamp: i64,
    pub status: &'static str,
    pub forward: Option<Forward>,
    pub interaction: Interaction,
    pub edited: bool,
    /// When it was edited last.
    pub changed: i64,
    pub pinned: bool,
    pub signature: String,
    pub via: Option<i64>,
    pub album: i64,
    pub once: Option<Once>,
    pub buttons: Vec<Vec<(String, Press)>>,
}

impl std::ops::Deref for Row {
    type Target = Content;

    fn deref(&self) -> &Content {
        &self.content
    }
}

pub(super) fn short(body: &str) -> String {
    body.chars().take(110).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

pub(super) fn preview(content: &Value) -> String {
    short(&Content::parse(content).body)
}

impl Row {
    pub(super) fn set_buttons(&mut self, markup: &Value) {
        self.buttons = buttons(markup);
    }

    /// It can stand in one grid with others that were sent together.
    pub fn in_grid(&self) -> bool {
        use super::Kind;
        self.album != 0
            && self.media.as_ref().is_some_and(|media| {
                !media.note && matches!(media.kind, Kind::Photo | Kind::Video | Kind::Animation)
            })
    }

    pub(super) fn new(message: &Value) -> Self {
        let origin = &message["forward_info"]["origin"];
        Self {
            id: number(&message["id"]),
            user: message["sender_id"]["user_id"].as_i64(),
            sender_chat: message["sender_id"]["chat_id"].as_i64(),
            outgoing: message["is_outgoing"] == true,
            content: Content::parse(&message["content"]),
            reply: message["reply_to"]["message_id"]
                .as_i64()
                .filter(|id| *id > 0 && message["reply_to"]["chat_id"] == message["chat_id"]),
            quote: text(&message["reply_to"]["quote"]["text"]["text"])
                .chars()
                .take(110)
                .collect(),
            timestamp: number(&message["date"]),
            status: match text(&message["sending_state"]["@type"]) {
                "messageSendingStatePending" => "Отправка…",
                "messageSendingStateFailed" => "Ошибка отправки",
                _ => "",
            },
            forward: origin.is_object().then(|| Forward {
                peer: origin["sender_user_id"]
                    .as_i64()
                    .map(Peer::User)
                    .or_else(|| origin["sender_chat_id"].as_i64().map(Peer::Chat))
                    .or_else(|| origin["chat_id"].as_i64().map(Peer::Chat)),
                name: [&origin["sender_name"], &origin["author_signature"]]
                    .into_iter()
                    .map(text)
                    .find(|name| !name.is_empty())
                    .unwrap_or_default()
                    .to_owned(),
            }),
            interaction: Interaction::parse(&message["interaction_info"]),
            edited: number(&message["edit_date"]) > 0,
            changed: number(&message["edit_date"]),
            pinned: message["is_pinned"] == true,
            signature: text(&message["author_signature"]).to_owned(),
            via: message["via_bot_user_id"].as_i64().filter(|id| *id != 0),
            album: text(&message["media_album_id"]).parse().unwrap_or(0),
            once: Once::parse(message),
            buttons: buttons(&message["reply_markup"]),
        }
    }
}

#[derive(Default)]
pub struct History {
    pub chat: i64,
    /// A topic of a forum, zero for the whole chat.
    pub topic: i64,
    pub rows: BTreeMap<i64, Arc<Row>>,
    pub loading: bool,
    pub end: bool,
    pub has_newer: bool,
    pub jump: Option<i64>,
    newer: bool,
    pub(super) generation: u64,
    pending_changes: HashMap<i64, Option<Content>>,
    anchor: i64,
    /// The last message that was read when the chat was opened.
    pub unread_from: Option<i64>,
}

impl History {
    /// Asks for messages around another one.
    pub(super) fn request(&self, from: i64, offset: i64, limit: i64) -> Value {
        let mut request = json!({"@type":"getChatHistory","chat_id":self.chat,"from_message_id":from,
            "offset":offset,"limit":limit,"only_local":false,
            "@extra":{"kind":"history","generation":self.generation}});
        if self.topic != 0 {
            request["@type"] = "getForumTopicHistory".into();
            request["forum_topic_id"] = self.topic.into();
        }
        request
    }

    pub(super) fn new(chat: i64, topic: i64, generation: u64) -> Self {
        Self {
            chat,
            topic,
            generation,
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub fn full(&self) -> bool {
        self.rows.len() >= MAX_HISTORY
    }

    pub(super) fn load(&mut self, newer: bool) -> Option<Value> {
        if self.chat == 0 || self.loading || (if newer { !self.has_newer } else { self.end }) {
            return None;
        }
        self.newer = newer;
        self.loading = true;
        self.anchor = (if newer {
            self.rows.last_key_value()
        } else {
            self.rows.first_key_value()
        })
        .map(|(&id, _)| id)
        .unwrap_or_default();
        let offset = if newer && self.anchor != 0 { -49 } else { 0 };
        Some(self.request(self.anchor, offset, 50))
    }

    pub(super) fn finish(&mut self, event: &Value) -> bool {
        self.loading = false;
        let changes = std::mem::take(&mut self.pending_changes);
        let Some(messages) = event["messages"].as_array() else {
            return false;
        };
        let mut advanced = false;
        for message in messages {
            if message["chat_id"] != self.chat {
                continue;
            }
            let mut row = Row::new(message);
            if let Some(change) = changes.get(&row.id) {
                let Some(content) = change else { continue };
                row.content = content.clone();
            }
            if self.anchor != 0
                && (if self.newer {
                    row.id <= self.anchor
                } else {
                    row.id >= self.anchor
                })
            {
                continue;
            }
            advanced = true;
            self.rows.entry(row.id).or_insert_with(|| Arc::new(row));
        }
        while self.rows.len() > MAX_HISTORY {
            if self.newer {
                self.rows.pop_first();
                self.end = false;
            } else {
                self.rows.pop_last();
                self.has_newer = true;
            }
        }
        if self.newer {
            self.has_newer = advanced && self.anchor != 0;
            return false;
        }
        self.end = !advanced;
        advanced && self.anchor == 0 && self.rows.len() < 20
    }

    pub(super) fn insert(&mut self, message: &Value) {
        if self.topic != 0 && super::forums::topic_of(message) != self.topic {
            return;
        }
        let row = Row::new(message);
        if self.has_newer && self.jump.is_some() && self.loading {
            return;
        }
        if self.has_newer
            && self
                .rows
                .last_key_value()
                .is_some_and(|(&id, _)| row.id > id)
        {
            return;
        }
        self.rows.insert(row.id, Arc::new(row));
        if self.rows.len() > MAX_HISTORY {
            self.rows.pop_first();
            self.end = false;
        }
    }

    pub(super) fn remove(&mut self, id: i64) {
        self.rows.remove(&id);
        if self.loading {
            self.pending_changes.insert(id, None);
        }
    }

    pub(super) fn edit(&mut self, id: i64, content: &Value) {
        let updated = Content::parse(content);
        if let Some(row) = self.rows.get_mut(&id) {
            Arc::make_mut(row).content = updated;
        } else if self.loading {
            self.pending_changes.insert(id, Some(updated));
        }
    }

    /// Changes something that is not the content.
    pub(super) fn touch(&mut self, id: i64, change: impl FnOnce(&mut Row)) -> bool {
        let row = self.rows.get_mut(&id);
        row.map(|row| change(Arc::make_mut(row))).is_some()
    }

    pub(super) fn interacted(&mut self, id: i64, info: &Value) -> bool {
        self.touch(id, |row| row.interaction = Interaction::parse(info))
    }
}

#[test]
fn reads_marks_and_authors() {
    let formatted = json!({"text":"🐱 кот t.me/a","entities":[
        {"offset":7,"length":6,"type":{"@type":"textEntityTypeUrl"}},
        {"offset":3,"length":3,"type":{"@type":"textEntityTypeBold"}}]});
    let found = marks(&formatted);
    let source = text(&formatted["text"]);
    assert_eq!((&source[found[0].0.clone()], &found[0].1), ("кот", &Mark::Bold));
    assert_eq!(found[1].1, Mark::Link("https://t.me/a".into()));
    let broken = json!({"text":"а","entities":[{"offset":90,"length":7,"type":{"@type":"textEntityTypeBold"}}]});
    assert!(marks(&broken).is_empty());
    let row = Row::new(&json!({"id":5,"edit_date":3,"media_album_id":"77",
        "content":{"@type":"messageAnimation","caption":{"text":""}},
        "forward_info":{"origin":{"@type":"messageOriginChannel","chat_id":-5,"author_signature":"Автор"}},
        "interaction_info":{"view_count":10,"reactions":{"reactions":[
            {"type":{"@type":"reactionTypeEmoji","emoji":"👍"},"total_count":2,"is_chosen":true}]}}}));
    assert!(row.label && row.edited && row.album == 77 && row.body == "GIF");
    assert_eq!(row.forward.unwrap().peer, Some(Peer::Chat(-5)));
    assert_eq!((row.interaction.views, row.interaction.reactions[0].count), (10, 2));
    assert!(Content::parse(&json!({"@type":"messagePinMessage"})).service);
}

#[test]
fn reads_previews_of_links_and_buttons() {
    let page = json!({"url":"https://example.com/a","site_name":"Example","title":"","author":"Автор",
        "description":{"text":"О чём"},"show_large_media":true,"type":{"@type":"linkPreviewTypeArticle",
            "photo":{"sizes":[{"photo":{"id":5,"size":100},"width":90,"height":60}]}}});
    let content = Content::parse(&json!({"@type":"messageText","text":{"text":"а"},"link_preview":page}));
    let page = content.page.unwrap();
    assert_eq!((page.title.as_str(), page.large, page.picture.as_ref().unwrap().id), ("Автор", true, 5));
    assert!(Content::parse(&json!({"@type":"messageText","text":{"text":"а"}})).page.is_none());
    let row = Row::new(&json!({"id":1,"reply_markup":{"@type":"replyMarkupInlineKeyboard","rows":[[
        {"text":"Да","type":{"@type":"inlineKeyboardButtonTypeCallback","data":"AQI="}},
        {"text":"Сайт","type":{"@type":"inlineKeyboardButtonTypeUrl","url":"https://a.b"}}],[]]}}));
    assert_eq!(row.buttons.len(), 1);
    assert_eq!(row.buttons[0][0].1, Press::Callback("AQI=".into()));
    assert_eq!(row.buttons[0][1].1, Press::Url("https://a.b".into()));
}

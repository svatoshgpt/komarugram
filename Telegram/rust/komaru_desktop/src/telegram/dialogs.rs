use super::*;

/// Lists of chats by their numbers, folders have their own ones.
pub const MAIN: i64 = 0;
pub const ARCHIVE: i64 = -1;

/// A place in a list.
#[derive(Clone, Copy, Debug)]
struct Place {
    list: i64,
    order: i64,
    pinned: bool,
}

pub(super) fn list_number(list: &Value) -> Option<i64> {
    match text(&list["@type"]) {
        "chatListMain" => Some(MAIN),
        "chatListArchive" => Some(ARCHIVE),
        "chatListFolder" => list["chat_folder_id"].as_i64().filter(|id| *id > 0),
        _ => None,
    }
}

fn list_value(list: i64) -> Value {
    match list {
        MAIN => json!({"@type":"chatListMain"}),
        ARCHIVE => json!({"@type":"chatListArchive"}),
        id => json!({"@type":"chatListFolder","chat_folder_id":id}),
    }
}

#[derive(Default)]
pub struct Dialog {
    pub title: String,
    pub(super) draft: drafts::DraftState,
    pub peer_id: Option<i64>,
    pub unread: u64,
    pub last_date: i64,
    pub last_outgoing: bool,
    pub last_read_outbox: i64,
    pub private: bool,
    pub channel: bool,
    pub(super) supergroup: bool,
    pub muted: bool,
    preview_override: Option<bool>,
    pinned_override: Option<bool>,
    /// The chat has its own sound, the rule for all such chats does not matter.
    loud: bool,
    /// Whether everybody can write in this group.
    pub can_write: bool,
    pub permissions: Value,
    /// Topics are shown when it has them.
    pub(super) as_topics: bool,
    pub photo: Option<std::path::PathBuf>,
    photo_id: i64,
    retry_after: Option<std::time::Instant>,
    pub preview: String,
    /// The preview is only a name of what was sent.
    pub label: bool,
    pub service: bool,
    pub media: Option<Media>,
    /// Emoji with their own images in the preview.
    pub custom: Vec<(std::ops::Range<usize>, i64)>,
    pub last_sender: Option<Peer>,
    pub forwarded: bool,
    pub face: Face,
    pub bot: Option<ManagingBot>,
    pub mentions: i64,
    pub reactions: i64,
    pub marked: bool,
    pub last_read_inbox: i64,
    pub(super) last_id: i64,
    places: Vec<Place>,
}

impl Dialog {
    fn notification_settings(&mut self, settings: &Value) {
        self.muted = number(&settings["mute_for"]) > 0;
        self.loud = settings["use_default_mute_for"] == false && !self.muted;
        self.preview_override = (settings["use_default_show_preview"] == false)
            .then(|| settings["show_preview"] == true);
        self.pinned_override = (settings["use_default_disable_pinned_message_notifications"] == false)
            .then(|| settings["disable_pinned_message_notifications"] != true);
    }

    fn place(&self, list: i64) -> Option<&Place> {
        self.places.iter().find(|place| place.list == list)
    }

    pub fn in_chat_list(&self) -> bool {
        !self.places.is_empty()
    }

    pub(super) fn order(&self, list: i64) -> i64 {
        self.place(list).map_or(0, |place| place.order)
    }

    pub fn pinned(&self, list: i64) -> bool {
        self.place(list).is_some_and(|place| place.pinned)
    }

    /// Whether it is in one of the lists.
    pub fn listed(&self, list: i64) -> bool {
        self.order(list) > 0
    }

    pub fn last_message(&self) -> i64 {
        self.last_id
    }

    pub fn last_read(&self) -> bool {
        self.last_id > 0 && self.last_read_outbox >= self.last_id
    }

    fn photo(&mut self, file: &Value) {
        self.photo_id = number(&file["id"]);
        self.retry_after = None;
        self.photo = (file["local"]["is_downloading_completed"] == true)
            .then(|| std::path::PathBuf::from(text(&file["local"]["path"])))
            .filter(|path| path.is_absolute());
    }

    fn position(&mut self, position: &Value) {
        let Some(list) = list_number(&position["list"]) else {
            return;
        };
        self.places.retain(|place| place.list != list);
        let order = &position["order"];
        let order = order.as_str().and_then(|s| s.parse().ok()).unwrap_or_else(|| number(order));
        if order > 0 {
            self.places.push(Place { list, order, pinned: position["is_pinned"] == true });
        }
    }

    fn positions(&mut self, positions: &Value) {
        self.places.clear();
        for position in positions.as_array().into_iter().flatten() {
            self.position(position);
        }
    }

    pub(super) fn last(&mut self, message: &Value) {
        self.last_id = number(&message["id"]);
        self.last_date = number(&message["date"]);
        self.last_outgoing = message["is_outgoing"] == true;
        self.last_sender = Peer::sender(&message["sender_id"]);
        self.forwarded = message["forward_info"].is_object();
        self.content(&message["content"]);
    }

    pub(super) fn content(&mut self, content: &Value) {
        let content = Content::parse(content);
        self.preview = history::short(&content.body);
        self.custom = content
            .marks
            .iter()
            .filter_map(|(range, mark)| match mark {
                Mark::Custom(id) if range.end <= self.preview.len() => Some((range.clone(), *id)),
                _ => None,
            })
            .collect();
        self.label = content.label;
        self.service = content.service;
        self.media = content.media;
    }
}

/// A bot that answers in the chat instead of its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagingBot {
    pub user: i64,
    pub paused: bool,
    pub can_reply: bool,
    pub url: String,
}

impl ManagingBot {
    fn parse(bar: &Value) -> Option<Self> {
        Some(Self {
            user: bar["bot_user_id"].as_i64()?,
            paused: bar["is_bot_paused"] == true,
            can_reply: bar["can_bot_reply"] == true,
            url: text(&bar["manage_url"]).to_owned(),
        })
    }
}

#[derive(Clone, Copy)]
pub enum ChatTarget {
    Previous,
    Next,
    First,
    Last,
    Pinned(usize),
    Saved,
}

impl Session {
    pub fn shortcut_chat(&self, target: ChatTarget) -> Option<i64> {
        let current = || self.order.iter().position(|&id| id == self.history.chat);
        match target {
            ChatTarget::First => self.order.first().copied(),
            ChatTarget::Last => self.order.last().copied(),
            ChatTarget::Next => self.order.get(current().map_or(0, |i| i + 1)).copied(),
            ChatTarget::Previous => self
                .order
                .get(current().unwrap_or(self.order.len()).checked_sub(1)?)
                .copied(),
            ChatTarget::Pinned(n) => self
                .order
                .iter()
                .copied()
                .filter(|id| {
                    self.dialogs
                        .get(id)
                        .is_some_and(|d| d.pinned(self.list()))
                })
                .nth(n),
            ChatTarget::Saved => self.dialogs.iter().find_map(|(&id, d)| {
                (self.my_id != 0 && d.private && d.peer_id == Some(self.my_id)).then_some(id)
            }),
        }
    }

    /// The list that is shown.
    pub fn list(&self) -> i64 {
        if self.archived { ARCHIVE } else { self.folder }
    }

    pub fn load_more(&mut self) {
        self.load_list(self.list());
    }

    pub(super) fn load_list(&mut self, list: i64) {
        let page = self.pages.entry(list).or_default();
        if self.stage != Stage::Ready || page.loading || page.end {
            return;
        }
        page.loading = true;
        self.requests.push(
            json!({"@type":"loadChats","chat_list":list_value(list),"limit":60,
            "@extra":{"kind":"chats","page":list}}),
        );
    }

    /// The numbers of folders in the order they are shown, with all chats.
    pub fn folders(&self) -> Vec<i64> {
        let mut list: Vec<_> = self.account.folders.iter().map(|folder| folder.id).collect();
        let at = usize::try_from(self.account.main_position).unwrap_or(0).min(list.len());
        list.insert(at, MAIN);
        list
    }

    pub(super) fn folders_changed(&mut self) {
        let known: Vec<_> = self.account.folders.iter().map(|folder| folder.id).collect();
        if !known.contains(&self.folder) {
            self.folder = MAIN;
            self.reorder = true;
        }
        for id in known {
            if !self.pages.contains_key(&id) {
                self.load_list(id);
            }
        }
    }

    pub fn open_folder_list(&mut self, folder: i64) {
        if (self.archived || self.folder != folder) && self.folders().contains(&folder) {
            self.archived = false;
            self.folder = folder;
            self.reorder = true;
            self.error = None;
            if !self.dialogs.values().any(|d| d.listed(folder)) {
                self.load_more();
            }
        }
    }

    /// How many chats have something new and whether all of them are muted.
    pub fn list_unread(&self, list: i64) -> (usize, bool) {
        let fresh = |d: &&Dialog| d.listed(list) && (d.unread > 0 || d.marked);
        let mut count = 0;
        let mut muted = true;
        for dialog in self.dialogs.values().filter(fresh) {
            count += 1;
            muted &= dialog.muted;
        }
        (count, muted)
    }

    pub fn loading_chats(&self) -> bool {
        self.pages.get(&self.list()).is_some_and(|page| page.loading)
    }

    pub fn more_available(&self) -> bool {
        self.pages.get(&self.list()).is_none_or(|page| !page.end && !page.loading)
    }

    pub fn my_user(&self) -> i64 {
        self.my_id
    }

    pub fn my_name(&self) -> &str {
        self.users.get(&self.my_id).map_or("", String::as_str)
    }

    pub fn my_username(&self) -> Option<&str> {
        self.usernames.get(&self.my_id).map(|name| &**name)
    }

    /// The chat with saved messages.
    pub fn my_chat(&self) -> Option<i64> {
        let mine = |d: &Dialog| self.my_id != 0 && d.private && d.peer_id == Some(self.my_id);
        self.dialogs.iter().find(|(_, d)| mine(d)).map(|(id, _)| *id)
    }

    pub fn request_my_chat(&mut self) {
        if self.my_id != 0 && self.my_chat().is_none() {
            self.requests
                .push(json!({"@type":"createPrivateChat","user_id":self.my_id,"force":false}));
        }
    }

    pub fn read_all(&mut self) {
        self.requests
            .push(json!({"@type":"readChatList","chat_list":{"@type":"chatListMain"}}));
    }

    /// Names of chats from the archive and whether they have something new.
    pub fn archived_names(&self) -> Vec<(&str, bool)> {
        let mut list: Vec<_> = self.dialogs.values().filter(|d| d.listed(ARCHIVE)).collect();
        list.sort_by_key(|d| std::cmp::Reverse(d.order(ARCHIVE)));
        list.iter().take(16).map(|d| (d.title.as_str(), d.unread > 0 || d.marked)).collect()
    }

    pub fn archived_unread(&self) -> usize {
        self.dialogs.values().filter(|d| d.listed(ARCHIVE) && (d.unread > 0 || d.marked)).count()
    }

    pub fn switch_list(&mut self) {
        self.archived = !self.archived;
        self.reorder = true;
        self.error = None;
        if !self
            .dialogs
            .values()
            .any(|d| d.listed(self.list()))
        {
            self.load_more();
        }
    }

    pub fn select(&mut self, id: i64) {
        if self.history.chat != id || self.history.topic != 0 {
            self.start_chat(id, 0);
        }
    }

    pub(super) fn start_chat(&mut self, id: i64, topic: i64) {
        if self.stage != Stage::Ready || !self.dialogs.contains_key(&id) {
            return;
        }
        self.reset_creation();
        self.close_manage();
        self.stop_actions();
        if self.history.chat != 0 {
            self.save_draft(self.history.chat);
            self.pinned = None;
            self.profile(false);
            self.requests
                .push(json!({"@type":"closeChat","chat_id":self.history.chat}));
        }
        self.gifs(false);
        self.stop_media();
        self.history = History::new(id, topic, self.history.generation + 1);
        self.load_keyboard();
        let unread = self.thread().map_or((0, 0), |dialog| (dialog.unread, dialog.last_read_inbox));
        self.history.unread_from = (unread.0 > 0 && unread.1 > 0).then_some(unread.1);
        self.error = None;
        self.requests.push(json!({"@type":"openChat","chat_id":id,"@extra":{"kind":"open","generation":self.history.generation}}));
        self.reload_pin();
        self.older();
    }

    pub fn deselect(&mut self) {
        self.close_manage();
        self.reset_creation();
        self.stop_actions();
        self.gifs(false);
        self.stop_media();
        if self.history.chat != 0 {
            self.save_draft(self.history.chat);
            self.pinned = None;
            self.profile(false);
            self.requests
                .push(json!({"@type":"closeChat","chat_id":self.history.chat}));
            self.history = History::new(0, 0, self.history.generation + 1);
        }
    }

    pub fn visible_photos(&mut self, range: std::ops::Range<usize>) -> Vec<Value> {
        if self.stage != Stage::Ready {
            return Vec::new();
        }
        let now = std::time::Instant::now();
        let mut requests = Vec::new();
        let visible = std::iter::once(self.history.chat)
            .chain(
                self.order
                    .iter()
                    .skip(range.start)
                    .take(range.len())
                    .copied(),
            )
            .chain(self.search.public.iter().copied().take(range.len()))
            .collect::<Vec<_>>();
        let mut removed = std::collections::HashSet::new();
        self.loading_photos.retain(|&(chat, file), _| {
            let keep = visible.contains(&chat)
                && self.dialogs.get(&chat).is_some_and(|d| d.photo_id == file);
            if !keep {
                removed.insert(file);
            }
            keep
        });
        for file in removed {
            if !self.loading_photos.keys().any(|&(_, f)| f == file)
                && !self.attachments.downloading(file)
            {
                requests.push(
                    json!({"@type":"cancelDownloadFile","file_id":file,"only_if_pending":false}),
                );
            }
        }
        for id in visible {
            if self.loading_photos.len() >= 6 {
                break;
            }
            let Some(d) = self.dialogs.get(&id) else {
                continue;
            };
            if d.photo_id <= 0
                || d.photo.is_some()
                || d.retry_after.is_some_and(|t| t > now)
                || self.loading_photos.contains_key(&(id, d.photo_id))
            {
                continue;
            }
            self.photo_token += 1;
            self.loading_photos
                .insert((id, d.photo_id), self.photo_token);
            requests.push(json!({"@type":"downloadFile","file_id":d.photo_id,
                "priority":4,"offset":0,"limit":0,"synchronous":true,
                "@extra":{"kind":"avatar","chat":id,"file":d.photo_id,"token":self.photo_token}}));
        }
        requests
    }

    pub(super) fn finish_photo(&mut self, event: &Value) {
        let id = number(&event["@extra"]["chat"]);
        let file = number(&event["@extra"]["file"]);
        if self
            .loading_photos
            .get(&(id, file))
            .is_none_or(|&n| event["@extra"]["token"] != n)
        {
            return;
        }
        self.loading_photos.remove(&(id, file));
        let Some(d) = self.dialogs.get_mut(&id) else {
            return;
        };
        if d.photo_id != file {
            return;
        }
        if event["@type"] == "file" && number(&event["id"]) == file {
            d.photo(event);
        }
        if d.photo.is_none() {
            d.retry_after = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        }
    }

    pub fn pause_bot(&mut self, chat: i64, paused: bool) {
        if let Some(bot) = self.dialogs.get_mut(&chat).and_then(|dialog| dialog.bot.as_mut()) {
            bot.paused = paused;
            self.requests.push(json!({"@type":"toggleBusinessConnectedBotChatIsPaused",
                "chat_id":chat,"is_paused":paused}));
        }
    }

    pub fn remove_bot(&mut self, chat: i64) {
        if let Some(dialog) = self.dialogs.get_mut(&chat) {
            dialog.bot = None;
            self.requests
                .push(json!({"@type":"removeBusinessConnectedBotFromChat","chat_id":chat}));
        }
    }

    pub fn older(&mut self) {
        if let Some(request) = self.history.load(false) {
            self.requests.push(request);
        }
    }

    pub fn newer(&mut self) {
        if let Some(request) = self.history.load(true) {
            self.requests.push(request);
        }
    }

    pub fn latest(&mut self) {
        if self.history.chat != 0 {
            self.history = History::new(self.history.chat, self.history.topic, self.history.generation + 1);
            self.older();
        }
    }

    pub fn take_requests(&mut self) -> Vec<Value> {
        if self.reorder {
            let list = self.list();
            self.order.clear();
            if let Some(results) = &self.search_results {
                self.order
                    .extend(results.iter().filter(|id| self.dialogs.contains_key(id)));
            } else {
                self.order.extend(
                    self.dialogs
                        .iter()
                        .filter(|(_, d)| d.listed(list))
                        .map(|(&id, _)| id),
                );
                self.order.sort_unstable_by_key(|&id| {
                    std::cmp::Reverse((self.dialogs[&id].order(list), id))
                });
            }
            self.reorder = false;
        }
        std::mem::take(&mut self.requests)
    }

    pub(super) fn update_dialog(&mut self, kind: &str, event: &Value) -> bool {
        if kind == "updateNewChat" {
            let chat = &event["chat"];
            let kind = &chat["type"];
            let mut d = Dialog {
                title: text(&chat["title"]).to_owned(),
                private: kind["user_id"].is_i64(),
                supergroup: kind["supergroup_id"].is_i64(),
                channel: kind["is_channel"] == true,
                as_topics: chat["view_as_topics"] == true,
                permissions: chat["permissions"].clone(),
                can_write: chat["permissions"]["can_send_basic_messages"] != false,
                last_read_outbox: number(&chat["last_read_outbox_message_id"]),
                peer_id: kind["user_id"]
                    .as_i64()
                    .or_else(|| kind["supergroup_id"].as_i64())
                    .or_else(|| kind["basic_group_id"].as_i64()),
                unread: chat["unread_count"].as_u64().unwrap_or_default(),
                ..Default::default()
            };
            d.draft.receive(&chat["draft_message"]);
            d.photo(&chat["photo"]["small"]);
            d.face = Face::parse(&chat["photo"], chat);
            d.bot = ManagingBot::parse(&chat["business_bot_manage_bar"]);
            d.mentions = number(&chat["unread_mention_count"]);
            d.reactions = number(&chat["unread_reaction_count"]);
            d.marked = chat["is_marked_as_unread"] == true;
            d.notification_settings(&chat["notification_settings"]);
            d.last_read_inbox = number(&chat["last_read_inbox_message_id"]);
            d.positions(&chat["positions"]);
            d.last(&chat["last_message"]);
            self.dialogs.insert(number(&chat["id"]), d);
            self.reorder = true;
            return true;
        }
        let Some(d) = self.dialogs.get_mut(&number(&event["chat_id"])) else {
            return false;
        };
        match kind {
            "updateChatTitle" => d.title = text(&event["title"]).to_owned(),
            "updateChatReadOutbox" => {
                d.last_read_outbox = number(&event["last_read_outbox_message_id"])
            }
            "updateChatPhoto" => {
                d.photo(&event["photo"]["small"]);
                let photo = Face::parse(&event["photo"], event);
                d.face = Face { photo: photo.photo, mini: photo.mini, ..d.face.clone() };
            }
            "updateChatViewAsTopics" => d.as_topics = event["view_as_topics"] == true,
            "updateChatPermissions" => {
                d.permissions = event["permissions"].clone();
                d.can_write = event["permissions"]["can_send_basic_messages"] != false;
            }
            "updateChatEmojiStatus" => d.face.status = presence::emoji_status(&event["emoji_status"]),
            "updateChatBusinessBotManageBar" => {
                d.bot = ManagingBot::parse(&event["business_bot_manage_bar"]);
            }
            "updateChatUnreadMentionCount" | "updateMessageMentionRead" => {
                d.mentions = number(&event["unread_mention_count"]);
            }
            "updateChatUnreadReactionCount" => d.reactions = number(&event["unread_reaction_count"]),
            "updateChatIsMarkedAsUnread" => d.marked = event["is_marked_as_unread"] == true,
            "updateChatNotificationSettings" => {
                d.notification_settings(&event["notification_settings"]);
            }
            "updateChatReadInbox" => {
                d.unread = event["unread_count"].as_u64().unwrap_or_default();
                d.last_read_inbox = number(&event["last_read_inbox_message_id"]);
            }
            "updateChatPosition" => {
                d.position(&event["position"]);
                self.reorder = true;
            }
            "updateChatLastMessage" | "updateChatDraftMessage" => {
                if kind == "updateChatLastMessage" {
                    d.last(&event["last_message"]);
                } else if !self
                    .sending
                    .values()
                    .any(|(chat, _)| event["chat_id"] == *chat)
                {
                    d.draft.receive(&event["draft_message"]);
                }
                d.positions(&event["positions"]);
                self.reorder = true;
            }
            _ => return false,
        }
        true
    }
}

/// Hidden words stay hidden outside of the chat.
fn without_spoilers(content: &Content) -> String {
    let hidden: Vec<_> = content.marks.iter().filter(|(_, mark)| *mark == Mark::Spoiler).map(|(range, _)| range).collect();
    let chars = content.body.char_indices();
    chars.map(|(i, c)| if hidden.iter().any(|range| range.contains(&i)) { '▒' } else { c }).collect()
}

impl Session {
    pub fn notification_text(&self, message: &Value, active: bool) -> Option<String> {
        let chat = number(&message["chat_id"]);
        let dialog = self.dialogs.get(&chat)?;
        let sender = number(&message["sender_id"]["user_id"]);
        if self.stage != Stage::Ready || message["is_outgoing"] == true
            || (sender != 0 && sender == self.my_id) || dialog.muted
            || (active && self.history.chat == chat)
            || number(&message["id"]) <= dialog.last_read_inbox
            || !message["scheduling_state"].is_null()
            || !message["sending_state"].is_null()
        {
            return None;
        }
        let index = if dialog.private { 0 } else if dialog.channel { 2 } else { 1 };
        let (enabled, preview) = self.scope(index)?;
        let content = &message["content"];
        if !(enabled || dialog.loud) || (content["@type"] == "messagePinMessage"
            && !dialog.pinned_override.unwrap_or_else(|| self.pins_enabled(index)))
            || (content["@type"] == "messageContactRegistered" && self.option("disable_contact_registered_notifications"))
        {
            return None;
        }
        Some(if dialog.preview_override.unwrap_or(preview) {
            let content = Content::parse(content);
            history::short(&without_spoilers(&content))
        } else {
            String::new()
        })
    }

    pub fn notification_reply(&mut self, chat: i64, topic: i64, message: i64, body: &str) -> bool {
        if self.stage != Stage::Ready || !self.dialogs.contains_key(&chat)
            || self.writing(chat) != Writing::Allowed || body.trim().is_empty() || body.chars().count() > 4096
        {
            return false;
        }
        let place = (topic != 0).then(|| json!({"@type":"messageTopicForum","forum_topic_id":topic}));
        self.requests.push(json!({"@type":"sendMessage","chat_id":chat,"topic_id":place,
            "reply_to":{"@type":"inputMessageReplyToMessage","message_id":message},
            "input_message_content":{"@type":"inputMessageText","clear_draft":false,
                "text":{"@type":"formattedText","text":body,"entities":[]}}}));
        true
    }
}

#[test]
fn desktop_notifications_respect_scope_and_chat() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":7,"type":{"@type":"chatTypePrivate","user_id":7}}}));
    let mut m = json!({"id":8,"chat_id":7,"content":{"@type":"messageText","text":{"text":"hello"}}});
    let scope = |mute, show| json!({"@type":"updateScopeNotificationSettings",
        "scope":{"@type":"notificationSettingsScopePrivateChats"},
        "notification_settings":{"mute_for":mute,"show_preview":show}});
    assert_eq!(s.notification_text(&m, false), None);
    s.apply(&scope(0, true));
    s.history.chat = 7;
    assert_eq!(s.notification_text(&m, true), None);
    assert_eq!(s.notification_text(&m, false).as_deref(), Some("hello"));
    m["content"]["text"]["entities"] = json!([{"offset":1,"length":2,"type":{"@type":"textEntityTypeSpoiler"}}]);
    assert_eq!(s.notification_text(&m, false).as_deref(), Some("h▒▒lo"));
    s.apply(&scope(0, false));
    assert_eq!(s.notification_text(&m, false).as_deref(), Some(""));
    s.apply(&scope(20, true));
    assert_eq!(s.notification_text(&m, false), None);
    s.apply(&json!({"@type":"updateChatNotificationSettings","chat_id":7,
        "notification_settings":{"use_default_mute_for":false,"mute_for":0}}));
    assert!(s.notification_text(&m, false).is_some());
    s.apply(&json!({"@type":"updateChatNotificationSettings","chat_id":7,
        "notification_settings":{"use_default_mute_for":true,"mute_for":0}}));
    assert_eq!(s.notification_text(&m, false), None);
    s.apply(&scope(0, true));
    m["is_outgoing"] = json!(true);
    assert_eq!(s.notification_text(&m, false), None);
    m["is_outgoing"] = json!(false);
    s.mute_chat(7, true);
    assert_eq!(s.notification_text(&m, false), None);
    s.history.chat = 42;
    assert!(s.notification_reply(7, 3, 8, "answer"));
    let reply = s.take_requests().pop().unwrap();
    assert_eq!(reply["reply_to"]["message_id"], 8);
    assert_eq!(reply["topic_id"]["forum_topic_id"], 3);
    assert_eq!(reply["input_message_content"]["clear_draft"], false);
    assert_eq!(s.history.chat, 42);
}

//! What the settings read and change on the server.

use super::*;

/// The settings of privacy in the order of the original.
pub const PRIVACY: [&str; 13] = [
    "ShowPhoneNumber",
    "ShowStatus",
    "ShowProfilePhoto",
    "ShowLinkInForwardedMessages",
    "AllowCalls",
    "AllowPrivateVoiceAndVideoNoteMessages",
    "ShowBirthdate",
    "AutosaveGifts",
    "ShowBio",
    "ShowProfileAudio",
    "AllowChatInvites",
    "AllowFindingByPhoneNumber",
    "AllowPeerToPeerCalls",
];

const SCOPES: [&str; 3] = [
    "notificationSettingsScopePrivateChats",
    "notificationSettingsScopeGroupChats",
    "notificationSettingsScopeChannelChats",
];

const RULE: &str = "userPrivacySettingRule";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Everyone,
    Contacts,
    Nobody,
}

impl Who {
    pub const ALL: [Who; 3] = [Who::Everyone, Who::Contacts, Who::Nobody];

    fn rule(self) -> &'static str {
        match self {
            Who::Everyone => "AllowAll",
            Who::Contacts => "AllowContacts",
            Who::Nobody => "RestrictAll",
        }
    }
}

/// The main rule and exceptions, which are before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Privacy {
    pub who: Who,
    exceptions: Vec<Value>,
}

impl Privacy {
    fn parse(rules: &Value) -> Self {
        let mut result = Self { who: Who::Nobody, exceptions: vec![] };
        for rule in rules.as_array().into_iter().flatten() {
            let kind = text(&rule["@type"]).trim_start_matches(RULE);
            if let Some(who) = Who::ALL.into_iter().find(|who| who.rule() == kind) {
                result.who = who;
                break;
            }
            result.exceptions.push(rule.clone());
        }
        result
    }

    fn kind(allow: bool) -> String {
        format!("{RULE}{}", if allow { "AllowUsers" } else { "RestrictUsers" })
    }

    /// Users that are always allowed or never.
    pub fn users(&self, allow: bool) -> Vec<i64> {
        let kind = Self::kind(allow);
        self.exceptions
            .iter()
            .filter(|rule| rule["@type"] == kind)
            .flat_map(|rule| rule["user_ids"].as_array().into_iter().flatten().map(number))
            .collect()
    }

    pub fn with_users(&self, allow: bool, users: &[i64]) -> Self {
        let mut result = self.clone();
        let kinds = [Self::kind(allow), Self::kind(!allow)];
        result.exceptions.retain_mut(|rule| {
            if rule["@type"] == kinds[1] {
                // One user can't be in both lists.
                let left: Vec<i64> =
                    self.users(!allow).into_iter().filter(|id| !users.contains(id)).collect();
                rule["user_ids"] = json!(left);
                return !left.is_empty();
            }
            rule["@type"] != kinds[0]
        });
        if !users.is_empty() {
            result.exceptions.insert(0, json!({"@type":kinds[0],"user_ids":users}));
        }
        result
    }

    fn rules(&self) -> Value {
        let mut rules = self.exceptions.clone();
        rules.push(json!({"@type":format!("{RULE}{}", self.who.rule())}));
        json!({"@type":"userPrivacySettingRules","rules":rules})
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: i64,
    pub current: bool,
    pub name: String,
    pub app: String,
    pub place: String,
    pub date: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Website {
    pub id: i64,
    pub domain: String,
    pub about: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub id: i64,
    pub name: String,
    /// The name of its icon.
    pub icon: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Me {
    pub first: String,
    pub last: String,
    pub phone: String,
    pub username: String,
    pub bio: String,
    /// The day, the month and the year, which can be 0.
    pub birthday: Option<(i64, i64, i64)>,
    pub premium: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Password {
    pub on: bool,
    pub hint: String,
}

/// What is not told to others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ghost {
    pub read: bool,
    pub online: bool,
    pub typing: bool,
    pub read_after_send: bool,
}

#[derive(Default)]
pub struct Account {
    pub privacy: HashMap<&'static str, Privacy>,
    pub devices: Option<Vec<Device>>,
    pub websites: Option<Vec<Website>>,
    pub blocked: Vec<i64>,
    pub blocked_count: Option<i64>,
    pub password: Option<Password>,
    pub ttl_days: Option<i64>,
    pub auto_delete: Option<i64>,
    archive: Option<Value>,
    unknown: Option<Value>,
    pub folders: Vec<Folder>,
    pub(super) main_position: i64,
    pub recommended: Vec<(String, String, Value)>,
    /// The folder that is being changed, its number is 0 when it is new.
    pub draft: Option<(i64, Value)>,
    scopes: [Option<Value>; 3],
    options: HashMap<String, bool>,
    pub me: Me,
    /// Sizes of files by their types, the largest first.
    pub storage: Option<Vec<(String, i64)>>,
    pub stars: Option<i64>,
    pub transactions: Option<Vec<(i64, i64)>>,
    pub features: Vec<String>,
    /// Is shown once.
    pub notice: Option<[&'static str; 2]>,
    pub ghost: Ghost,
    online: bool,
    viewed: HashMap<i64, i64>,
    typing: Option<(i64, std::time::Instant)>,
}

fn list<T>(data: &Value, parse: impl Fn(&Value) -> T) -> Vec<T> {
    data.as_array().into_iter().flatten().map(parse).collect()
}

/// 64-bit numbers come as strings.
fn long(value: &Value) -> i64 {
    text(value).parse().unwrap_or_else(|_| number(value))
}

fn joined(parts: &[&str], by: &str) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(by)
}

/// A new folder without chats.
fn empty_folder() -> Value {
    json!({"@type":"chatFolder",
        "name":{"@type":"chatFolderName","text":{"@type":"formattedText","text":"","entities":[]},"animate_custom_emoji":true},
        "color_id":-1,"is_shareable":false,
        "pinned_chat_ids":[],"included_chat_ids":[],"excluded_chat_ids":[],
        "exclude_muted":false,"exclude_read":false,"exclude_archived":false,
        "include_contacts":false,"include_non_contacts":false,"include_bots":false,
        "include_groups":false,"include_channels":false})
}

impl Session {
    fn ask(&mut self, what: &str, mut request: Value) {
        if self.stage != Stage::Ready {
            return;
        }
        request["@extra"] = json!({"kind":"account","what":what});
        self.requests.push(request);
    }

    /// Changes something and then reads it again.
    fn change(&mut self, reload: &str, mut request: Value) {
        if self.stage != Stage::Ready {
            return;
        }
        request["@extra"] = json!({"kind":"account","what":"done","reload":reload});
        self.requests.push(request);
    }

    /// Asks the server for one part of the settings.
    pub fn load_account(&mut self, what: &str) {
        let me = json!({"@type":"messageSenderUser","user_id":self.my_id});
        let simple = |kind: &str| json!({"@type":kind});
        match what {
            "privacy" => {
                for (i, key) in PRIVACY.iter().enumerate() {
                    self.ask(
                        &format!("rule {i}"),
                        json!({"@type":"getUserPrivacySettingRules",
                            "setting":{"@type":format!("userPrivacySetting{key}")}}),
                    );
                }
                for part in ["blocked", "password", "ttl", "auto", "archive", "unknown", "websites"] {
                    self.load_account(part);
                }
                self.load_account("devices");
            }
            "blocked" => self.ask(
                what,
                json!({"@type":"getBlockedMessageSenders","block_list":{"@type":"blockListMain"},
                    "offset":0,"limit":100}),
            ),
            "password" => self.ask(what, simple("getPasswordState")),
            "ttl" => self.ask(what, simple("getAccountTtl")),
            "auto" => self.ask(what, simple("getDefaultMessageAutoDeleteTime")),
            "archive" => self.ask(what, simple("getArchiveChatListSettings")),
            "unknown" => self.ask(what, simple("getNewChatPrivacySettings")),
            "websites" => self.ask(what, simple("getConnectedWebsites")),
            "devices" => self.ask(what, simple("getActiveSessions")),
            "recommended" => self.ask(what, simple("getRecommendedChatFolders")),
            "me" => {
                self.ask(what, json!({"@type":"getUserFullInfo","user_id":self.my_id}));
            }
            "storage" => self.ask(what, json!({"@type":"getStorageStatistics","chat_limit":0})),
            "stars" => self.ask(
                what,
                json!({"@type":"getStarTransactions","owner_id":me,"subscription_id":"",
                    "offset":"","limit":50}),
            ),
            "features" => self.ask(what, simple("getPremiumFeatures")),
            "scopes" => {
                for (i, scope) in SCOPES.iter().enumerate() {
                    self.ask(
                        &format!("scope {i}"),
                        json!({"@type":"getScopeNotificationSettings","scope":{"@type":scope}}),
                    );
                }
            }
            _ => {}
        }
    }

    pub(super) fn account_reply(&mut self, event: &Value) {
        let what = text(&event["@extra"]["what"]).to_owned();
        if event["@type"] == "error" {
            self.account.draft = self.account.draft.take().filter(|_| what != "draft");
            // Reading fails silently, the line just stays without a value.
            if !matches!(what.as_str(), "done" | "password set" | "draft") {
                return;
            }
            let message = text(&event["message"]);
            let wait = number(&event["code"]) == 429 || message.starts_with("FRESH_");
            self.account.notice = Some(match message {
                "USERNAME_INVALID" => ["Это имя пользователя недопустимо.", "This username is invalid."],
                "USERNAME_OCCUPIED" | "USERNAME_PURCHASE_AVAILABLE" => {
                    ["Это имя пользователя уже занято.", "This username is already taken."]
                }
                "PASSWORD_HASH_INVALID" => ["Неверный пароль.", "Wrong password."],
                "ABOUT_TOO_LONG" => ["Слишком длинный текст.", "The text is too long."],
                "PREMIUM_ACCOUNT_REQUIRED" => {
                    ["Нужна подписка Telegram Premium.", "Telegram Premium is required."]
                }
                _ if wait => ["Сейчас нельзя, попробуйте позже.", "Not possible now, try later."],
                _ => ["Не удалось изменить настройку.", "Could not change the setting."],
            });
            // The old value is shown again.
            let reload = text(&event["@extra"]["reload"]).to_owned();
            self.load_account(&reload);
            return;
        }
        let account = &mut self.account;
        match what.as_str() {
            "done" => {
                let reload = text(&event["@extra"]["reload"]).to_owned();
                self.load_account(&reload);
            }
            "blocked" => {
                account.blocked_count = Some(number(&event["total_count"]));
                account.blocked = list(&event["senders"], |sender| {
                    sender["user_id"].as_i64().or(sender["chat_id"].as_i64()).unwrap_or_default()
                });
            }
            "password" | "password set" => {
                account.password = Some(Password {
                    on: event["has_password"] == true,
                    hint: text(&event["password_hint"]).to_owned(),
                });
                if what == "password set" {
                    account.notice = Some(["Готово.", "Done."]);
                }
            }
            "ttl" => account.ttl_days = Some(number(&event["days"])),
            "auto" => account.auto_delete = Some(number(&event["time"])),
            "archive" => account.archive = Some(event.clone()),
            "unknown" => account.unknown = Some(event.clone()),
            "websites" => {
                account.websites = Some(list(&event["websites"], |site| Website {
                    id: long(&site["id"]),
                    domain: text(&site["domain_name"]).to_owned(),
                    about: joined(
                        &[text(&site["browser"]), text(&site["platform"]), text(&site["location"])],
                        ", ",
                    ),
                }));
            }
            "devices" => {
                let mut devices = list(&event["sessions"], |s| Device {
                    id: long(&s["id"]),
                    current: s["is_current"] == true,
                    name: joined(&[text(&s["device_model"])], ""),
                    app: joined(
                        &[text(&s["application_name"]), text(&s["application_version"])],
                        " ",
                    ),
                    place: joined(&[text(&s["ip_address"]), text(&s["location"])], " – "),
                    date: number(&s["last_active_date"]),
                });
                devices.sort_by_key(|d| (!d.current, std::cmp::Reverse(d.date)));
                account.devices = Some(devices);
            }
            "recommended" => {
                account.recommended = list(&event["chat_folders"], |entry| {
                    (
                        text(&entry["folder"]["name"]["text"]["text"]).to_owned(),
                        text(&entry["description"]).to_owned(),
                        entry["folder"].clone(),
                    )
                });
            }
            "draft" => {
                if let Some((_, folder)) = &mut account.draft {
                    *folder = event.clone();
                }
            }
            "me" => Self::read_me(account, event),
            "storage" => {
                let mut sizes: HashMap<String, i64> = HashMap::new();
                for chat in event["by_chat"].as_array().into_iter().flatten() {
                    for part in chat["by_file_type"].as_array().into_iter().flatten() {
                        let kind = text(&part["file_type"]["@type"]).trim_start_matches("fileType");
                        *sizes.entry(kind.to_owned()).or_default() += number(&part["size"]);
                    }
                }
                let mut sizes: Vec<_> = sizes.into_iter().filter(|(_, size)| *size > 0).collect();
                sizes.sort_by_key(|(name, size)| (std::cmp::Reverse(*size), name.clone()));
                account.storage = Some(sizes);
            }
            "stars" => {
                account.stars = Some(number(&event["star_amount"]["star_count"]));
                account.transactions = Some(list(&event["transactions"], |t| {
                    (number(&t["star_amount"]["star_count"]), number(&t["date"]))
                }));
            }
            "features" => {
                account.features = list(&event["features"], |feature| {
                    text(&feature["@type"]).trim_start_matches("premiumFeature").to_owned()
                });
            }
            _ => {
                let mut parts = what.split(' ');
                let (kind, index) = (parts.next(), parts.next().and_then(|i| i.parse().ok()));
                let index: usize = index.unwrap_or(usize::MAX);
                match kind {
                    Some("rule") => {
                        if let Some(key) = PRIVACY.get(index) {
                            account.privacy.insert(key, Privacy::parse(&event["rules"]));
                        }
                    }
                    Some("scope") => {
                        if let Some(scope) = account.scopes.get_mut(index) {
                            *scope = Some(event.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn read_me(account: &mut Account, info: &Value) {
        account.me.bio = text(&info["bio"]["text"]).to_owned();
        let date = &info["birthdate"];
        account.me.birthday = date
            .is_object()
            .then(|| (number(&date["day"]), number(&date["month"]), number(&date["year"])));
    }

    /// Updates that are kept for the settings.
    pub(super) fn account_update(&mut self, event: &Value) {
        let account = &mut self.account;
        match text(&event["@type"]) {
            "updateChatFolders" => {
                account.main_position = number(&event["main_chat_list_position"]);
                account.folders = list(&event["chat_folders"], |folder| Folder {
                    id: number(&folder["id"]),
                    name: text(&folder["name"]["text"]["text"]).to_owned(),
                    icon: text(&folder["icon"]["name"]).to_owned(),
                });
            }
            "updateOwnedStarCount" => {
                account.stars = Some(number(&event["star_count"]["star_count"]));
            }
            "updateOption" if event["value"]["@type"] == "optionValueBoolean" => {
                account
                    .options
                    .insert(text(&event["name"]).to_owned(), event["value"]["value"] == true);
            }
            "updateUser" if number(&event["user"]["id"]) == self.my_id => {
                let user = &event["user"];
                let me = &mut account.me;
                me.first = text(&user["first_name"]).to_owned();
                me.last = text(&user["last_name"]).to_owned();
                me.phone = text(&user["phone_number"]).to_owned();
                me.username = text(&user["usernames"]["editable_username"]).to_owned();
                me.premium = user["is_premium"] == true;
            }
            "updateUserFullInfo" if number(&event["user_id"]) == self.my_id => {
                Self::read_me(account, &event["user_full_info"]);
            }
            "updateScopeNotificationSettings" => {
                let scope = &event["scope"]["@type"];
                if let Some(i) = SCOPES.iter().position(|kind| scope == kind) {
                    account.scopes[i] = Some(event["notification_settings"].clone());
                }
            }
            "updateUserPrivacySettingRules" => {
                let kind = text(&event["setting"]["@type"]).trim_start_matches("userPrivacySetting");
                if let Some(key) = PRIVACY.iter().find(|key| **key == kind) {
                    account.privacy.insert(key, Privacy::parse(&event["rules"]["rules"]));
                }
            }
            _ => {}
        }
    }

    pub fn set_privacy(&mut self, index: usize, privacy: Privacy) {
        let Some(key) = PRIVACY.get(index) else {
            return;
        };
        let request = json!({"@type":"setUserPrivacySettingRules",
            "setting":{"@type":format!("userPrivacySetting{key}")},"rules":privacy.rules()});
        self.account.privacy.insert(key, privacy);
        self.change("privacy", request);
    }

    pub fn end_session(&mut self, id: i64) {
        self.change("devices", json!({"@type":"terminateSession","session_id":id.to_string()}));
    }

    pub fn end_other_sessions(&mut self) {
        self.change("devices", json!({"@type":"terminateAllOtherSessions"}));
    }

    pub fn disconnect_website(&mut self, id: i64) {
        self.change("websites", json!({"@type":"disconnectWebsite","website_id":id.to_string()}));
    }

    pub fn block(&mut self, id: i64, block: bool) {
        let sender = if id > 0 {
            json!({"@type":"messageSenderUser","user_id":id})
        } else {
            json!({"@type":"messageSenderChat","chat_id":id})
        };
        let to = if block { json!({"@type":"blockListMain"}) } else { Value::Null };
        self.change(
            "blocked",
            json!({"@type":"setMessageSenderBlockList","sender_id":sender,"block_list":to}),
        );
    }

    pub fn set_account_ttl(&mut self, days: i64) {
        self.account.ttl_days = Some(days);
        self.change(
            "ttl",
            json!({"@type":"setAccountTtl","ttl":{"@type":"accountTtl","days":days}}),
        );
    }

    pub fn set_auto_delete(&mut self, seconds: i64) {
        self.account.auto_delete = Some(seconds);
        self.change(
            "auto",
            json!({"@type":"setDefaultMessageAutoDeleteTime",
                "message_auto_delete_time":{"@type":"messageAutoDeleteTime","time":seconds}}),
        );
    }

    pub fn archives_unknown(&self) -> Option<bool> {
        let settings = self.account.archive.as_ref()?;
        Some(settings["archive_and_mute_new_chats_from_unknown_users"] == true)
    }

    pub fn archive_unknown(&mut self, on: bool) {
        self.change_archive("archive_and_mute_new_chats_from_unknown_users", on);
    }

    fn change_archive(&mut self, name: &str, on: bool) {
        let Some(mut settings) = self.account.archive.clone() else {
            return;
        };
        settings[name] = json!(on);
        strip(&mut settings);
        self.account.archive = Some(settings.clone());
        self.change(
            "archive",
            json!({"@type":"setArchiveChatListSettings","settings":settings}),
        );
    }

    /// Whether everyone can write first.
    pub fn messages_from_all(&self) -> Option<bool> {
        Some(self.account.unknown.as_ref()?["allow_new_chats_from_unknown_users"] == true)
    }

    pub fn set_messages_from_all(&mut self, on: bool) {
        let Some(mut settings) = self.account.unknown.clone() else {
            return;
        };
        settings["allow_new_chats_from_unknown_users"] = json!(on);
        strip(&mut settings);
        self.account.unknown = Some(settings.clone());
        self.change("unknown", json!({"@type":"setNewChatPrivacySettings","settings":settings}));
    }

    pub fn clear_payment_info(&mut self) {
        self.change("", json!({"@type":"deleteSavedOrderInfo"}));
        self.change("", json!({"@type":"deleteSavedCredentials"}));
    }

    pub fn option(&self, name: &str) -> bool {
        self.account.options.get(name).copied().unwrap_or(false)
    }

    pub fn set_option(&mut self, name: &str, on: bool) {
        self.account.options.insert(name.to_owned(), on);
        self.change(
            "",
            json!({"@type":"setOption","name":name,
                "value":{"@type":"optionValueBoolean","value":on}}),
        );
    }

    /// An empty new password turns it off.
    pub fn set_password(&mut self, old: &str, new: &str, hint: &str) {
        self.ask(
            "password set",
            json!({"@type":"setPassword","old_password":old,"new_password":new,"new_hint":hint,
                "set_recovery_email_address":false,"new_recovery_email_address":""}),
        );
    }

    /// Notifications of private chats, groups and channels: whether they are
    /// on and whether they show the text.
    pub fn scope(&self, index: usize) -> Option<(bool, bool)> {
        let scope = self.account.scopes.get(index)?.as_ref()?;
        Some((number(&scope["mute_for"]) == 0, scope["show_preview"] == true))
    }

    pub(super) fn pins_enabled(&self, index: usize) -> bool {
        self.account.scopes[index].as_ref().is_some_and(|s| s["disable_pinned_message_notifications"] != true)
    }

    pub fn scope_pinned(&self) -> bool {
        self.account
            .scopes
            .iter()
            .flatten()
            .any(|scope| scope["disable_pinned_message_notifications"] != true)
    }

    fn change_scope(&mut self, index: usize, name: &str, value: Value) {
        let Some(Some(mut settings)) = self.account.scopes.get(index).cloned() else {
            return;
        };
        settings[name] = value;
        strip(&mut settings);
        self.account.scopes[index] = Some(settings.clone());
        self.change(
            "scopes",
            json!({"@type":"setScopeNotificationSettings","scope":{"@type":SCOPES[index]},
                "notification_settings":settings}),
        );
    }

    pub fn set_scope(&mut self, index: usize, on: bool) {
        // As in the original, forever is the largest number.
        self.change_scope(index, "mute_for", json!(if on { 0 } else { i32::MAX }));
    }

    pub fn set_scope_preview(&mut self, index: usize, on: bool) {
        self.change_scope(index, "show_preview", json!(on));
    }

    pub fn set_scope_pinned(&mut self, on: bool) {
        for index in 0..SCOPES.len() {
            self.change_scope(index, "disable_pinned_message_notifications", json!(!on));
        }
    }

    pub fn set_name(&mut self, first: &str, last: &str) {
        self.change("", json!({"@type":"setName","first_name":first,"last_name":last}));
    }

    pub fn set_bio(&mut self, bio: &str) {
        self.change("me", json!({"@type":"setBio","bio":bio}));
    }

    pub fn set_photo(&mut self, path: &str) {
        self.change("me", json!({"@type":"setProfilePhoto","is_public":false,"photo":{
            "@type":"inputChatPhotoStatic","photo":{"@type":"inputFileLocal","path":path}}}));
    }

    pub fn set_username(&mut self, username: &str) {
        self.change("", json!({"@type":"setUsername","username":username}));
    }

    pub fn set_birthday(&mut self, date: Option<(i64, i64, i64)>) {
        let date = date.map(|(day, month, year)| {
            json!({"@type":"birthdate","day":day,"month":month,"year":year})
        });
        self.change("me", json!({"@type":"setBirthdate","birthdate":date}));
    }

    /// Deletes files of the types from the cache, of every type when there are
    /// none.
    pub fn clear_storage(&mut self, kinds: &[&str]) {
        let kinds: Vec<_> =
            kinds.iter().map(|kind| json!({"@type":format!("fileType{kind}")})).collect();
        self.account.storage = None;
        self.change(
            "storage",
            json!({"@type":"optimizeStorage","size":0,"ttl":0,"count":0,"immunity_delay":0,
                "file_types":kinds,"chat_ids":[],"exclude_chat_ids":[],
                "return_deleted_file_statistics":false,"chat_limit":0}),
        );
    }

    pub fn new_folder(&mut self, folder: Option<Value>) {
        self.account.draft = Some((0, folder.unwrap_or_else(empty_folder)));
    }

    pub fn open_folder(&mut self, id: i64) {
        self.account.draft = Some((id, Value::Null));
        self.ask("draft", json!({"@type":"getChatFolder","chat_folder_id":id}));
    }

    pub fn save_folder(&mut self) -> bool {
        let Some((id, mut folder)) = self.account.draft.clone() else {
            return false;
        };
        let any = |names: &[&str]| {
            names.iter().any(|name| {
                folder[*name] == true || folder[*name].as_array().is_some_and(|ids| !ids.is_empty())
            })
        };
        let named = !text(&folder["name"]["text"]["text"]).trim().is_empty();
        let chosen = any(&[
            "pinned_chat_ids",
            "included_chat_ids",
            "include_contacts",
            "include_non_contacts",
            "include_bots",
            "include_groups",
            "include_channels",
        ]);
        if !named || !chosen {
            self.account.notice = Some(if named {
                ["Выберите чаты или их виды для папки.", "Please choose at least one chat for this folder."]
            } else {
                ["Введите название папки.", "Enter a name for the folder."]
            });
            return false;
        }
        strip(&mut folder);
        self.change(
            "recommended",
            if id == 0 {
                json!({"@type":"createChatFolder","folder":folder})
            } else {
                json!({"@type":"editChatFolder","chat_folder_id":id,"folder":folder})
            },
        );
        self.account.draft = None;
        true
    }

    pub fn delete_folder(&mut self, id: i64) {
        self.account.draft = None;
        self.change(
            "recommended",
            json!({"@type":"deleteChatFolder","chat_folder_id":id,"leave_chat_ids":[]}),
        );
    }

    pub fn move_folder_up(&mut self, id: i64) {
        let Some(at) = self.account.folders.iter().position(|f| f.id == id).filter(|at| *at > 0)
        else {
            return;
        };
        self.account.folders.swap(at, at - 1);
        let ids: Vec<_> = self.account.folders.iter().map(|folder| folder.id).collect();
        let position = self.account.main_position;
        self.change(
            "",
            json!({"@type":"reorderChatFolders","chat_folder_ids":ids,
                "main_chat_list_position":position}),
        );
    }

    /// The other side sees that the messages are read.
    pub fn read_history(&mut self, forced: bool) {
        let chat = self.history.chat;
        if self.stage != Stage::Ready || chat == 0 || (self.account.ghost.read && !forced) {
            return;
        }
        let seen = self.account.viewed.get(&chat).copied().unwrap_or_default();
        let ids: Vec<i64> = self
            .history
            .rows
            .values()
            .rev()
            .take_while(|row| row.id > seen)
            .filter(|row| !row.outgoing && row.id > 0)
            .take(100)
            .map(|row| row.id)
            .collect();
        let Some(&last) = ids.first() else {
            return;
        };
        self.account.viewed.insert(chat, last);
        self.requests.push(json!({"@type":"viewMessages","chat_id":chat,"message_ids":ids,
            "source":{"@type":if self.history.topic == 0 { "messageSourceChatHistory" } else { "messageSourceForumTopicHistory" }},"force_read":true}));
    }

    /// The window is active or not.
    pub fn set_active(&mut self, active: bool) {
        let online = active && !self.account.ghost.online;
        if self.stage == Stage::Ready && self.account.online != online {
            self.account.online = online;
            self.requests.push(json!({"@type":"setOption","name":"online",
                "value":{"@type":"optionValueBoolean","value":online}}));
        }
    }

    pub fn typed(&mut self) {
        self.acting("chatActionTyping");
    }

    /// Tells others what is done here.
    pub fn acting(&mut self, action: &str) {
        const REPEAT: std::time::Duration = std::time::Duration::from_secs(5);
        let chat = self.history.chat;
        let now = std::time::Instant::now();
        let recent =
            self.account.typing.is_some_and(|(id, at)| id == chat && now < at + REPEAT);
        let writable = self.dialogs.get(&chat).is_some_and(|d| !d.channel);
        if self.stage != Stage::Ready || !writable || recent || self.account.ghost.typing {
            return;
        }
        self.account.typing = Some((chat, now));
        self.requests.push(json!({"@type":"sendChatAction","chat_id":chat,
            "business_connection_id":"","action":{"@type":action}}));
    }
}

fn strip(value: &mut Value) {
    if let Some(fields) = value.as_object_mut() {
        fields.remove("@extra");
        fields.remove("@client_id");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Session {
        let mut s = Session { stage: Stage::Ready, my_id: 7, ..Default::default() };
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":10,"title":"A",
            "type":{"@type":"chatTypePrivate","user_id":10}}}));
        s
    }

    fn answer(s: &mut Session, mut reply: Value) -> Value {
        let request = s.take_requests().into_iter().next().unwrap();
        reply["@extra"] = request["@extra"].clone();
        s.apply(&reply);
        request
    }

    #[test]
    fn privacy_keeps_exceptions() {
        let rules = json!([{"@type":"userPrivacySettingRuleAllowUsers","user_ids":[1,2]},
            {"@type":"userPrivacySettingRuleAllowChatMembers","chat_ids":[-5]},
            {"@type":"userPrivacySettingRuleRestrictUsers","user_ids":[3]},
            {"@type":"userPrivacySettingRuleAllowContacts"},
            {"@type":"userPrivacySettingRuleRestrictAll"}]);
        let mut privacy = Privacy::parse(&rules);
        assert_eq!((privacy.who, privacy.users(true)), (Who::Contacts, vec![1, 2]));
        privacy.who = Who::Nobody;
        // The third user moves from one list to the other.
        let privacy = privacy.with_users(true, &[2, 3]);
        assert_eq!((privacy.users(true), privacy.users(false)), (vec![2, 3], vec![]));
        let rules = privacy.rules();
        let kinds = list(&rules["rules"], |rule| text(&rule["@type"]).to_owned());
        assert_eq!(kinds.len(), 3);
        assert!(kinds[1].ends_with("AllowChatMembers") && kinds[2].ends_with("RestrictAll"));
        assert_eq!(Privacy::parse(&json!([])).who, Who::Nobody);
        let mut s = ready();
        s.set_privacy(1, privacy.clone());
        let request = answer(&mut s, json!({"@type":"ok"}));
        assert_eq!(request["setting"]["@type"], "userPrivacySettingShowStatus");
        // Everything is read again.
        assert!(s.take_requests().len() > PRIVACY.len());
        assert_eq!(s.account.privacy[PRIVACY[1]], privacy);
    }

    #[test]
    fn errors_are_shown_and_values_return() {
        let mut s = ready();
        s.set_account_ttl(30);
        assert_eq!(s.account.ttl_days, Some(30));
        let request = answer(&mut s, json!({"@type":"error","code":400,"message":"BAD"}));
        assert_eq!(request["ttl"]["days"], 30);
        assert!(s.account.notice.take().is_some());
        answer(&mut s, json!({"@type":"accountTtl","days":365}));
        assert_eq!(s.account.ttl_days, Some(365));
        s.load_account("stars");
        answer(&mut s, json!({"@type":"error","code":400,"message":"BAD"}));
        assert!(s.account.notice.is_none() && s.error.is_none());
    }

    #[test]
    fn devices_are_sorted_and_ended() {
        let mut s = ready();
        s.load_account("devices");
        answer(
            &mut s,
            json!({"@type":"sessions","sessions":[
                {"id":"5","device_model":"Old","last_active_date":5},
                {"id":"9007199254740993","device_model":"New","last_active_date":9,
                    "ip_address":"1.2.3.4","location":"X"},
                {"id":"1","is_current":true,"device_model":"This","last_active_date":1}]}),
        );
        let devices = s.account.devices.clone().unwrap();
        let names: Vec<_> = devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["This", "New", "Old"]);
        assert_eq!(devices[1].place, "1.2.3.4 – X");
        s.end_session(devices[1].id);
        assert_eq!(s.take_requests()[0]["session_id"], "9007199254740993");
    }

    #[test]
    fn folders_need_a_name_and_chats() {
        let mut s = ready();
        s.new_folder(None);
        assert!(!s.save_folder());
        let folder = &mut s.account.draft.as_mut().unwrap().1;
        folder["name"]["text"]["text"] = json!("Работа");
        assert!(!s.save_folder());
        s.account.draft.as_mut().unwrap().1["include_groups"] = json!(true);
        assert!(s.save_folder() && s.account.draft.is_none());
        assert_eq!(s.take_requests()[0]["@type"], "createChatFolder");
        s.apply(&json!({"@type":"updateChatFolders","main_chat_list_position":0,"chat_folders":[
            {"id":2,"name":{"text":{"text":"A"}}},{"id":3,"name":{"text":{"text":"B"}}}]}));
        assert_eq!(s.take_requests().len(), 2);
        s.move_folder_up(3);
        assert_eq!(s.take_requests()[0]["chat_folder_ids"], json!([3, 2]));
        s.move_folder_up(3);
        assert!(s.take_requests().is_empty());
        s.open_folder(2);
        answer(&mut s, json!({"@type":"chatFolder","include_bots":true,"name":{"text":{"text":"A"}}}));
        assert!(s.save_folder());
        let request = s.take_requests().remove(0);
        assert_eq!((&request["@type"], &request["chat_folder_id"]), (&json!("editChatFolder"), &json!(2)));
        assert!(request["folder"].get("@extra").is_none());
    }

    #[test]
    fn scopes_storage_and_me() {
        let mut s = ready();
        assert!(s.scope(0).is_none());
        s.set_scope(0, false);
        assert!(s.take_requests().is_empty());
        s.load_account("scopes");
        answer(&mut s, json!({"@type":"scopeNotificationSettings","mute_for":0,"show_preview":true,"sound_id":"4"}));
        assert_eq!(s.scope(0), Some((true, true)));
        s.set_scope(0, false);
        let request = s.take_requests().pop().unwrap();
        assert_eq!(request["notification_settings"]["sound_id"], "4");
        assert_eq!(s.scope(0), Some((false, true)));
        s.load_account("storage");
        answer(
            &mut s,
            json!({"by_chat":[
                {"by_file_type":[{"file_type":{"@type":"fileTypePhoto"},"size":5},
                    {"file_type":{"@type":"fileTypeVideo"},"size":9}]},
                {"by_file_type":[{"file_type":{"@type":"fileTypePhoto"},"size":7}]}]}),
        );
        assert_eq!(s.account.storage, Some(vec![("Photo".into(), 12), ("Video".into(), 9)]));
        s.apply(&json!({"@type":"updateUser","user":{"id":7,"first_name":"A","phone_number":"79",
            "usernames":{"editable_username":"me","active_usernames":["me"]}}}));
        s.apply(&json!({"@type":"updateUserFullInfo","user_id":7,"user_full_info":{
            "bio":{"text":"hi"},"birthdate":{"day":1,"month":2}}}));
        let me = &s.account.me;
        assert_eq!((me.username.as_str(), me.bio.as_str()), ("me", "hi"));
        assert_eq!(me.birthday, Some((1, 2, 0)));
    }

    #[test]
    fn a_ghost_tells_nothing() {
        let mut s = ready();
        s.select(10);
        s.take_requests();
        for (id, out) in [(1, false), (2, true), (3, false)] {
            s.apply(&json!({"@type":"updateNewMessage","message":{"id":id,"chat_id":10,
                "is_outgoing":out,"content":{"@type":"messageText","text":{"text":"x"}}}}));
        }
        s.account.ghost = Ghost { read: true, online: true, typing: true, read_after_send: false };
        s.read_history(false);
        s.set_active(true);
        s.typed();
        assert!(s.take_requests().is_empty());
        s.read_history(true);
        assert_eq!(s.take_requests()[0]["message_ids"], json!([3, 1]));
        s.account.ghost = Ghost::default();
        s.read_history(false);
        s.set_active(true);
        s.set_active(true);
        s.typed();
        s.typed();
        let kinds = list(&json!(s.take_requests()), |r| text(&r["@type"]).to_owned());
        assert_eq!(kinds, ["setOption", "sendChatAction"]);
    }
}

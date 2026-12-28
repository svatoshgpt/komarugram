//! Search for chats and messages, by `dialogs_widget.cpp`.

use super::*;

/// A message that was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub id: i64,
    pub chat: i64,
    pub sender: Option<Peer>,
    pub date: i64,
    pub body: String,
    pub label: bool,
}

/// Tabs over the results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchTab {
    #[default]
    Chats,
    Channels,
    Apps,
    Posts,
    Photos,
    Videos,
    Links,
    Files,
    Music,
    Voice,
}

impl SearchTab {
    pub const ALL: [Self; 10] = [
        Self::Chats, Self::Channels, Self::Apps, Self::Posts, Self::Photos, Self::Videos, Self::Links, Self::Files, Self::Music, Self::Voice,
    ];

    fn filter(self) -> &'static str {
        match self {
            Self::Chats | Self::Channels | Self::Apps | Self::Posts => "searchMessagesFilterEmpty",
            Self::Photos => "searchMessagesFilterPhoto",
            Self::Videos => "searchMessagesFilterVideo",
            Self::Links => "searchMessagesFilterUrl",
            Self::Files => "searchMessagesFilterDocument",
            Self::Music => "searchMessagesFilterAudio",
            Self::Voice => "searchMessagesFilterVoiceNote",
        }
    }
}

#[derive(Default)]
pub struct Search {
    pub tab: SearchTab,
    pub query: String,
    /// Chats that are not in the list of chats.
    pub public: Vec<i64>,
    /// A chat that was found by its number.
    pub by_id: Option<i64>,
    pub total: i64,
    pub expanded: [bool; 2],
    pub posts_started: bool,
    pub posts_error: Option<String>,
    next: String,
    loading: bool,
    inside: Option<i64>,
    groups: std::collections::HashSet<i64>,
}

/// Numbers of chats that a text can mean, `-100` stands before groups in the Bot API.
fn numbers(query: &str) -> Vec<i64> {
    let digits = query.strip_prefix('-').unwrap_or(query);
    if digits.len() < 5 || digits.len() > 16 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    let Ok(number) = query.parse::<i64>() else {
        return Vec::new();
    };
    if number < 0 {
        return vec![number];
    }
    let group = format!("-100{digits}").parse().ok();
    [Some(number), group, Some(-number)].into_iter().flatten().collect()
}

impl Session {
    fn hits(event: &Value, chat: Option<i64>) -> Vec<Hit> {
        let messages = event["messages"].as_array().into_iter().flatten();
        messages
            .filter(|m| chat.is_none_or(|chat| m["chat_id"] == chat) && number(&m["id"]) > 0)
            .take(50)
            .map(|m| {
                let content = Content::parse(&m["content"]);
                Hit {
                    id: number(&m["id"]),
                    chat: number(&m["chat_id"]),
                    sender: Peer::sender(&m["sender_id"]),
                    date: number(&m["date"]),
                    body: history::short(&content.body),
                    label: content.label,
                }
            })
            .collect()
    }

    pub(super) fn search_group(&mut self, group: &Value) {
        let id = number(&group["id"]);
        self.group_usernames.insert(id, text(&group["usernames"]["active_usernames"][0]).to_owned());
        self.members.insert(id, number(&group["member_count"]));
    }

    pub fn chat_username(&self, id: i64) -> &str {
        let Some(d) = self.dialogs.get(&id) else { return "" };
        let Some(peer) = d.peer_id else { return "" };
        if d.private {
            self.usernames.get(&peer).map_or("", AsRef::as_ref)
        } else if d.supergroup {
            self.group_usernames.get(&peer).map_or("", String::as_str)
        } else {
            ""
        }
    }

    pub fn app_users(&self, id: i64) -> Option<i64> {
        let user = self.dialogs.get(&id).filter(|d| d.private)?.peer_id?;
        self.web_apps.get(&user).copied()
    }

    fn reset_search(&mut self, query: &str) {
        self.message_hits.clear();
        self.search_sequence += 1;
        self.reorder = true;
        self.error = None;
        self.searching = false;
        self.search_results = None;
        self.search = Search { tab: self.search.tab, query: query.trim().to_owned(), ..Default::default() };
    }

    pub fn search_messages(&mut self, query: &str) {
        self.reset_search(query);
        if self.stage == Stage::Ready && self.history.chat != 0 && !self.search.query.is_empty() {
            self.search.inside = Some(self.history.chat);
            self.request_page();
        }
    }

    pub fn local_search(&mut self, query: &str) {
        self.reset_search(query);
        let tab = self.search.tab;
        let query = self.search.query.trim_start_matches('@').to_lowercase();
        if self.stage != Stage::Ready || (query.is_empty() && !matches!(tab, SearchTab::Channels | SearchTab::Apps)) {
            return;
        }
        let mut ids = Vec::new();
        if matches!(tab, SearchTab::Chats | SearchTab::Channels | SearchTab::Apps) {
            for (&id, d) in &self.dialogs {
                if !d.in_chat_list() || (tab == SearchTab::Channels && !d.channel)
                    || (tab == SearchTab::Apps && self.app_users(id).is_none()) {
                    continue;
                }
                let title = d.title.to_lowercase();
                let name = self.chat_username(id).to_lowercase();
                if query.split_whitespace().all(|q| name.starts_with(q)
                    || title.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(q))) {
                    ids.push(id);
                }
            }
            ids.sort_unstable_by_key(|&id| {
                let d = &self.dialogs[&id];
                std::cmp::Reverse((d.order(MAIN).max(d.order(ARCHIVE)), id))
            });
        }
        self.search_results = Some(ids);
    }

    pub fn search(&mut self, query: &str) {
        self.local_search(query);
        let query = query.trim();
        let tab = self.search.tab;
        if self.search_results.is_none() || tab == SearchTab::Posts {
            return;
        }
        let seq = self.search_sequence;
        if query.is_empty() {
            if tab == SearchTab::Apps {
                self.requests.push(json!({"@type":"getTopChats","category":{"@type":"topChatCategoryWebAppBots"},
                    "limit":30,"@extra":{"kind":"found","part":"used","seq":seq}}));
                self.requests.push(json!({"@type":"getGrossingWebAppBots","offset":"","limit":50,
                    "@extra":{"kind":"found","part":"popular","seq":seq}}));
            }
            self.ask_search_groups();
            return;
        }
        if tab != SearchTab::Apps {
            self.request_page();
        }
        if !matches!(tab, SearchTab::Chats | SearchTab::Channels | SearchTab::Apps) {
            return;
        }
        self.ask_search_groups();
        self.searching = true;
        self.requests.push(json!({"@type":"searchPublicChats","query":query,
            "@extra":{"kind":"found","part":"public","seq":seq}}));
        let wanted = numbers(query);
        if tab == SearchTab::Chats {
            if let Some(known) = wanted.iter().find(|id| self.dialogs.contains_key(id)) {
                self.search.by_id = Some(*known);
            } else {
                for id in wanted {
                    let mut request = if id > 0 {
                        json!({"@type":"createPrivateChat","user_id":id,"force":false})
                    } else {
                        json!({"@type":"getChat","chat_id":id})
                    };
                    request["@extra"] = json!({"kind":"found","part":"number","seq":seq});
                    self.requests.push(request);
                }
            }
        }
        self.requests.push(json!({"@type":"searchChatsOnServer","query":query,"limit":60,
            "@extra":{"kind":"search","part":"local","seq":seq}}));
    }

    fn ask_search_groups(&mut self) {
        if self.search.tab != SearchTab::Channels && self.search.tab != SearchTab::Chats {
            return;
        }
        for id in self.search.public.iter().chain(self.search_results.iter().flatten()) {
            if let Some(d) = self.dialogs.get(id)
                && d.supergroup && let Some(group) = d.peer_id
                && (!self.group_usernames.contains_key(&group) || self.members.get(&group) == Some(&0))
                && self.search.groups.insert(group)
            {
                self.requests.push(json!({"@type":"getSupergroup","supergroup_id":group,
                    "@extra":{"kind":"found","part":"group","seq":self.search_sequence}}));
            }
        }
    }

    pub fn start_posts(&mut self) {
        if self.stage == Stage::Ready && self.search.tab == SearchTab::Posts && self.search_results.is_some()
            && !self.search.query.is_empty() && !self.search.posts_started {
            self.search.posts_started = true;
            self.request_page();
        }
    }

    pub fn has_more_hits(&self) -> bool {
        !self.search.loading && !self.search.next.is_empty()
    }

    pub fn more_hits(&mut self) -> bool {
        if !self.has_more_hits() {
            return false;
        }
        self.request_page();
        true
    }

    fn request_page(&mut self) {
        let seq = self.search_sequence;
        let search = &mut self.search;
        search.loading = true;
        self.searching = true;
        let query = &search.query;
        let offset = &search.next;
        let request = if let Some(chat) = search.inside {
            json!({"@type":"searchChatMessages","chat_id":chat,"query":query,"limit":50,
                "from_message_id":offset.parse::<i64>().unwrap_or_default(),"offset":0,
                "@extra":{"kind":"message_search","part":"messages","seq":seq,"chat":chat}})
        } else if search.tab == SearchTab::Posts {
            json!({"@type":"searchPublicPosts","query":query,"offset":offset,"limit":50,"star_count":0,
                "@extra":{"kind":"found","part":"messages","seq":seq}})
        } else {
            let mut request = json!({"@type":"searchMessages","chat_list":null,"query":query,"offset":offset,"limit":50,
                "filter":{"@type":search.tab.filter()},"min_date":0,"max_date":0,
                "@extra":{"kind":"found","part":"messages","seq":seq}});
            if search.tab == SearchTab::Channels {
                request["chat_type_filter"] = json!({"@type":"searchMessagesChatTypeFilterChannel"});
            }
            request
        };
        self.requests.push(request);
    }

    pub(super) fn found_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        if extra["seq"] != self.search_sequence || (self.search_results.is_none()
            && (self.search.inside != Some(self.history.chat) || extra["chat"] != self.history.chat)) {
            return;
        }
        let error = event["@type"] == "error";
        let ids = || event["chat_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64);
        match text(&extra["part"]) {
            "messages" if self.search.loading => {
                self.search.loading = false;
                self.searching = false;
                if error {
                    self.search.next.clear();
                    if self.search.posts_started {
                        self.search.posts_error = Some(match number(&event["code"]) {
                            429 | 402 => "LIMIT".to_owned(),
                            403 => "PREMIUM".to_owned(),
                            _ => text(&event["message"]).to_owned(),
                        });
                    }
                    return;
                }
                if self.search.tab == SearchTab::Posts && event["are_limits_exceeded"] == true {
                    self.search.next.clear();
                    self.search.posts_error = Some("LIMIT".to_owned());
                    return;
                }
                let next = if self.search.inside.is_some() {
                    let id = number(&event["next_from_message_id"]);
                    if id > 0 { id.to_string() } else { String::new() }
                } else {
                    text(&event["next_offset"]).to_owned()
                };
                self.search.next = if next == self.search.next { String::new() } else { next };
                let mut known: std::collections::HashSet<_> = self.message_hits.iter().map(|m| (m.chat, m.id)).collect();
                for hit in Self::hits(event, self.search.inside) {
                    if self.search.tab == SearchTab::Channels && self.search.inside.is_none()
                        && !self.dialogs.get(&hit.chat).is_some_and(|d| d.channel) {
                        continue;
                    }
                    if known.insert((hit.chat, hit.id)) {
                        self.message_hits.push(hit);
                    }
                }
                self.search.total = self.search.total.max(number(&event["total_count"])).max(self.message_hits.len() as i64);
            }
            "local" | "used" => {
                self.searching = false;
                let mut local = self.search_results.take().unwrap_or_default();
                if event["chat_ids"].is_array() && extra["part"] == "used" {
                    local.clear();
                }
                for id in ids() {
                    if !local.contains(&id) && self.dialogs.get(&id).is_some_and(|d| d.in_chat_list()
                        || !self.search.public.contains(&id)) {
                        local.push(id);
                    }
                }
                self.search_results = Some(local);
                self.reorder = true;
                self.ask_search_groups();
            }
            "public" | "popular" if !error => {
                let mut unique = std::collections::HashSet::new();
                self.search.public = ids().filter(|id| unique.insert(*id)
                    && self.dialogs.get(id).is_some_and(|d| !d.in_chat_list())).collect();
                if extra["part"] == "popular" {
                    for id in event["user_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64) {
                        if !unique.insert(id) { continue; }
                        if !self.dialogs.contains_key(&id) {
                            self.requests.push(json!({"@type":"createPrivateChat","user_id":id,"force":false,
                                "@extra":{"kind":"found","part":"app","seq":self.search_sequence}}));
                        }
                        self.search.public.push(id);
                    }
                }
                self.ask_search_groups();
            }
            "group" if !error => self.search_group(event),
            "number" | "app" if !error => {
                self.update_dialog("updateNewChat", &json!({"chat":event}));
                if extra["part"] == "number" {
                    self.search.by_id = Some(number(&event["id"]));
                }
            }
            _ => {}
        }
    }
}

#[test]
fn chats_are_found_by_their_numbers() {
    assert_eq!(numbers("7824705137"), [7824705137, -1007824705137, -7824705137]);
    assert_eq!(numbers("-1001234567890"), [-1001234567890]);
    assert!(numbers("1234").is_empty() && numbers("12a4567").is_empty() && numbers("99999999999999999999").is_empty());
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.search("7824705137");
    let requests = s.take_requests();
    let wanted = requests.iter().find(|r| r["@type"] == "createPrivateChat").unwrap();
    assert_eq!(wanted["user_id"], 7824705137i64);
    s.apply(&json!({"@type":"chat","id":7824705137i64,"title":"","type":{"user_id":7824705137i64},"@extra":wanted["@extra"]}));
    assert_eq!(s.search.by_id, Some(7824705137));
    s.search("7824705137");
    assert_eq!(s.search.by_id, Some(7824705137));
    assert!(s.take_requests().iter().all(|r| r["@type"] != "createPrivateChat"));
}

#[test]
fn local_and_public_search_use_positions_and_separate_names() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":7,"title":"Шахед Admin","type":{"user_id":7},
        "positions":[{"list":{"@type":"chatListArchive"},"order":"1"}]}}));
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":-7,"type":{"supergroup_id":7,"is_channel":true}}}));
    s.apply(&json!({"@type":"updateUser","user":{"id":7,"usernames":{"active_usernames":["myname"]}}}));
    s.search("шахед");
    let requests = s.take_requests();
    assert_eq!(s.order, [7]);
    let public = requests.iter().find(|r| r["@type"] == "searchPublicChats").unwrap();
    s.apply(&json!({"@type":"chats","@extra":public["@extra"],"chat_ids":[7,-7]}));
    assert_eq!(s.search.public, [-7]);
    let group = s.take_requests().pop().unwrap();
    assert_eq!(group["@type"],"getSupergroup");
    s.apply(&json!({"@type":"supergroup","@extra":group["@extra"],"id":7,"member_count":112,
        "usernames":{"active_usernames":["channel"]}}));
    assert_eq!((s.chat_username(7),s.chat_username(-7),s.members(-7).0),("myname","channel",112));
    s.local_search("new");
    s.apply(&json!({"@type":"chats","@extra":public["@extra"],"chat_ids":[-7]}));
    assert!(s.search.public.is_empty());
}

#[test]
fn post_search_requires_action_and_never_spends_stars() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.search.tab = SearchTab::Posts;
    s.search("test");
    assert!(s.take_requests().is_empty());
    s.start_posts();
    s.start_posts();
    let first = s.take_requests();
    assert_eq!(first.len(),1);
    assert_eq!(first[0]["@type"],"searchPublicPosts");
    assert_eq!(first[0]["star_count"],0);
    s.apply(&json!({"@type":"foundMessages","@extra":first[0]["@extra"],"next_offset":"o",
        "total_count":2,"messages":[{"chat_id":3,"id":5}]}));
    assert!(s.more_hits() && !s.more_hits());
    let next = s.take_requests().pop().unwrap();
    assert_eq!(next["star_count"],0);
    assert_eq!(next["offset"],"o");
    s.apply(&json!({"@type":"foundMessages","@extra":next["@extra"],"messages":[{"chat_id":3,"id":5},{"chat_id":2,"id":5}]}));
    assert_eq!(s.message_hits.len(),2);
    assert!(!s.more_hits());
    s.search("other");
    s.apply(&json!({"@type":"error","@extra":next["@extra"],"message":"PREMIUM_REQUIRED"}));
    assert!(s.search.posts_error.is_none());
}

#[test]
fn channel_filter_does_not_affect_chat_search() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.search.tab = SearchTab::Channels;
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":4,"type":{"is_channel":true,"supergroup_id":2}}}));
    s.search("x");
    let request = s.take_requests().remove(0);
    assert_eq!(request["chat_type_filter"]["@type"], "searchMessagesChatTypeFilterChannel");
    let hits = json!([{"id":5,"chat_id":4},{"id":6,"chat_id":1}]);
    s.apply(&json!({"@type":"foundMessages","@extra":request["@extra"],"messages":hits,"next_offset":"n"}));
    assert_eq!(s.message_hits.len(),1);
    assert_eq!(s.message_hits[0].chat,4);
    s.history.chat = 1;
    s.search_messages("x");
    let request = s.take_requests().pop().unwrap();
    s.apply(&json!({"@type":"foundChatMessages","@extra":request["@extra"],"messages":hits,"next_from_message_id":4}));
    assert_eq!(s.message_hits[0].chat,1);
    assert!(s.more_hits());
    assert_eq!(s.take_requests()[0]["from_message_id"],4);
}

#[test]
fn app_search_only_returns_web_apps_and_ignores_old_popular_lists() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.search.tab = SearchTab::Apps;
    for id in [1,2] {
        s.apply(&json!({"@type":"updateUser","user":{"id":id,"type":{"@type":"userTypeBot",
            "has_main_web_app":id==2,"active_user_count":70}}}));
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":id,"type":{"user_id":id},"title":"Example",
            "positions":[{"list":{"@type":"chatListMain"},"order":"1"}]}}));
    }
    s.search("");
    let requests = s.take_requests();
    assert_eq!(s.order,[2]);
    assert_eq!(s.app_users(2),Some(70));
    assert_eq!(s.app_users(1),None);
    let popular = requests.iter().find(|r| r["@extra"]["part"] == "popular").unwrap();
    s.search("Example");
    assert!(s.take_requests().iter().all(|r| r["@type"] != "searchMessages"));
    s.apply(&json!({"@type":"foundUsers","@extra":popular["@extra"],"user_ids":[3]}));
    assert!(s.search.public.is_empty() && s.take_requests().is_empty());
}

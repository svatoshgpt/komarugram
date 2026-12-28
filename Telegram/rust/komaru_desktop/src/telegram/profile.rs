//! Profiles of people, groups and channels, by `info/profile/info_profile_inner_widget.cpp`.

use super::mine::{Backdrop, story};
use super::*;

const PAGE: i64 = 60;
const MEMBERS: i64 = 200;

/// Kinds of what was sent to a chat, as they stand one under another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shared {
    Photos,
    Videos,
    Files,
    Music,
    Links,
    Polls,
    Voice,
    Gifs,
}

impl Shared {
    pub const ALL: [Self; 8] =
        [Self::Photos, Self::Videos, Self::Files, Self::Music, Self::Links, Self::Polls, Self::Voice, Self::Gifs];

    pub(super) fn filter(self) -> &'static str {
        match self {
            Self::Photos => "searchMessagesFilterPhoto",
            Self::Videos => "searchMessagesFilterVideo",
            Self::Files => "searchMessagesFilterDocument",
            Self::Music => "searchMessagesFilterAudio",
            Self::Links => "searchMessagesFilterUrl",
            Self::Polls => "searchMessagesFilterPoll",
            Self::Voice => "searchMessagesFilterVoiceAndVideoNote",
            Self::Gifs => "searchMessagesFilterAnimation",
        }
    }
}

/// What is opened instead of the whole profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Shared(Shared),
    Stories,
    Groups,
    Members,
    Admins,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rank {
    #[default]
    Usual,
    Admin,
    Owner,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub peer: Peer,
    pub rank: Rank,
    /// A title that was given to this member.
    pub tag: String,
}

impl Member {
    fn parse(member: &Value) -> Option<Self> {
        let status = &member["status"];
        let tag = [&member["tag"], &status["custom_title"]].into_iter().map(text).find(|tag| !tag.is_empty());
        Some(Self {
            peer: Peer::sender(&member["member_id"])?,
            rank: match text(&status["@type"]) {
                "chatMemberStatusCreator" => Rank::Owner,
                "chatMemberStatusAdministrator" => Rank::Admin,
                _ => Rank::Usual,
            },
            tag: tag.unwrap_or_default().to_owned(),
        })
    }
}

pub struct Shown {
    pub part: Part,
    pub rows: Vec<Arc<Row>>,
    pub chats: Vec<i64>,
    pub members: Vec<Member>,
    pub loading: bool,
    pub known: bool,
    pub end: bool,
    /// The number of the last one and how many were given.
    last: i64,
    taken: i64,
}

#[derive(Default)]
pub struct Profile {
    pub balance: i64,
    pub personal: Option<i64>,
    pub chat: i64,
    seq: u64,
    pub user: Option<i64>,
    group: Option<i64>,
    /// An update has come before the answer.
    told: bool,
    pub own: Mine,
    pub phone: String,
    names: [String; 2],
    /// Nothing until it is known.
    pub contact: Option<bool>,
    pub blocked: bool,
    pub birthday: Option<(i64, i64, i64)>,
    pub address: String,
    /// Only for groups without a public link.
    pub link: String,
    pub linked: Option<i64>,
    pub sees_members: bool,
    pub members: Vec<Member>,
    pub all_members: i64,
    pub admins: i64,
    pub counts: [i64; Shared::ALL.len()],
    pub stories: i64,
    pub groups: i64,
    pub shown: Option<Shown>,
    part_seq: u64,
    /// Profiles that were open before this one.
    back: Vec<i64>,
}

impl Profile {
    pub fn balance_parts(&self, english: bool) -> Option<(String, String)> {
        let (decimal, group) = if english { ('.', ',') } else { (',', '\u{a0}') };
        super::wallet_pill::balance_parts(self.balance, decimal, group)
    }

    pub fn known(&self) -> bool {
        self.told
    }

    pub fn deeper(&self) -> bool {
        self.shown.is_some() || !self.back.is_empty()
    }

    fn user_full(&mut self, info: &Value) {
        self.personal = info["personal_chat_id"].as_i64().filter(|id| *id != 0);
        self.told = true;
        self.own.full(info);
        let value = &info["ton_wallet_card"]["balance"];
        self.balance = value.as_i64().or_else(|| text(value).parse().ok()).unwrap_or_default();
        self.groups = number(&info["group_in_common_count"]);
        self.blocked = info["block_list"]["@type"] == "blockListMain";
        let date = &info["birthdate"];
        self.birthday = date.is_object().then(|| (number(&date["day"]), number(&date["month"]), number(&date["year"])));
        self.address = text(&info["business_info"]["location"]["address"]).to_owned();
    }
}

impl Session {
    fn ask_profile(&mut self, part: &str, mut request: Value) {
        request["@extra"] = json!({"kind":"profile","part":part,"seq":self.profile.seq});
        self.requests.push(request);
    }

    pub fn profile(&mut self, open: bool) {
        self.close_other_gifts();
        self.profile = Profile { seq: self.profile.seq + 1, ..Default::default() };
        if open {
            self.load_profile(self.history.chat);
        }
    }

    /// Opens another profile over this one.
    pub fn show_profile(&mut self, chat: i64) {
        self.close_other_gifts();
        let old = std::mem::take(&mut self.profile);
        let mut back = old.back;
        if old.chat != 0 && old.chat != chat {
            back.push(old.chat);
        }
        self.profile = Profile { seq: old.seq + 1, back, ..Default::default() };
        self.load_profile(chat);
    }

    /// The profile of somebody, the chat can be unknown.
    pub fn show_user(&mut self, user: i64) {
        match self.dialogs.iter().find(|(_, d)| d.private && d.peer_id == Some(user)).map(|(id, _)| *id) {
            Some(chat) => self.show_profile(chat),
            None => self.ask_profile("chat", json!({"@type":"createPrivateChat","user_id":user,"force":false})),
        }
    }

    /// Closes what is on top, tells whether there was something.
    pub fn profile_back(&mut self) -> bool {
        if self.gifts.open && self.gifts.other.is_some() {
            self.close_gifts();
            return true;
        }
        if self.profile.shown.take().is_some() {
            return true;
        }
        let Some(chat) = self.profile.back.pop() else { return false };
        let old = std::mem::take(&mut self.profile);
        self.profile = Profile { seq: old.seq + 1, back: old.back, ..Default::default() };
        self.load_profile(chat);
        true
    }

    fn load_profile(&mut self, chat: i64) {
        let Some(dialog) = self.dialogs.get(&chat) else { return };
        self.profile.chat = chat;
        let user = dialog.peer_id.filter(|user| dialog.private && *user > 0);
        self.profile.user = user;
        self.profile.own.open = true;
        for (i, kind) in Shared::ALL.into_iter().enumerate() {
            self.requests.push(json!({"@type":"getChatMessageCount","chat_id":chat,
                "filter":{"@type":kind.filter()},"return_local":false,
                "@extra":{"kind":"profile","part":"count","seq":self.profile.seq,"place":i}}));
        }
        self.ask_profile("posts", json!({"@type":"getChatPostedToChatPageStories","chat_id":chat,"from_story_id":0,"limit":1}));
        match user {
            Some(user) => {
                self.ask_profile("user", json!({"@type":"getUser","user_id":user}));
                self.ask_profile("full", json!({"@type":"getUserFullInfo","user_id":user}));
            }
            None => self.ask_profile("look", json!({"@type":"getChat","chat_id":chat})),
        }
    }

    pub fn open_part(&mut self, part: Part) {
        self.profile.part_seq += 1;
        self.profile.shown = Some(Shown {
            part,
            rows: vec![],
            chats: vec![],
            members: vec![],
            loading: false,
            known: false,
            end: false,
            last: 0,
            taken: 0,
        });
        self.more_part();
    }

    pub fn more_part(&mut self) {
        let (chat, user, group) = (self.profile.chat, self.profile.user, self.profile.group);
        let Some(shown) = self.profile.shown.as_mut().filter(|shown| !shown.loading && !shown.end) else { return };
        shown.loading = true;
        let from = shown.taken;
        let mut request = match (shown.part, group) {
            (Part::Shared(kind), _) => json!({"@type":"searchChatMessages","chat_id":chat,"query":"",
                "from_message_id":shown.last,"offset":0,"limit":PAGE,"filter":{"@type":kind.filter()}}),
            (Part::Stories, _) => json!({"@type":"getChatPostedToChatPageStories","chat_id":chat,
                "from_story_id":shown.last,"limit":PAGE}),
            (Part::Groups, _) => json!({"@type":"getGroupsInCommon","user_id":user,
                "offset_chat_id":shown.last,"limit":100}),
            (part, Some(group)) => {
                let filter = if part == Part::Admins { "Administrators" } else { "Recent" };
                json!({"@type":"getSupergroupMembers","supergroup_id":group,"offset":from,"limit":MEMBERS,
                    "filter":{"@type":format!("supergroupMembersFilter{filter}")}})
            }
            (part, None) => {
                // All of them have come with the group.
                shown.members = self.profile.members.clone();
                shown.members.retain(|member| part == Part::Members || member.rank != Rank::Usual);
                (shown.known, shown.end, shown.loading) = (true, true, false);
                return;
            }
        };
        request["@extra"] = json!({"kind":"profile","part":"more","seq":self.profile.seq,"own":self.profile.part_seq,"from":from});
        self.requests.push(request);
    }

    /// The best known first, by `sortByOnline`.
    fn sort_members(&self, list: &mut [Member]) {
        list.sort_by_key(|member| {
            let Peer::User(id) = member.peer else { return (6, 0) };
            match self.presence(id) {
                Presence::Online(_) => (0, 0),
                Presence::Seen(at) => (1, -at),
                Presence::Recently => (2, 0),
                Presence::Week => (3, 0),
                Presence::Month => (4, 0),
                _ => (5, 0),
            }
        });
    }

    fn members_from(&self, list: &Value) -> Vec<Member> {
        let mut list: Vec<_> = list.as_array().into_iter().flatten().filter_map(Member::parse).collect();
        self.sort_members(&mut list);
        list
    }

    fn group_full(&mut self, info: &Value) {
        let own = &mut self.profile;
        own.told = true;
        let about = text(&info["description"]).to_owned();
        let photo = own.own.photo.take();
        own.own.full(&json!({"photo":info["photo"],"bio":{"text":about},"gift_count":info["gift_count"]}));
        own.own.photo = own.own.photo.take().or(photo);
        own.link = text(&info["invite_link"]["invite_link"]).to_owned();
        own.linked = info["linked_chat_id"].as_i64().filter(|id| *id != 0);
        own.address = text(&info["location"]["address"]).to_owned();
        own.admins = number(&info["administrator_count"]);
        if own.group.is_some() {
            own.sees_members = info["can_get_members"] == true;
            own.all_members = number(&info["member_count"]);
        } else {
            let members = self.members_from(&info["members"]);
            let own = &mut self.profile;
            own.sees_members = !members.is_empty();
            own.all_members = members.len() as i64;
            own.admins = members.iter().filter(|member| member.rank != Rank::Usual).count() as i64;
            own.members = members;
        }
        if !about.is_empty() {
            self.requests.push(json!({"@type":"getTextEntities","text":about,
                "@extra":{"kind":"profile","part":"links","seq":self.profile.seq,"text":about}}));
        }
        let id = self.profile.chat;
        if let Some(group) = self.profile.group.filter(|_| self.profile.sees_members && !self.group(id).is_some_and(|own| own.channel)) {
            self.ask_profile("members", json!({"@type":"getSupergroupMembers","supergroup_id":group,"offset":0,
                "limit":MEMBERS,"filter":{"@type":"supergroupMembersFilterRecent"}}));
        }
    }

    pub(super) fn profile_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let error = event["@type"] == "error";
        if extra["part"] == "done" {
            if error {
                self.account.notice = Some(["Не получилось, попробуйте позже.", "Could not do it, try later."]);
            }
            return;
        }
        if extra["seq"] != self.profile.seq {
            return;
        }
        if extra["part"] == "chat" {
            if error {
                self.account.notice = Some(["Не удалось открыть профиль.", "Could not open the profile."]);
                return;
            }
            self.update_dialog("updateNewChat", &json!({"chat":event}));
            return self.show_profile(number(&event["id"]));
        }
        let part = text(&extra["part"]);
        if part == "more" {
            if extra["own"] == self.profile.part_seq {
                self.part_reply(event);
            }
            return;
        }
        if error {
            return;
        }
        match part {
            "count" => {
                if let Some(own) = extra["place"].as_u64().and_then(|i| self.profile.counts.get_mut(i as usize)) {
                    *own = number(&event["count"]);
                }
            }
            "posts" => self.profile.stories = number(&event["total_count"]),
            "user" => self.profile_user(event),
            "full" if !self.profile.told => self.profile_info(event),
            "personal" if self.profile.personal == Some(number(&event["id"]))
                && event["type"]["is_channel"] == true && !self.dialogs.contains_key(&number(&event["id"])) =>
            {
                self.update_dialog("updateNewChat", &json!({"chat":event}));
            }
            "look" => {
                self.profile.own.look(event);
                let kind = &event["type"];
                if let Some(id) = kind["supergroup_id"].as_i64() {
                    self.profile.group = Some(id);
                    self.ask_profile("group", json!({"@type":"getSupergroup","supergroup_id":id}));
                    self.ask_profile("group_full", json!({"@type":"getSupergroupFullInfo","supergroup_id":id}));
                } else if let Some(id) = kind["basic_group_id"].as_i64() {
                    self.ask_profile("group_full", json!({"@type":"getBasicGroupFullInfo","basic_group_id":id}));
                }
            }
            "group" => {
                self.group_update(event);
                self.profile.own.names(event);
            }
            "group_full" if !self.profile.told => self.group_full(event),
            "links" => {
                let about = json!({"text":extra["text"],"entities":event["entities"]});
                self.profile.own.about = Some(Mine::about(&about));
            }
            "members" => {
                let members = self.members_from(&event["members"]);
                self.profile.all_members = self.profile.all_members.max(number(&event["total_count"]));
                self.profile.members = members;
            }
            _ => {}
        }
    }

    fn part_reply(&mut self, event: &Value) {
        let error = event["@type"] == "error";
        let list = self.members_from(&event["members"]);
        let (chat, user) = (self.profile.chat, self.profile.user.unwrap_or(0));
        let Some(shown) = self.profile.shown.as_mut().filter(|shown| event["@extra"]["from"] == shown.taken) else { return };
        (shown.loading, shown.known) = (false, true);
        if error {
            shown.end = true;
            return;
        }
        let given = match shown.part {
            Part::Shared(_) => {
                let messages = event["messages"].as_array().map_or(&[][..], Vec::as_slice);
                let own = messages.iter().filter(|message| message["chat_id"] == chat);
                shown.rows.extend(own.map(|message| Arc::new(Row::new(message))));
                if shown.part == Part::Shared(Shared::Music) && self.attachments.song_chat == Some(chat)
                    && shown.rows.iter().any(|r| r.media.as_ref().is_some_and(|m| self.attachments.playing(m.id, r.id))) {
                    self.attachments.songs = super::media::songs(shown.rows.iter().map(AsRef::as_ref));
                }
                shown.last = number(&event["next_from_message_id"]);
                shown.end = shown.last == 0;
                messages.len()
            }
            Part::Stories => {
                let stories = event["stories"].as_array().map_or(&[][..], Vec::as_slice);
                let known = &shown.rows;
                let rows: Vec<_> = stories.iter().filter_map(|data| story(data, user))
                    .filter(|row| !known.iter().any(|old| old.id == row.id)).map(Arc::new).collect();
                shown.rows.extend(rows);
                shown.last = stories.last().map_or(0, |data| number(&data["id"]));
                stories.len()
            }
            Part::Groups => {
                let chats: Vec<_> = event["chat_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
                shown.last = chats.last().copied().unwrap_or(0);
                shown.chats.extend(&chats);
                chats.len()
            }
            Part::Members | Part::Admins => {
                let given = event["members"].as_array().map_or(0, Vec::len);
                shown.members.extend(list);
                given
            }
        } as i64;
        shown.taken += given;
        let all = number(&event["total_count"]);
        shown.end |= given == 0 || !matches!(shown.part, Part::Shared(_)) && shown.taken >= all;
    }

    fn profile_info(&mut self, info: &Value) {
        self.profile.user_full(info);
        if let Some(id) = self.profile.personal.filter(|id| !self.dialogs.contains_key(id)) {
            self.ask_profile("personal", json!({"@type":"getChat","chat_id":id}));
        }
    }

    fn profile_user(&mut self, user: &Value) {
        let own = &mut self.profile;
        own.own.user(user);
        own.phone = text(&user["phone_number"]).to_owned();
        own.names = ["first_name", "last_name"].map(|part| text(&user[part]).to_owned());
        own.contact = Some(user["is_contact"] == true);
    }

    /// Things that have changed while the profile is open.
    pub(super) fn profile_update(&mut self, event: &Value) -> bool {
        let same = |id: &Value, own: Option<i64>| own.is_some_and(|own| *id == own);
        match text(&event["@type"]) {
            "updateUser" if same(&event["user"]["id"], self.profile.user) => self.profile_user(&event["user"]),
            "updateUserFullInfo" if same(&event["user_id"], self.profile.user) => {
                self.profile_info(&event["user_full_info"]);
            }
            "updateSupergroup" if same(&event["supergroup"]["id"], self.profile.group) => {
                self.profile.own.names(&event["supergroup"]);
            }
            "updateSupergroupFullInfo" if same(&event["supergroup_id"], self.profile.group) => {
                self.group_full(&event["supergroup_full_info"]);
            }
            _ => return false,
        }
        true
    }

    /// Opens a photo or a video of the shown part, the arrows go through the same kind.
    pub fn open_shared(&mut self, id: i64) {
        let Some(shown) = &self.profile.shown else { return };
        match shown.part {
            Part::Stories => {
                let rows = shown.rows.clone();
                self.open_story(&rows, id);
            }
            Part::Shared(kind) => {
                let (rows, chat, end) = (shown.rows.clone(), self.profile.chat, shown.end);
                self.open_found(&rows, chat, kind.filter(), end, id);
            }
            _ => {}
        }
    }

    fn change_profile(&mut self, mut request: Value) {
        if self.stage == Stage::Ready {
            request["@extra"] = json!({"kind":"profile","part":"done"});
            self.requests.push(request);
        }
    }

    pub fn add_contact(&mut self) {
        let own = &self.profile;
        let Some(user) = own.user else { return };
        let [first, last] = own.names.clone();
        let contact = json!({"@type":"importedContact","phone_number":own.phone,"first_name":first,"last_name":last});
        self.change_profile(json!({"@type":"addContact","user_id":user,"contact":contact,"share_phone_number":false}));
    }

    pub fn remove_contact(&mut self) {
        if let Some(user) = self.profile.user {
            self.change_profile(json!({"@type":"removeContacts","user_ids":[user]}));
        }
    }

    pub fn block_user(&mut self, block: bool) {
        if let Some(user) = self.profile.user {
            self.profile.blocked = block;
            let list = if block { json!({"@type":"blockListMain"}) } else { Value::Null };
            self.change_profile(json!({"@type":"setMessageSenderBlockList",
                "sender_id":{"@type":"messageSenderUser","user_id":user},"block_list":list}));
        }
    }

    pub fn leave(&mut self, chat: i64) {
        self.change_profile(json!({"@type":"leaveChat","chat_id":chat}));
    }

    /// Colors of the open profile, nothing when they are usual.
    pub fn profile_backdrop(&self, dark: bool) -> Option<Backdrop> {
        self.backdrop_of(&self.profile.own, dark)
    }
}

#[test]
fn profile_card_and_personal_channel_follow_full_info() {
    let mut s = Session::default();
    s.profile.user = Some(8);
    let update = |balance: Value, id| json!({"@type":"updateUserFullInfo","user_id":8,
        "user_full_info":{"ton_wallet_card":{"balance":balance},"personal_chat_id":id}});
    s.apply(&update(json!("4570000000"), -11));
    assert_eq!(s.profile.balance_parts(false), Some(("4".into(), ",57".into())));
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["chat_id"], -11);
    s.apply(&update(json!(1000000000), -12));
    assert_eq!(s.profile.balance_parts(true), Some(("1".into(), "".into())));
    let reply = |id| json!({"@type":"chat","id":id,"type":{"is_channel":true},"@extra":request["@extra"]});
    s.apply(&reply(-11));
    assert!(!s.dialogs.contains_key(&-11));
    s.apply(&reply(-12));
    assert!(s.dialogs[&-12].channel);
    s.apply(&json!({"@type":"updateUserFullInfo","user_id":8,"user_full_info":{}}));
    assert_eq!(s.profile.balance_parts(false), None);
    assert_eq!(s.profile.personal, None);
}

#[test]
fn profile_of_a_group_shows_what_was_sent() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":5,"member_count":3,"status":{"@type":"chatMemberStatusMember"}}}));
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":-5,"title":"Группа","type":{"supergroup_id":5}}}));
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":8,"title":"Анна","type":{"user_id":8}}}));
    for (id, at) in [(8, 10), (9, 90)] {
        s.apply(&json!({"@type":"updateUser","user":{"id":id,"first_name":"Имя","status":{"@type":"userStatusOffline","was_online":at}}}));
    }
    s.select(-5);
    s.take_requests();
    s.profile(true);
    let answer = |s: &mut Session, name: &str, mut data: Value| {
        let request = s.take_requests().into_iter().find(|r| r["@type"] == name).expect(name);
        data["@extra"] = request["@extra"].clone();
        s.apply(&data);
        request
    };
    answer(&mut s, "getChat", json!({"@type":"chat","type":{"supergroup_id":5},"profile_accent_color_id":3}));
    answer(&mut s, "getSupergroupFullInfo", json!({"@type":"supergroupFullInfo","description":"О группе","member_count":3,
        "can_get_members":true,"invite_link":{"invite_link":"https://t.me/+a"}}));
    assert_eq!((s.profile.link.as_str(), s.profile.all_members), ("https://t.me/+a", 3));
    let member = |id: i64, kind: &str| json!({"member_id":{"user_id":id},"status":{"@type":format!("chatMemberStatus{kind}")}});
    answer(&mut s, "getSupergroupMembers", json!({"@type":"chatMembers","total_count":3,
        "members":[member(8, "Creator"), member(9, "Member")]}));
    // Who was here later stands higher.
    assert_eq!(s.profile.members[0].peer, Peer::User(9));
    assert_eq!(s.profile.members[1].rank, Rank::Owner);
    // Answers about the profile are good while a part of it is open and after that.
    s.open_part(Part::Shared(Shared::Files));
    let late = json!({"@type":"count","count":7,"@extra":{"kind":"profile","part":"count","seq":s.profile.seq,"place":0}});
    assert!(s.profile_back());
    s.apply(&late);
    assert_eq!(s.profile.counts[0], 7);
    s.take_requests();
    s.open_part(Part::Shared(Shared::Photos));
    let photo = |id: i64| json!({"id":id,"chat_id":-5,"content":{"@type":"messagePhoto","caption":{"text":""},
        "photo":{"sizes":[{"photo":{"id":id * 10,"size":9},"width":9,"height":9}]}}});
    answer(&mut s, "searchChatMessages", json!({"@type":"foundChatMessages","messages":[photo(50), photo(40)],"next_from_message_id":40}));
    s.more_part();
    let next = answer(&mut s, "searchChatMessages", json!({"@type":"foundChatMessages","messages":[photo(30)],"next_from_message_id":0}));
    assert_eq!(next["from_message_id"], 40);
    assert!(s.profile.shown.as_ref().is_some_and(|shown| shown.rows.len() == 3 && shown.end));
    s.open_shared(40);
    s.gallery_step(false);
    assert_eq!(s.gallery_row().unwrap().id, 30);
    // A profile over the profile and back.
    s.show_user(8);
    assert_eq!(s.profile.chat, 8);
    assert!(s.profile.deeper() && s.profile_back());
    assert_eq!(s.profile.chat, -5);
    assert!(!s.profile_back());
}

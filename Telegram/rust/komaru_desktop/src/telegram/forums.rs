//! Groups with topics, by `data/data_forum.cpp`.

use super::*;

const PAGE: i64 = 40;

#[derive(Default)]
pub struct Topic {
    pub id: i64,
    pub general: bool,
    pub closed: bool,
    hidden: bool,
    /// Its own image or a bubble of this color.
    pub icon: Option<i64>,
    pub color: i64,
    pub pinned: bool,
    /// The name, the last message and the counters, as if it was a chat.
    pub dialog: Dialog,
}

#[derive(Default)]
pub struct Forum {
    pub topics: Vec<Topic>,
    pub loading: bool,
    end: bool,
    next: [i64; 3],
}

impl Topic {
    fn info(&mut self, info: &Value) {
        self.id = number(&info["forum_topic_id"]);
        self.general = info["is_general"] == true;
        self.closed = info["is_closed"] == true;
        self.hidden = info["is_hidden"] == true;
        self.dialog.title = text(&info["name"]).to_owned();
        self.color = number(&info["icon"]["color"]);
        self.icon = text(&info["icon"]["custom_emoji_id"]).parse().ok().filter(|id| *id != 0);
    }

    fn state(&mut self, value: &Value) {
        self.pinned = value["is_pinned"] == true;
        let dialog = &mut self.dialog;
        dialog.last_read_inbox = number(&value["last_read_inbox_message_id"]);
        dialog.last_read_outbox = number(&value["last_read_outbox_message_id"]);
        dialog.mentions = number(&value["unread_mention_count"]);
        dialog.reactions = number(&value["unread_reaction_count"]);
        dialog.muted = number(&value["notification_settings"]["mute_for"]) > 0;
        if let Some(unread) = value["unread_count"].as_u64() {
            dialog.unread = unread;
        }
    }

    fn parse(value: &Value) -> Self {
        let mut topic = Self::default();
        topic.info(&value["info"]);
        topic.state(value);
        topic.dialog.draft.receive(&value["draft_message"]);
        if value["last_message"].is_object() {
            topic.dialog.last(&value["last_message"]);
        }
        topic
    }
}

/// The topic of a message, nothing in usual chats.
pub(super) fn topic_of(message: &Value) -> i64 {
    number(&message["topic_id"]["forum_topic_id"])
}

impl Session {
    /// Whether topics are shown in place of messages.
    pub fn is_forum(&self, chat: i64) -> bool {
        self.group(chat).is_some_and(|group| group.forum)
            && self.dialogs.get(&chat).is_some_and(|dialog| dialog.as_topics)
    }

    pub fn topic(&self, chat: i64, id: i64) -> Option<&Topic> {
        self.forums.get(&chat)?.topics.iter().find(|topic| topic.id == id)
    }

    /// The topic that is open.
    pub fn open_topic(&self) -> Option<&Topic> {
        (self.history.topic != 0).then(|| self.topic(self.history.chat, self.history.topic)).flatten()
    }

    /// What is written to now: a chat or a topic of it.
    pub(super) fn thread(&self) -> Option<&Dialog> {
        match self.history.topic {
            0 => self.dialogs.get(&self.history.chat),
            topic => self.topic(self.history.chat, topic).map(|topic| &topic.dialog),
        }
    }

    pub(super) fn thread_mut(&mut self, chat: i64, topic: i64) -> Option<&mut Dialog> {
        if topic == 0 {
            return self.dialogs.get_mut(&chat);
        }
        let mut topics = self.forums.get_mut(&chat)?.topics.iter_mut();
        topics.find(|own| own.id == topic).map(|own| &mut own.dialog)
    }

    /// Where a request goes inside of a forum.
    pub(super) fn place(&self) -> Value {
        match self.history.topic {
            0 => Value::Null,
            topic => json!({"@type":"messageTopicForum","forum_topic_id":topic}),
        }
    }

    pub fn load_topics(&mut self, chat: i64) {
        let forum = self.forums.entry(chat).or_default();
        if self.stage != Stage::Ready || forum.loading || forum.end {
            return;
        }
        forum.loading = true;
        let [date, message, topic] = forum.next;
        self.requests.push(json!({"@type":"getForumTopics","chat_id":chat,"query":"","offset_date":date,
            "offset_message_id":message,"offset_forum_topic_id":topic,"limit":PAGE,
            "@extra":{"kind":"topics","chat":chat}}));
    }

    /// Asks for topics of forums that are seen in the list of chats.
    pub fn ask_topics(&mut self) {
        let wanted: Vec<_> = self
            .order
            .iter()
            .take(60)
            .copied()
            .filter(|id| self.is_forum(*id) && !self.forums.contains_key(id))
            .take(10)
            .collect();
        for id in wanted {
            self.load_topics(id);
        }
    }

    pub(super) fn topics_reply(&mut self, event: &Value) {
        let Some(forum) = self.forums.get_mut(&number(&event["@extra"]["chat"])) else {
            return;
        };
        forum.loading = false;
        if event["@type"] == "error" {
            forum.end = true;
            return;
        }
        let list = event["topics"].as_array().map(Vec::as_slice).unwrap_or_default();
        for value in list {
            let topic = Topic::parse(value);
            match forum.topics.iter_mut().find(|own| own.id == topic.id) {
                Some(own) => *own = topic,
                None => forum.topics.push(topic),
            }
        }
        forum.next = ["next_offset_date", "next_offset_message_id", "next_offset_forum_topic_id"]
            .map(|name| number(&event[name]));
        forum.end = list.is_empty() || forum.next == [0; 3];
        forum.sort();
    }

    pub(super) fn topic_update(&mut self, kind: &str, event: &Value) -> bool {
        match kind {
            "updateForumTopicInfo" => {
                let info = &event["info"];
                let Some(forum) = self.forums.get_mut(&number(&info["chat_id"])) else {
                    return false;
                };
                let id = number(&info["forum_topic_id"]);
                match forum.topics.iter_mut().find(|own| own.id == id) {
                    Some(own) => own.info(info),
                    None => {
                        let mut topic = Topic::default();
                        topic.info(info);
                        forum.topics.push(topic);
                        forum.sort();
                    }
                }
                true
            }
            "updateForumTopic" => {
                let chat = number(&event["chat_id"]);
                let id = number(&event["forum_topic_id"]);
                let open = self.history.chat == chat && self.history.topic == id;
                let Some(forum) = self.forums.get_mut(&chat) else {
                    return false;
                };
                let Some(topic) = forum.topics.iter_mut().find(|own| own.id == id) else {
                    return false;
                };
                let read = topic.dialog.last_read_inbox;
                topic.state(event);
                // The number of unread ones is not told here.
                let all = topic.dialog.last_id > 0 && topic.dialog.last_read_inbox >= topic.dialog.last_id;
                if event["unread_count"].is_null() && (all || open && topic.dialog.last_read_inbox > read) {
                    topic.dialog.unread = 0;
                }
                forum.sort();
                true
            }
            _ => false,
        }
    }

    /// A new message is the last one of its topic.
    pub(super) fn topic_message(&mut self, message: &Value) {
        let id = topic_of(message);
        let Some(forum) = self.forums.get_mut(&number(&message["chat_id"])).filter(|_| id != 0) else {
            return;
        };
        if let Some(topic) = forum.topics.iter_mut().find(|own| own.id == id) {
            if number(&message["id"]) > topic.dialog.last_id {
                if message["is_outgoing"] != true {
                    topic.dialog.unread += 1;
                }
                topic.dialog.last(message);
                forum.sort();
            }
        }
    }

    pub fn select_topic(&mut self, chat: i64, topic: i64) {
        if self.history.chat == chat && self.history.topic == topic || self.topic(chat, topic).is_none() {
            return;
        }
        self.start_chat(chat, topic);
    }
}

impl Forum {
    pub fn shown(&self) -> impl Iterator<Item = &Topic> {
        self.topics.iter().filter(|topic| !topic.hidden)
    }

    /// Whether all of them are known.
    pub fn complete(&self) -> bool {
        self.end
    }

    fn sort(&mut self) {
        // Pinned ones keep the order of the server.
        self.topics.sort_by_key(|topic| {
            (!topic.pinned, if topic.pinned { 0 } else { -topic.dialog.last_date })
        });
    }
}

#[test]
fn topics_have_their_own_messages() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":9,"is_forum":true,"status":{"@type":"chatMemberStatusMember"}}}));
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":-9,"title":"Форум","type":{"supergroup_id":9},"view_as_topics":true,
        "positions":[{"list":{"@type":"chatListMain"},"order":"5"}]}}));
    assert!(s.is_forum(-9));
    s.take_requests();
    s.ask_topics();
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["@type"], "getForumTopics");
    let topic = |id: i64, date: i64, pinned: bool| json!({"info":{"chat_id":-9,"forum_topic_id":id,"name":format!("Тема {id}"),
        "is_general":id == 1,"icon":{"color":7322096,"custom_emoji_id":"0"}},"is_pinned":pinned,"unread_count":0,
        "last_message":{"id":id * 10,"date":date,"content":{"@type":"messageText","text":{"text":"а"}}}});
    s.apply(&json!({"@type":"forumTopics","@extra":request["@extra"],"topics":[topic(1,5,false),topic(2,9,false),topic(3,1,true)]}));
    let order = |s: &Session| s.forums[&-9].shown().map(|topic| topic.id).collect::<Vec<_>>();
    assert_eq!(order(&s), [3, 2, 1]);
    s.select_topic(-9, 1);
    let requests = s.take_requests();
    let history = requests.iter().find(|r| r["@type"] == "getForumTopicHistory").unwrap();
    assert_eq!((&history["forum_topic_id"], history["chat_id"].as_i64()), (&json!(1), Some(-9)));
    let message = |id: i64, topic: i64| json!({"@type":"updateNewMessage","message":{"id":id,"chat_id":-9,"date":20,
        "topic_id":{"@type":"messageTopicForum","forum_topic_id":topic},"content":{"@type":"messageText","text":{"text":"б"}}}});
    s.apply(&message(50, 1));
    s.apply(&message(51, 2));
    assert_eq!(s.history.rows.keys().copied().collect::<Vec<_>>(), [50]);
    assert_eq!((order(&s), s.topic(-9, 1).unwrap().dialog.unread), (vec![3, 1, 2], 1));
    assert!(s.submit("ответ"));
    let sent = s.take_requests().into_iter().find(|r| r["@type"] == "sendMessage").unwrap();
    assert_eq!(sent["topic_id"]["forum_topic_id"], 1);
    // Drafts of topics are not mixed with the ones of the group.
    s.change_draft(Draft { custom: vec![], text: "черновик".into(), reply: None });
    s.save_draft(-9);
    let draft = s.take_requests().pop().unwrap();
    assert_eq!(draft["topic_id"]["forum_topic_id"], 1);
    assert!(s.dialogs[&-9].draft().text.is_empty());
}

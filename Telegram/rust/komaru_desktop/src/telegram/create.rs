use super::*;

pub const MAX_OPTIONS: usize = 12;
pub const QUESTION: usize = 255;
pub const OPTION: usize = 100;
pub const SOLUTION: usize = 200;

#[derive(Default)]
pub struct Creation {
    seq: u64,
    pub busy: bool,
    pub error: Option<String>,
    pub sent: bool,
    pub created: Option<i64>,
    pub missing: usize,
    pending: Option<(i64, i64)>,
}

pub struct PollDraft {
    pub question: String,
    pub options: Vec<(String, bool)>,
    pub anonymous: bool,
    pub multiple: bool,
    pub quiz: bool,
    pub explanation: String,
}

impl PollDraft {
    fn content(&self) -> Option<Value> {
        let formatted = |s: &str| json!({"@type":"formattedText","text":s.trim(),"entities":[]});
        let mut options = Vec::new();
        let mut correct = Vec::new();
        for (s, right) in &self.options {
            if s.trim().is_empty() {
                continue;
            }
            if s.encode_utf16().count() > OPTION {
                return None;
            }
            if *right {
                correct.push(options.len());
            }
            options.push(json!({"@type":"inputPollOption","text":formatted(s)}));
        }
        if self.question.trim().is_empty()
            || self.question.encode_utf16().count() > QUESTION
            || !(2..=MAX_OPTIONS).contains(&options.len())
        {
            return None;
        }
        let kind = if self.quiz {
            if correct.is_empty()
                || (!self.multiple && correct.len() != 1)
                || self.explanation.encode_utf16().count() > SOLUTION
            {
                return None;
            }
            json!({"@type":"inputPollTypeQuiz","correct_option_ids":correct,"explanation":formatted(&self.explanation)})
        } else {
            json!({"@type":"inputPollTypeRegular"})
        };
        Some(json!({"@type":"inputMessagePoll","question":formatted(&self.question),"options":options,
            "is_anonymous":self.anonymous,"allows_multiple_answers":self.multiple,"type":kind,
            "open_period":0,"close_date":0,"is_closed":false}))
    }
}

impl Session {
    pub fn can_poll(&self) -> bool {
        let id = self.history.chat;
        let Some(d) = self.dialogs.get(&id) else { return false };
        if self.stage != Stage::Ready || !self.can_write() {
            return false;
        }
        if d.private {
            return d.peer_id.is_some_and(|user| {
                (user != 0 && user == self.my_id)
                    || (matches!(self.presence(user), Presence::Bot)
                        && !matches!(user, REPLIES | 489_000)
                        && !self.faces.get(&user).is_some_and(|face| face.support || face.deleted))
            });
        }
        self.group(id)
            .is_some_and(|g| !g.direct && (g.admin || g.polls.unwrap_or(d.permissions["can_send_polls"] == true)))
    }

    pub fn reset_creation(&mut self) {
        self.creation = Creation { seq: self.creation.seq + 1, ..Default::default() };
    }

    fn create_request(&mut self, mut request: Value, poll: bool) {
        let c = &mut self.creation;
        if c.busy || c.sent || c.created.is_some() || self.stage != Stage::Ready {
            return;
        }
        c.busy = true;
        c.error = None;
        c.seq += 1;
        request["@extra"] = json!({"kind":"creation","seq":c.seq,"poll":poll,"chat":self.history.chat,"generation":self.history.generation});
        self.requests.push(request);
    }

    pub fn create_poll(&mut self, draft: PollDraft) -> bool {
        let Some(content) = draft.content() else { return false };
        if !self.can_poll()
            || self.creation.busy
            || self.creation.sent
            || (!draft.anonymous && self.dialogs[&self.history.chat].channel)
        {
            return false;
        }
        self.create_request(
            json!({"@type":"sendMessage","chat_id":self.history.chat,"topic_id":self.place(),
            "input_message_content":content}),
            true,
        );
        true
    }

    pub fn create_chat(&mut self, channel: bool, name: &str, description: &str, mut users: Vec<i64>) -> bool {
        let name = name.trim();
        users.sort_unstable();
        users.dedup();
        users.retain(|&id| id > 0 && id != self.my_id);
        if name.is_empty()
            || name.encode_utf16().count() > 128
            || description.encode_utf16().count() > 255
            || (!channel && users.is_empty())
            || self.creation.busy
            || self.creation.created.is_some()
            || self.stage != Stage::Ready
        {
            return false;
        }
        let request = if channel {
            json!({"@type":"createNewSupergroupChat","title":name,"is_channel":true,"is_forum":false,
                "description":description.trim(),"message_auto_delete_time":0,"for_import":false})
        } else {
            json!({"@type":"createNewBasicGroupChat","user_ids":users,"title":name,"message_auto_delete_time":0})
        };
        self.create_request(request, false);
        true
    }

    pub fn created_photo(&mut self, chat: i64, path: String) {
        if self.stage == Stage::Ready && self.history.chat == chat {
            self.requests.push(json!({"@type":"setChatPhoto","chat_id":chat,
                "photo":{"@type":"inputChatPhotoStatic","photo":{"@type":"inputFileLocal","path":path}},
                "@extra":{"kind":"creation","photo":true,"chat":chat}}));
        }
    }

    pub(super) fn creation_reply(&mut self, event: &Value) {
        let e = &event["@extra"];
        if e["photo"] == true {
            if e["chat"] == self.history.chat && event["@type"] == "error" {
                self.error = Some(text(&event["message"]).to_owned());
            }
            return;
        }
        let c = &mut self.creation;
        if !c.busy
            || c.pending.is_some()
            || e["seq"] != c.seq
            || e["chat"] != self.history.chat
            || e["generation"] != self.history.generation
        {
            return;
        }
        c.busy = false;
        if event["@type"] == "error" {
            c.error = Some(event["message"].as_str().unwrap_or("REQUEST_FAILED").into());
        } else if e["poll"] == true {
            if event["@type"] != "message"
                || number(&event["id"]) == 0
                || event["sending_state"]["@type"] == "messageSendingStateFailed"
            {
                c.error = Some(event["sending_state"]["error"]["message"].as_str().unwrap_or("SEND_FAILED").into());
            } else if event["sending_state"]["@type"] == "messageSendingStatePending" {
                c.busy = true;
                c.pending = Some((self.history.chat, number(&event["id"])));
            } else {
                c.sent = true;
            }
        } else {
            let chat = if event["chat"].is_object() { &event["chat"] } else { event };
            let id = number(&chat["id"]);
            if id == 0 {
                c.error = Some("CREATE_FAILED".into());
                return;
            }
            c.created = Some(id);
            c.missing = event["failed_to_add_members"]["failed_to_add_members"]
                .as_array()
                .or_else(|| event["failed_to_add_members"].as_array())
                .map_or(0, Vec::len);
            self.update_dialog("updateNewChat", &json!({"chat":chat}));
        }
    }

    pub(super) fn creation_update(&mut self, event: &Value) {
        let c = &mut self.creation;
        let Some((chat, id)) = c.pending else { return };
        if chat != self.history.chat || event["old_message_id"] != id || event["message"]["chat_id"] != chat {
            return;
        }
        match text(&event["@type"]) {
            "updateMessageSendFailed" => {
                c.error = Some(event["error"]["message"].as_str().unwrap_or("SEND_FAILED").into())
            }
            "updateMessageSendSucceeded" => c.sent = true,
            _ => return,
        }
        c.pending = None;
        c.busy = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> Session {
        let mut s = Session { stage: Stage::Ready, my_id: 1, ..Default::default() };
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":-5,"type":{"supergroup_id":5},
            "permissions":{"can_send_polls":true}}}));
        s.apply(
            &json!({"@type":"updateSupergroup","supergroup":{"id":5,"status":{"@type":"chatMemberStatusMember"}}}),
        );
        s.select(-5);
        s.take_requests();
        s
    }
    fn quiz() -> PollDraft {
        PollDraft {
            question: "Test?".into(),
            options: vec![("A".into(), false), ("".into(), false), ("B".into(), true)],
            anonymous: false,
            multiple: false,
            quiz: true,
            explanation: "B!".into(),
        }
    }

    #[test]
    fn polls_in_saved_messages_and_non_service_bots() {
        let mut s = setup();
        for (user, bot, support, allowed) in [
            (1, false, false, true),
            (2, false, false, false),
            (3, true, false, true),
            (4, true, true, false),
            (489_000, true, false, false),
            (REPLIES, true, false, false),
        ] {
            let kind = if bot { "userTypeBot" } else { "userTypeRegular" };
            s.apply(&json!({"@type":"updateUser","user":{"id":user,"type":{"@type":kind},"is_support":support}}));
            s.apply(&json!({"@type":"updateNewChat","chat":{"id":user,"type":{"user_id":user}}}));
            s.select(user);
            assert_eq!(s.can_poll(), allowed);
        }
    }

    #[test]
    fn quiz_shape_limits_and_permissions() {
        let mut s = setup();
        let mut q = quiz();
        q.question = "🦀".repeat(128);
        assert!(!s.create_poll(q));
        let mut q = quiz();
        q.options[2].1 = false;
        assert!(!s.create_poll(q));
        assert!(s.create_poll(quiz()));
        assert!(!s.create_poll(quiz()));
        let r = s.take_requests();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["@type"], "sendMessage");
        let p = &r[0]["input_message_content"];
        assert_eq!(p["@type"], "inputMessagePoll");
        assert_eq!(p["options"][1]["text"]["text"], "B");
        assert_eq!(p["type"]["@type"], "inputPollTypeQuiz");
        assert_eq!(p["type"]["correct_option_ids"], json!([1]));
        assert_eq!(p["type"]["explanation"]["text"], "B!");
        s.apply(&json!({"@type":"error","message":"NO","@extra":r[0]["@extra"]}));
        assert_eq!(s.creation.error.as_deref(), Some("NO"));
        s.apply(&json!({"@type":"updateChatPermissions","chat_id":-5,"permissions":{"can_send_polls":false}}));
        assert!(!s.create_poll(quiz()));
    }

    #[test]
    fn pending_poll_does_not_send_twice() {
        let mut s = setup();
        let mut q = quiz();
        q.quiz = false;
        q.multiple = true;
        assert!(s.create_poll(q));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["input_message_content"]["allows_multiple_answers"], true);
        assert_eq!(r["input_message_content"]["type"]["@type"], "inputPollTypeRegular");
        s.apply(&json!({"@type":"message","id":97,"sending_state":{"@type":"messageSendingStatePending"},"@extra":r["@extra"]}));
        assert!(!s.create_poll(quiz()));
        s.apply(&json!({"@type":"updateMessageSendFailed","message":{"chat_id":-5},"old_message_id":97,"error":{"message":"FAILED"}}));
        assert_eq!(s.creation.error.as_deref(), Some("FAILED"));
        assert!(s.create_poll(quiz()));
    }

    #[test]
    fn creation_only_once_and_late_result_is_ignored() {
        let mut s = setup();
        assert!(!s.create_chat(false, "A", "", vec![1]));
        assert!(s.create_chat(false, "A", "", vec![1, 42, 42]));
        assert!(!s.create_chat(false, "A", "", vec![42]));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "createNewBasicGroupChat");
        assert_eq!(r["user_ids"], json!([42]));
        s.reset_creation();
        assert!(s.create_chat(true, "Channel", "About", vec![]));
        s.apply(&json!({"@type":"createdBasicGroupChat","chat":{"id":-7},"@extra":r["@extra"]}));
        assert!(s.creation.busy && !s.dialogs.contains_key(&-7));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "createNewSupergroupChat");
        assert_eq!(r["is_channel"], true);
        assert_eq!(r["description"], "About");
        s.apply(&json!({"@type":"chat","id":-8,"title":"Channel","type":{"supergroup_id":8,"is_channel":true},"@extra":r["@extra"]}));
        assert_eq!(s.creation.created, Some(-8));
        assert!(s.dialogs[&-8].channel);
    }
}

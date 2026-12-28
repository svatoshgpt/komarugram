use super::*;
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub struct Share {
    seq: u64,
    query: String,
    found: Vec<i64>,
    public: Vec<i64>,
    queue: VecDeque<(i64, Vec<i64>)>,
    topic: Value,
    comment: String,
    pending: HashSet<(i64, i64)>,
    pub sending: bool,
    pub done: bool,
    pub error: Option<String>,
}

impl Session {
    pub fn reset_share(&mut self) {
        self.share = Share { seq: self.share.seq + 1, ..Default::default() };
    }

    pub fn search_share(&mut self, query: &str) {
        if self.share.sending || self.share.error.is_some() {
            return;
        }
        self.reset_share();
        let query = query.trim();
        self.share.query = query.trim_start_matches('@').to_lowercase();
        if !query.is_empty() {
            let seq = self.share.seq;
            self.requests.push(json!({"@type":"searchChatsOnServer","query":query,"limit":100,
                "@extra":{"kind":"share","part":"local","seq":seq}}));
            self.requests.push(json!({"@type":"searchPublicChats","query":query,
                "@extra":{"kind":"share","part":"public","seq":seq}}));
        }
    }

    fn share_allowed(&self, id: i64) -> bool {
        self.dialogs.get(&id).is_some_and(|d| {
            if d.private {
                !d.peer_id.and_then(|id| self.faces.get(&id)).is_some_and(|face| face.deleted)
            } else {
                !d.channel || self.group(id).is_some()
            }
        })
            && self.writing(id) == Writing::Allowed
    }

    pub fn share_chats(&self) -> Vec<i64> {
        let q = &self.share.query;
        let mine = self.my_chat();
        let mut ids = Vec::new();
        for (&id, d) in &self.dialogs {
            if (Some(id) != mine && !d.in_chat_list()) || !self.share_allowed(id) {
                continue;
            }
            if !q.is_empty() {
                let name = self.chat_username(id).to_lowercase();
                let mut title = d.title.to_lowercase();
                if Some(id) == mine {
                    title.push_str(" избранное saved messages");
                }
                if !q.split_whitespace().all(|s| name.starts_with(s)
                    || title.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(s))) {
                    continue;
                }
            }
            ids.push(id);
        }
        ids.sort_unstable_by_key(|&id| {
            let d = &self.dialogs[&id];
            std::cmp::Reverse((Some(id) == mine, d.order(MAIN), d.order(ARCHIVE), id))
        });
        let mut seen: HashSet<_> = ids.iter().copied().collect();
        for &id in self.share.found.iter().chain(&self.share.public) {
            if seen.insert(id) && self.share_allowed(id) {
                ids.push(id);
            }
        }
        ids
    }

    pub fn forward_commented(&mut self, from:i64, ids:Vec<i64>, to:&[i64], copy:bool, remove:bool, comment:&str) {
        if self.share.sending { return; }
        if comment.encode_utf16().count()>4096 {
            self.share.error=Some("MESSAGE_TOO_LONG".into());
            return;
        }
        self.share.comment=comment.trim().to_owned();
        self.forward(from,ids,to,copy,remove);
    }

    pub fn submit_forward(&mut self, from: i64, ids: Vec<i64>, copy: bool, remove: bool, input: &str) -> bool {
        let chat = self.history.chat;
        if self.stage != Stage::Ready || self.share.sending || self.share.done || self.share.error.is_some()
            || from == 0 || ids.is_empty() || ids.iter().any(|&id| id<=0) || !self.share_allowed(chat) || self.draft_locked() {
            return false;
        }
        if !input.trim().is_empty() && !self.submit(input) {
            return false;
        }
        self.share.topic = self.place();
        self.forward(from, ids, &[chat], copy, remove);
        self.share.sending
    }

    pub fn forward(&mut self, from: i64, mut ids: Vec<i64>, to: &[i64], copy: bool, remove: bool) {
        if self.stage != Stage::Ready || from == 0 || self.share.sending || self.share.done
            || self.share.error.is_some() || to.is_empty() || ids.is_empty() || ids.iter().any(|&i| i <= 0) {
            return;
        }
        if !to.iter().all(|&id| self.share_allowed(id)) {
            self.share.error = Some("CHAT_WRITE_FORBIDDEN".into());
            return;
        }
        ids.sort_unstable();
        ids.dedup();
        self.share.sending = true;
        self.share.seq += 1;
        let mut seen = HashSet::new();
        for &chat in to.iter().filter(|&&id| seen.insert(id)) {
            if !self.share.comment.is_empty() {
                self.share.queue.push_back((chat, Vec::new()));
            }
            for batch in ids.chunks(100) {
                self.share.queue.push_back((chat, batch.to_vec()));
            }
        }
        self.forward_next(from, copy || remove, remove);
    }

    fn forward_next(&mut self, from: i64, copy: bool, remove: bool) {
        if let Some((chat, ids)) = self.share.queue.pop_front() {
            self.share.seq += 1;
            if ids.is_empty() {
                self.requests.push(json!({"@type":"sendMessage","chat_id":chat,
                    "input_message_content":{"@type":"inputMessageText","text":{"@type":"formattedText","text":self.share.comment}},
                    "@extra":{"kind":"share","seq":self.share.seq,"part":"comment","chat":chat,"from":from,"copy":copy,"remove":remove}}));
                return;
            }
            self.requests.push(json!({"@type":"forwardMessages","chat_id":chat,"from_chat_id":from,
                "topic_id":self.share.topic,"message_ids":ids,"send_copy":copy,"remove_caption":remove,
                "@extra":{"kind":"share","seq":self.share.seq,"part":"send","chat":chat,
                    "from":from,"count":ids.len(),"copy":copy,"remove":remove}}));
        } else {
            self.share.done = true;
        }
    }

    pub(super) fn share_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let s = &mut self.share;
        if extra["seq"] != s.seq {
            return;
        }
        match text(&extra["part"]) {
            "local" | "public" => {
                let ids = event["chat_ids"].as_array().into_iter().flatten().map(number).collect();
                if extra["part"] == "public" { s.public = ids } else { s.found = ids }
            }
            "comment" if s.sending && !s.done => {
                if event["@type"]!="message" || number(&event["id"])==0 || event["sending_state"]["@type"]=="messageSendingStateFailed" {
                    s.sending=false;
                    s.error=Some(event["message"].as_str().unwrap_or("COMMENT_FAILED").into());
                    return;
                }
                if event["sending_state"]["@type"]=="messageSendingStatePending" {
                    s.pending.insert((number(&extra["chat"]),number(&event["id"])));
                }
                self.forward_next(number(&extra["from"]),extra["copy"]==true,extra["remove"]==true);
            }
            "send" if s.sending && !s.done => {
                let messages = event["messages"].as_array().map_or(&[][..], Vec::as_slice);
                if event["@type"] != "messages" || extra["count"] != messages.len()
                    || messages.iter().any(|m| number(&m["id"]) == 0 || m["sending_state"]["@type"] == "messageSendingStateFailed") {
                    let error = event["message"].as_str().or_else(|| {
                        messages.iter().find_map(|m| m["sending_state"]["error"]["message"].as_str())
                    });
                    s.error = Some(error.unwrap_or("FORWARD_FAILED").into());
                    s.sending = false;
                    return;
                }
                for m in messages {
                    if m["sending_state"]["@type"] == "messageSendingStatePending" {
                        s.pending.insert((number(&extra["chat"]), number(&m["id"])));
                    }
                }
                self.forward_next(number(&extra["from"]), extra["copy"] == true, extra["remove"] == true);
            }
            _ => (),
        }
    }

    pub(super) fn share_update(&mut self, event: &Value) {
        let s = &mut self.share;
        if !s.sending || !matches!(text(&event["@type"]), "updateMessageSendFailed" | "updateMessageSendSucceeded") {
            return;
        }
        if s.pending.remove(&(number(&event["message"]["chat_id"]), number(&event["old_message_id"])))
            && event["@type"] == "updateMessageSendFailed" {
            s.error = Some(event["error"]["message"].as_str().unwrap_or("FORWARD_FAILED").into());
            s.sending = false;
        }
    }

    pub fn share_finished(&self) -> bool {
        self.share.done && self.share.pending.is_empty() && self.share.error.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Session {
        let mut s = Session { stage: Stage::Ready, my_id: 7, ..Default::default() };
        for id in [5, 7, 9] {
            s.apply(&json!({"@type":"updateNewChat","chat":{"id":id,"title":"Test","type":{"user_id":id},
                "positions":[{"list":{"@type":"chatListMain"},"order":id.to_string()}]}}));
        }
        s.take_requests();
        s
    }

    #[test]
    fn comment_precedes_forward_and_double_submit_is_ignored() {
        let mut s = setup();
        s.select(5);
        s.take_requests();
        assert!(s.submit_forward(9, vec![2,1], false, false, "hello"));
        assert!(!s.submit_forward(9, vec![2,1], false, false, "again"));
        let r = s.take_requests();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0]["input_message_content"]["text"]["text"], "hello");
        assert_eq!(r[1]["@type"], "forwardMessages");
        assert_eq!(r[1]["message_ids"], json!([1,2]));
    }

    #[test]
    fn each_recipient_gets_the_comment_first() {
        let mut s=setup();
        s.forward_commented(9,vec![4],&[5,7],true,false,"hello");
        for chat in [5,7] {
            let r=s.take_requests().pop().unwrap();
            assert_eq!(r["chat_id"],chat);
            assert_eq!(r["input_message_content"]["text"]["text"],"hello");
            s.apply(&json!({"@type":"message","id":9,"@extra":r["@extra"]}));
            let r=s.take_requests().pop().unwrap();
            assert_eq!(r["chat_id"],chat);
            assert_eq!(r["@type"],"forwardMessages");
            s.apply(&json!({"@type":"messages","messages":[{"id":10}],"@extra":r["@extra"]}));
        }
        assert!(s.share_finished());
    }

    #[test]
    fn search_scoped_and_ordered() {
        let mut s = setup();
        s.search_share("missing");
        let old = s.take_requests();
        s.search_share("tes");
        assert_eq!(s.share_chats(), [7, 9, 5]);
        s.search_share("another");
        s.apply(&json!({"@type":"chats","@extra":old[0]["@extra"],"chat_ids":[7]}));
        assert!(s.share_chats().is_empty());
        assert!(s.take_requests().iter().all(|r| r["@type"] != "forwardMessages"));
    }

    #[test]
    fn sorted_batches_and_final_delivery() {
        let mut s = setup();
        s.forward(4, (1..=101).rev().chain([3]).collect(), &[7,7], false, true);
        s.forward(4, vec![1], &[7], false, false);
        let requests = s.take_requests();
        assert_eq!(requests.len(), 1);
        let r = &requests[0];
        assert_eq!(r["message_ids"], json!((1..=100).collect::<Vec<_>>()));
        assert!(r["send_copy"] == true && r["remove_caption"] == true);
        s.apply(&json!({"@type":"messages","@extra":r["@extra"],"messages":vec![json!({"id":8});100]}));
        let next = s.take_requests();
        assert_eq!(next[0]["message_ids"], json!([101]));
        s.apply(&json!({"@type":"messages","@extra":next[0]["@extra"],"messages":[{"id":12,
            "sending_state":{"@type":"messageSendingStatePending"}}]}));
        assert!(!s.share_finished());
        s.apply(&json!({"@type":"updateMessageSendFailed","message":{"chat_id":7},"old_message_id":12,
            "error":{"message":"CHAT_WRITE_FORBIDDEN"}}));
        assert_eq!(s.share.error.as_deref(), Some("CHAT_WRITE_FORBIDDEN"));
        assert!(!s.share_finished());
    }

    #[test]
    fn readonly_and_deleted_chats_are_excluded() {
        let mut s = setup();
        s.apply(&json!({"@type":"updateUser","user":{"id":5,"type":{"@type":"userTypeDeleted"}}}));
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":-4,"type":{"supergroup_id":4,"is_channel":true},
            "positions":[{"list":{"@type":"chatListMain"},"order":"15"}]}}));
        s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":4,"is_channel":true,
            "status":{"@type":"chatMemberStatusMember"}}}));
        assert_eq!(s.share_chats(), [7, 9]);
        s.forward(4, vec![1], &[-4], false, false);
        assert!(s.take_requests().iter().all(|r| r["@type"] != "forwardMessages"));
    }

    #[test]
    fn success_waits_for_pending_messages() {
        let mut s = setup();
        s.forward(4, vec![6], &[5], true, false);
        let r = s.take_requests().pop().unwrap();
        s.apply(&json!({"@type":"messages","@extra":r["@extra"],"messages":[{"id":10,
            "sending_state":{"@type":"messageSendingStatePending"}}]}));
        assert!(!s.share_finished());
        s.apply(&json!({"@type":"updateMessageSendSucceeded","message":{"chat_id":5},"old_message_id":10}));
        assert!(s.share_finished());
    }

    #[test]
    fn rejected_or_partial_batch_stops() {
        for mut reply in [json!({"@type":"error","message":"DENIED"}),json!({"@type":"messages","messages":[null]})] {
            let mut s = setup();
            s.forward(4, vec![6], &[5,9], false, false);
            reply["@extra"] = s.take_requests()[0]["@extra"].clone();
            s.apply(&reply);
            assert!(s.share.error.is_some() && !s.share_finished());
            assert!(s.take_requests().is_empty());
        }
    }
}

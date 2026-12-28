use super::*;

#[derive(Default)]
pub(super) struct Keyboards {
    ids: HashMap<i64, i64>,
    current: Option<Keyboard>,
    seq: u64,
    hidden: HashMap<i64, i64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Color { Normal, Primary, Danger, Success }

pub struct Button {
    pub label: String,
    pub enabled: bool,
    pub color: Color,
}

pub struct Keyboard {
    pub id: i64,
    pub rows: Vec<Vec<Button>>,
    pub placeholder: String,
    pub force: bool,
    pub resize: bool,
    pub once: bool,
    pub shown: bool,
    topic: i64,
}

impl Keyboard {
    fn parse(id: i64, topic: i64, data: &Value) -> Option<Self> {
        let force = match text(&data["@type"]) {
            "replyMarkupForceReply" => true,
            "replyMarkupShowKeyboard" => false,
            "replyMarkupRemoveKeyboard" => return None,
            _ => return None,
        };
        let mut rows = Vec::new();
        for row in data["rows"].as_array().into_iter().flatten() {
            let buttons: Vec<_> = row.as_array().into_iter().flatten().map(|b| Button {
                label: text(&b["text"]).to_owned(),
                enabled: b["type"]["@type"] == "keyboardButtonTypeText" && !text(&b["text"]).is_empty(),
                color: match text(&b["style"]["@type"]) {
                    "buttonStylePrimary" => Color::Primary,
                    "buttonStyleDanger" => Color::Danger,
                    "buttonStyleSuccess" => Color::Success,
                    _ => Color::Normal,
                },
            }).collect();
            if !buttons.is_empty() { rows.push(buttons); }
        }
        if !force && rows.is_empty() { return None; }
        Some(Self { id, topic, rows, force, resize: data["resize_keyboard"] == true,
            once: force || data["one_time"] == true, shown: true,
            placeholder: text(&data["input_field_placeholder"]).into() })
    }
}

impl Session {
    pub(super) fn keyboard_update(&mut self, event: &Value) {
        let chat = number(&event["chat_id"]);
        let (chat, id) = match text(&event["@type"]) {
            "updateNewChat" => (number(&event["chat"]["id"]), number(&event["chat"]["reply_markup_message_id"])),
            "updateDeleteMessages" if event["from_cache"] != true && self.keyboards.ids.get(&chat)
                .is_some_and(|id| event["message_ids"].as_array().is_some_and(|ids| ids.contains(&json!(id)))) => (chat, 0),
            "updateMessageEdited" if self.keyboards.ids.get(&chat).is_some_and(|id| event["message_id"] == *id)
                && chat == self.history.chat => {
                    let id = number(&event["message_id"]);
                    self.keyboards.seq += 1;
                    self.install_keyboard(id, self.history.topic, &event["reply_markup"]);
                    return;
                }
            _ => return,
        };
        self.keyboard_markup(chat, id);
    }

    pub(super) fn keyboard_markup(&mut self, chat: i64, id: i64) {
        if self.keyboards.ids.get(&chat).copied().unwrap_or(0) == id { return; }
        self.keyboards.hidden.remove(&chat);
        if id > 0 {
            self.keyboards.ids.insert(chat, id);
        } else {
            self.keyboards.ids.remove(&chat);
        }
        if chat == self.history.chat {
            self.load_keyboard();
        }
    }

    pub(super) fn load_keyboard(&mut self) {
        let chat = self.history.chat;
        self.keyboards.current = None;
        self.keyboards.seq += 1;
        let Some(&id) = self.keyboards.ids.get(&chat) else { return };
        self.requests.push(json!({"@type":"getMessage","chat_id":chat,"message_id":id,
            "@extra":{"kind":"keyboard","seq":self.keyboards.seq,"chat":chat,"id":id}}));
    }

    fn install_keyboard(&mut self, id: i64, topic: i64, data: &Value) {
        let chat = self.history.chat;
        let mut keyboard = Keyboard::parse(id, topic, data);
        if let Some(k) = &mut keyboard {
            k.shown = self.keyboards.hidden.get(&chat) != Some(&id);
        }
        self.keyboards.current = keyboard;
    }

    pub(super) fn keyboard_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let chat = self.history.chat;
        if extra["seq"] != self.keyboards.seq || extra["chat"] != chat { return; }
        if extra["part"] == "send" {
            if event["@type"] == "error" {
                self.error = Some(text(&event["message"]).to_owned());
                self.show_keyboard(true);
            }
            return;
        }
        if event["@type"] == "message" && event["chat_id"] == chat && event["id"] == extra["id"] {
            self.install_keyboard(number(&event["id"]), number(&event["topic_id"]["forum_topic_id"]),
                &event["reply_markup"]);
        }
    }

    pub fn keyboard(&self) -> Option<&Keyboard> {
        self.keyboards.current.as_ref().filter(|k| self.keyboards.ids.get(&self.history.chat) == Some(&k.id)
            && (self.history.topic == 0 || self.history.topic == k.topic) && self.can_write())
    }

    pub fn show_keyboard(&mut self, shown: bool) {
        if let Some(k) = &mut self.keyboards.current {
            k.shown = shown;
            if shown {
                self.keyboards.hidden.remove(&self.history.chat);
            } else {
                self.keyboards.hidden.insert(self.history.chat, k.id);
            }
        }
    }

    pub fn forced_reply(&self) -> Option<i64> {
        self.keyboard().filter(|k| k.force && k.shown).map(|k| k.id)
    }

    pub(super) fn keyboard_target(&mut self, reply: Value) -> Value {
        if let Some(id) = self.forced_reply() && (reply.is_null() || reply["message_id"] == id) {
            self.show_keyboard(false);
            return json!({"@type":"inputMessageReplyToMessage","message_id":id});
        }
        reply
    }

    pub fn press_key(&mut self, id: i64, row: usize, col: usize) {
        let Some(k) = self.keyboard().filter(|k| self.stage == Stage::Ready && k.shown && k.id == id) else { return };
        let Some(b) = k.rows.get(row).and_then(|r| r.get(col)).filter(|b| b.enabled) else { return };
        let once = k.once;
        let request = json!({"@type":"sendMessage","chat_id":self.history.chat,"topic_id":self.place(),
            "reply_to":{"@type":"inputMessageReplyToMessage","message_id":id},
            "input_message_content":{"@type":"inputMessageText","clear_draft":false,
                "text":{"@type":"formattedText","text":b.label}},
            "@extra":{"kind":"keyboard","part":"send","seq":self.keyboards.seq,"chat":self.history.chat}});
        self.requests.push(request);
        if once { self.show_keyboard(false); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Session {
        let mut s = Session { stage: Stage::Ready, ..Default::default() };
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":7,"type":{"user_id":7},"reply_markup_message_id":15}}));
        s.select(7);
        s
    }

    fn answer(s: &mut Session, data: Value) -> Value {
        let req = s.take_requests().into_iter().find(|r| r["@type"] == "getMessage").unwrap();
        json!({"@type":"message","@extra":req["@extra"],"chat_id":7,"id":req["message_id"],"reply_markup":data})
    }

    #[test]
    fn only_text_sends_and_once_hides() {
        let mut s = setup();
        let reply = answer(&mut s, json!({"@type":"replyMarkupShowKeyboard","one_time":true,"resize_keyboard":true,
            "rows":[[{"text":"Go","type":{"@type":"keyboardButtonTypeText"},"style":{"@type":"buttonStyleSuccess"}},
                {"text":"Phone","type":{"@type":"keyboardButtonTypeRequestPhoneNumber"}}]]}));
        s.apply(&reply);
        assert!(s.keyboard().unwrap().resize);
        assert!(s.keyboard().unwrap().rows[0][0].color == Color::Success);
        s.press_key(15,0,1);
        assert!(s.take_requests().is_empty());
        s.press_key(15,0,0);
        s.press_key(15,0,0);
        let sent = s.take_requests();
        assert_eq!(sent.len(),1);
        assert_eq!(sent[0]["input_message_content"]["text"]["text"],"Go");
        assert_eq!(sent[0]["reply_to"]["message_id"],15);
        assert!(!s.keyboard().unwrap().shown);
    }

    #[test]
    fn switching_chats_and_removing_a_keyboard() {
        let mut s = setup();
        let old = answer(&mut s, json!({"@type":"replyMarkupForceReply"}));
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":8,"type":{"user_id":8}}}));
        s.select(8);
        s.apply(&old);
        assert!(s.keyboard().is_none());
        s.select(7);
        let fresh = answer(&mut s, json!({"@type":"replyMarkupForceReply","input_field_placeholder":"Answer"}));
        s.apply(&fresh);
        assert_eq!(s.keyboard().unwrap().placeholder, "Answer");
        s.apply(&json!({"@type":"updateMessageEdited","chat_id":7,"message_id":15,
            "reply_markup":{"@type":"replyMarkupRemoveKeyboard"}}));
        s.apply(&fresh);
        assert!(s.keyboard().is_none());
    }

    #[test]
    fn stale_replies_and_force() {
        let mut s = setup();
        let old = answer(&mut s, json!({"@type":"replyMarkupForceReply"}));
        s.apply(&json!({"@type":"updateChatReplyMarkup","chat_id":7,"reply_markup_message_id":18}));
        let new = answer(&mut s, json!({"@type":"replyMarkupForceReply"}));
        s.apply(&new);
        s.apply(&old);
        assert_eq!(s.forced_reply(),Some(18));
        assert!(s.submit("hello"));
        assert_eq!(s.take_requests().last().unwrap()["reply_to"]["message_id"],18);
        assert_eq!(s.forced_reply(),None);
        s.apply(&json!({"@type":"updateChatReplyMarkup","chat_id":7,"reply_markup_message_id":0}));
        s.apply(&new);
        assert!(s.keyboard().is_none());
    }
}

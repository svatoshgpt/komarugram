//! Jumps to a day, by `ApiWrap::requestMessageAfterDate`.

use super::*;

impl Session {
    /// `from` and `till` are times where the day starts and where it ends.
    pub fn jump_to_day(&mut self, from: i64, till: i64) {
        if self.stage != Stage::Ready || self.history.chat == 0 || self.history.topic != 0 {
            return;
        }
        self.day_seq += 1;
        self.ask_day(from - 1, till, "before");
    }

    fn ask_day(&mut self, date: i64, till: i64, part: &str) {
        self.requests.push(json!({"@type":"getChatMessageByDate","chat_id":self.history.chat,"date":date,
            "@extra":{"kind":"day","part":part,"seq":self.day_seq,"chat":self.history.chat,"till":till}}));
    }

    pub(super) fn day_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        if extra["seq"] != self.day_seq || extra["chat"] != self.history.chat {
            return;
        }
        let failed = event["@type"] == "error";
        let id = number(&event["id"]);
        match text(&extra["part"]) {
            // There is nothing before the day, so it is the first one.
            "before" if failed || id <= 0 => self.ask_day(number(&extra["till"]) - 1, 0, "last"),
            "before" => {
                self.day_before = id;
                self.requests.push(json!({"@type":"getChatHistory","chat_id":self.history.chat,"from_message_id":id,
                    "offset":-1,"limit":2,"only_local":false,
                    "@extra":{"kind":"day","part":"next","seq":self.day_seq,"chat":self.history.chat}}));
            }
            "next" => {
                let ids = event["messages"].as_array().into_iter().flatten().map(|message| number(&message["id"]));
                self.day_found = Some(ids.max().unwrap_or(0).max(self.day_before));
            }
            _ if !failed && id > 0 => self.day_found = Some(id),
            _ => {}
        }
    }

    /// The message to show, once.
    pub fn take_day(&mut self) -> Option<i64> {
        self.day_found.take()
    }
}

#[test]
fn a_day_is_found_by_its_first_message() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 5;
    s.jump_to_day(1000, 2000);
    let first = s.take_requests().pop().unwrap();
    assert_eq!((first["@type"].as_str(), first["date"].as_i64()), (Some("getChatMessageByDate"), Some(999)));
    s.apply(&json!({"@type":"message","id":40,"@extra":first["@extra"]}));
    let next = s.take_requests().pop().unwrap();
    assert_eq!((next["from_message_id"].as_i64(), next["offset"].as_i64()), (Some(40), Some(-1)));
    s.apply(&json!({"@type":"messages","messages":[{"id":41},{"id":40}],"@extra":next["@extra"]}));
    assert_eq!((s.take_day(), s.take_day()), (Some(41), None));

    s.jump_to_day(1000, 2000);
    let first = s.take_requests().pop().unwrap();
    s.apply(&json!({"@type":"error","code":404,"@extra":first["@extra"]}));
    let last = s.take_requests().pop().unwrap();
    assert_eq!(last["date"], 1999);
    s.history.chat = 6;
    s.apply(&json!({"@type":"message","id":50,"@extra":last["@extra"]}));
    assert_eq!(s.take_day(), None);
}

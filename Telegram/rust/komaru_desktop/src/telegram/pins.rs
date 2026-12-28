use super::*;

impl Session {
    pub(super) fn reload_pin(&mut self) {
        self.pin_seq += 1;
        // Topics have pinned messages of their own, they are not known yet.
        if self.history.chat != 0 && self.history.topic == 0 {
            self.requests.push(
                json!({"@type":"getChatPinnedMessage","chat_id":self.history.chat,
                "@extra":{"kind":"pin","seq":self.pin_seq}}),
            );
        }
    }

    pub(super) fn pin_result(&mut self, event: &Value) {
        if event["@extra"]["seq"] == self.pin_seq && self.history.chat != 0 {
            if event["chat_id"] == self.history.chat && number(&event["id"]) > 0 {
                self.pinned = Some((number(&event["id"]), history::preview(&event["content"])));
            } else if event["code"] == 404 {
                self.pinned = None;
            }
        }
    }

    pub fn jump_to(&mut self, id: i64) {
        if self.history.chat == 0 || id <= 0 || self.stage != Stage::Ready {
            return;
        }
        if !self.history.rows.contains_key(&id) {
            self.stop_media();
            let h = &mut self.history;
            *h = History::new(h.chat, h.topic, h.generation + 1);
            h.loading = true;
            h.has_newer = true;
            let request = h.request(id, -20, 41);
            self.requests.push(request);
        }
        self.history.jump = Some(id);
    }
}

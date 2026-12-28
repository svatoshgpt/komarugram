//! What can be done with messages that are chosen together.

use super::*;

/// `MaxSelectedItems` of `config.h`.
pub const MOST: usize = 100;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Rights {
    pub save: bool,
    pub forward: bool,
    pub delete_for_self: bool,
    pub delete_for_all: bool,
}

impl Session {
    /// Asks once for each message of the open chat.
    pub fn ask_rights(&mut self, ids: impl IntoIterator<Item = i64>) {
        let chat = self.history.chat;
        if self.stage != Stage::Ready || chat == 0 {
            return;
        }
        for id in ids.into_iter().filter(|&id| id > 0) {
            if !self.rights.contains_key(&(chat, id)) && self.rights_asked.insert((chat, id)) {
                self.requests.push(json!({"@type":"getMessageProperties","chat_id":chat,"message_id":id,
                    "@extra":{"kind":"rights","chat":chat,"id":id}}));
            }
        }
    }

    pub(super) fn rights_reply(&mut self, event: &Value) {
        let place = (number(&event["@extra"]["chat"]), number(&event["@extra"]["id"]));
        if !self.rights_asked.remove(&place) || event["@type"] == "error" {
            return;
        }
        let can = |name: &str| event[name] == true;
        self.rights.insert(place, Rights {
            save: can("can_be_saved"),
            forward: can("can_be_forwarded"),
            delete_for_self: can("can_be_deleted_only_for_self"),
            delete_for_all: can("can_be_deleted_for_all_users"),
        });
    }

    /// `None` until it is known.
    pub fn rights(&self, id: i64) -> Option<Rights> {
        self.rights.get(&(self.history.chat, id)).copied()
    }

    /// They can change, so they are asked for again with the next choice.
    pub fn forget_rights(&mut self) {
        self.rights.clear();
        self.rights_asked.clear();
    }

    pub fn delete_messages(&mut self, chat: i64, ids: &[i64], for_all: bool) {
        let ids: Vec<i64> = ids.iter().copied().filter(|&id| id > 0).take(MOST).collect();
        if self.stage != Stage::Ready || !self.dialogs.contains_key(&chat) || ids.is_empty() {
            return;
        }
        self.error = None;
        self.requests.push(json!({"@type":"deleteMessages","chat_id":chat,"message_ids":ids,"revoke":for_all,
            "@extra":{"kind":"delete"}}));
    }
}

#[test]
fn rights_are_asked_once_and_old_answers_are_ignored() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 5;
    s.ask_rights([1, 2, -3]);
    s.ask_rights([2]);
    let asked = s.take_requests();
    assert_eq!(asked.len(), 2);
    let answer = |request: &Value| json!({"@type":"messageProperties","can_be_saved":true,"can_be_forwarded":true,
        "@extra":request["@extra"]});
    s.apply(&answer(&asked[0]));
    assert_eq!(s.rights(1), Some(Rights { save: true, forward: true, ..Default::default() }));
    assert_eq!(s.rights(2), None);
    s.forget_rights();
    s.apply(&answer(&asked[1]));
    assert_eq!((s.rights(1), s.rights(2)), (None, None));
}

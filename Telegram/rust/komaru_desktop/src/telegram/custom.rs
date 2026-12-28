//! Emoji with their own images.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomEmoji {
    /// The file of its still image.
    pub file: i64,
    pub animation: Option<i64>,
    /// It takes the color of the text.
    pub repaint: bool,
}

impl Session {
    /// The face of somebody or of a chat.
    pub fn face(&self, peer: Peer) -> Option<&Face> {
        match peer {
            Peer::User(id) => self.faces.get(&id),
            Peer::Chat(id) => {
                let chat = self.dialogs.get(&id)?;
                let user = chat.peer_id.filter(|_| chat.private);
                user.and_then(|user| self.faces.get(&user)).or(Some(&chat.face))
            }
        }
    }

    /// Asks for images of the emoji that can be shown now.
    pub fn ask_custom(&mut self) {
        let mut ids = std::collections::BTreeSet::new();
        if let Some(draft) = self.draft() {
            ids.extend(draft.custom.iter().map(|(_, id)| *id));
        }
        ids.extend(self.mine.pattern.filter(|_| self.mine.open));
        ids.extend(self.profile.own.pattern);
        for (id, chat) in &self.dialogs {
            ids.extend(chat.custom.iter().map(|(_, id)| *id));
            ids.extend(self.face(Peer::Chat(*id)).and_then(|face| face.status));
        }
        for topic in self.forums.values().flat_map(|forum| &forum.topics) {
            ids.extend(topic.icon);
            ids.extend(topic.dialog.custom.iter().map(|(_, id)| *id));
        }
        for row in self.history.rows.values() {
            ids.extend(row.marks.iter().filter_map(|(_, mark)| match mark {
                Mark::Custom(id) => Some(*id),
                _ => None,
            }));
            let texts = row.poll.iter().flat_map(|poll| poll.texts());
            ids.extend(texts.flat_map(|text| &text.marks).filter_map(|(_, mark)| match mark {
                Mark::Custom(id) => Some(*id),
                _ => None,
            }));
            ids.extend(row.interaction.reactions.iter().filter_map(|r| r.custom));
            let author = row.user.and_then(|user| self.faces.get(&user));
            ids.extend(author.and_then(|face| face.status));
        }
        self.ask_custom_ids(ids);
    }

    pub fn ask_custom_ids(&mut self, mut ids: std::collections::BTreeSet<i64>) {
        ids.retain(|id| *id != 0 && !self.custom.contains_key(id));
        let ids: Vec<_> = ids.into_iter().collect();
        // The server gives up to 200 of them at once.
        for part in ids.chunks(200) {
            self.custom.extend(part.iter().map(|id| (*id, None)));
            let names: Vec<_> = part.iter().map(i64::to_string).collect();
            self.requests.push(json!({"@type":"getCustomEmojiStickers","custom_emoji_ids":names,
                "@extra":{"kind":"custom"}}));
        }
    }

    pub(super) fn custom_reply(&mut self, event: &Value) {
        for sticker in event["stickers"].as_array().into_iter().flatten() {
            let kind = &sticker["full_type"];
            let value = &kind["custom_emoji_id"];
            let Some(id) = value.as_i64().or_else(|| text(value).parse().ok()).filter(|id| *id != 0) else { continue };
            let Some(media) = Media::parse(sticker) else { continue };
            let animation = (media.lottie && media.bytes <= 2 << 20).then_some(media.id);
            if media.thumb.is_some() || animation.is_some() {
                let file = media.thumb.unwrap_or(-media.id);
                self.custom.insert(id, Some(CustomEmoji { file, animation, repaint: kind["needs_repainting"] == true }));
            }
        }
    }
}

#[test]
fn custom_emoji_are_asked_for_once() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateUser","user":{"id":7,"first_name":"Кот","emoji_status":{
        "type":{"@type":"emojiStatusTypeCustomEmoji","custom_emoji_id":"9007199254740993"}}}}));
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":7,"title":"Кот","type":{"user_id":7},
        "last_message":{"id":1,"content":{"@type":"messageText","text":{"text":"а 👍","entities":[
            {"offset":2,"length":2,"type":{"@type":"textEntityTypeCustomEmoji","custom_emoji_id":"5"}}]}}}}}));
    assert_eq!(s.dialogs[&7].custom, [(3..7, 5)]);
    s.ask_custom();
    s.ask_custom();
    let requests = s.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["custom_emoji_ids"], json!(["5", "9007199254740993"]));
    s.apply(&json!({"@type":"stickers","@extra":requests[0]["@extra"],"stickers":[{"@type":"sticker",
        "format":{"@type":"stickerFormatTgs"},"sticker":{"id":3,"size":9},
        "thumbnail":{"format":{"@type":"thumbnailFormatWebp"},"file":{"id":4,"size":9}},
        "full_type":{"@type":"stickerFullTypeCustomEmoji","custom_emoji_id":"5","needs_repainting":true}}]}));
    assert_eq!(s.custom[&5], Some(CustomEmoji { file: 4, animation: Some(3), repaint: true }));
    assert_eq!(s.custom[&9007199254740993], None);
}

#[test]
fn animations_can_have_no_thumbnail_and_can_be_videos() {
    let mut s = Session::default();
    s.custom_reply(&json!({"stickers":[
        {"@type":"sticker","format":{"@type":"stickerFormatTgs"},"sticker":{"id":10},
            "full_type":{"custom_emoji_id":1}},
        {"@type":"sticker","format":{"@type":"stickerFormatWebm"},"sticker":{"id":20},
            "thumbnail":{"format":{"@type":"thumbnailFormatWebp"},"file":{"id":21}},
            "full_type":{"custom_emoji_id":"2"}},
        {"@type":"sticker","format":{"@type":"stickerFormatTgs"},"sticker":{"id":30,"size":3000000},
            "full_type":{"custom_emoji_id":"3"}}
    ]}));
    assert_eq!(s.custom[&1].unwrap().animation, Some(10));
    assert_eq!(s.custom[&2], Some(CustomEmoji { file: 21, animation: Some(20), repaint: false }));
    assert!(!s.custom.contains_key(&3));
}

#[test]
fn custom_draft_round_trip() {
    let draft = Draft { text: "😀а🐈".into(), custom: vec![(6..10, 9007199254740993)], reply: None };
    let entities = draft.entities();
    assert_eq!(entities[0]["offset"], 3);
    assert_eq!(entities[0]["length"], 2);
    let mut dialog = Dialog::default();
    dialog.draft.receive(&json!({"content":{"@type":"draftMessageContentText",
        "text":{"text":draft.text,"entities":entities}}}));
    assert_eq!(dialog.draft().custom, draft.custom);
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    dialog.can_write = true;
    s.dialogs.insert(1, dialog);
    s.history.chat = 1;
    assert!(s.submit(&draft.text));
    assert_eq!(s.take_requests().last().unwrap()["input_message_content"]["text"]["entities"], json!(entities));
}

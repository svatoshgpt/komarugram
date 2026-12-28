use super::*;

impl Reaction {
    pub(super) fn parse(kind: &Value) -> Option<Self> {
        let mut custom = None;
        let paid = kind["@type"] == "reactionTypePaid";
        let emoji = match text(&kind["@type"]) {
            "reactionTypeEmoji" => kind["emoji"].as_str().filter(|s| !s.is_empty())?,
            "reactionTypePaid" => "⭐",
            "reactionTypeCustomEmoji" => {
                let id = &kind["custom_emoji_id"];
                custom = Some(id.as_i64().or_else(|| text(id).parse().ok()).filter(|&id| id != 0)?);
                "✨"
            }
            _ => return None,
        };
        Some(Self { emoji: emoji.into(), custom, paid, count: 0, chosen: false })
    }

    pub(super) fn same(&self, other: &Self) -> bool {
        self.custom == other.custom && self.paid == other.paid && self.emoji == other.emoji
    }
}

pub struct MessageMenu {
    pub id: i64,
    pub loading: bool,
    pub can_edit: bool,
    pub can_pin: bool,
    pub can_forward: bool,
    pub expanded: bool,
    pub reactions: Vec<Reaction>,
    pub can_copy: bool,
    pub delete_for_self: bool,
    pub delete_for_all: bool,
    seq: u64,
}

pub struct Editing {
    pub id: i64,
    pub busy: bool,
    seq: u64,
}

impl Session {
    pub fn open_message_menu(&mut self, id: i64) -> bool {
        self.message_menu = None;
        if self.stage != Stage::Ready
            || id <= 0
            || self
                .history
                .rows
                .get(&id)
                .is_none_or(|row| !row.status.is_empty())
        {
            return false;
        }
        self.action_seq += 1;
        self.message_menu = Some(MessageMenu {
            id,
            loading: true,
            can_edit: false,
            can_pin: false,
            can_forward: false,
            expanded: false,
            reactions: Vec::new(),
            can_copy: false,
            delete_for_self: false,
            delete_for_all: false,
            seq: self.action_seq,
        });
        self.requests.push(json!({"@type":"getMessageAvailableReactions","chat_id":self.history.chat,
            "message_id":id,"row_size":8,"@extra":{"kind":"available_reactions","seq":self.action_seq}}));
        self.requests.push(
            json!({"@type":"getMessageProperties","chat_id":self.history.chat,"message_id":id,
            "@extra":{"kind":"properties","seq":self.action_seq}}),
        );
        true
    }

    pub(super) fn message_properties(&mut self, event: &Value) {
        if let Some(menu) = &mut self.message_menu
            && event["@extra"]["seq"] == menu.seq
        {
            menu.loading = false;
            menu.can_pin = event["can_be_pinned_or_unpinned"] == true;
            menu.can_forward = event["can_be_forwarded"] == true;
            menu.can_edit = event["can_be_edited"] == true;
            menu.can_copy = event["can_be_saved"] == true;
            menu.delete_for_self = event["can_be_deleted_only_for_self"] == true;
            menu.delete_for_all = event["can_be_deleted_for_all_users"] == true;
        }
    }

    pub(super) fn available_reactions(&mut self, event: &Value) {
        let Some(menu) = &mut self.message_menu else { return };
        if event["@extra"]["seq"] != menu.seq {
            return;
        }
        let Some(row) = self.history.rows.get(&menu.id) else { return };
        let premium = self.faces.get(&self.my_id).is_some_and(|face| face.premium);
        menu.reactions.clear();
        for section in ["top_reactions", "recent_reactions", "popular_reactions"] {
            for entry in event[section].as_array().into_iter().flatten() {
                let Some(mut item) = Reaction::parse(&entry["type"]) else { continue };
                if item.paid || !premium && entry["needs_premium"] == true || menu.reactions.iter().any(|r| r.same(&item)) {
                    continue;
                }
                item.chosen = row.interaction.reactions.iter().any(|r| r.chosen && r.same(&item));
                menu.reactions.push(item);
            }
        }
        let custom = menu.reactions.iter().filter_map(|r| r.custom).collect();
        self.ask_custom_ids(custom);
    }

    /// The message of the menu and whether it is pinned now, it is asked about first.
    pub fn take_pin(&mut self) -> Option<(i64, i64, bool)> {
        let menu = self.message_menu.take().filter(|menu| menu.can_pin)?;
        let row = self.history.rows.get(&menu.id)?;
        Some((self.history.chat, menu.id, row.pinned))
    }

    pub fn pin_message(&mut self, chat: i64, id: i64, on: bool) {
        if self.stage != Stage::Ready { return; }
        self.requests.push(if !on {
            json!({"@type":"unpinChatMessage","chat_id":chat,"message_id":id})
        } else {
            json!({"@type":"pinChatMessage","chat_id":chat,"message_id":id,
                "disable_notification":true,"only_for_self":false})
        });
    }

    pub fn begin_edit(&mut self) -> Option<String> {
        let menu = self.message_menu.take()?;
        let row = self.history.rows.get(&menu.id)?;
        if !menu.can_edit || !matches!(row.edit, Edit::Plain(_)) {
            return None;
        }
        self.editing = Some(Editing {
            id: menu.id,
            busy: false,
            seq: 0,
        });
        self.error = None;
        Some(row.body.clone())
    }

    pub fn save_edit(&mut self, input: &str) {
        self.save_edit_with_custom(input, &[]);
    }

    pub fn save_edit_with_custom(&mut self, input: &str, custom: &[(std::ops::Range<usize>, i64)]) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        if editing.busy || self.stage != Stage::Ready || input.trim().is_empty() {
            return;
        }
        let Some(row) = self.history.rows.get(&editing.id) else {
            self.error = Some("Сообщение недоступно".into());
            return;
        };
        let own = row.marks.iter().filter_map(|(range, mark)| match mark {
            Mark::Custom(id) => Some((range.clone(), *id)),
            _ => None,
        });
        if row.body == input && own.eq(custom.iter().cloned()) {
            self.editing = None;
            return;
        }
        let Edit::Plain(options) = &row.edit else {
            self.error = Some("Измените форматированный текст в Telegram Desktop".into());
            return;
        };
        if input.chars().count() > 4096 {
            self.error = Some("Максимум 4096 символов в сообщении".into());
            return;
        }
        self.action_seq += 1;
        editing.seq = self.action_seq;
        editing.busy = true;
        let entities = Draft { text: input.into(), custom: custom.to_vec(), reply: None }.entities();
        self.error = None;
        self.requests.push(
            json!({"@type":"editMessageText","chat_id":self.history.chat,"message_id":editing.id,
            "input_message_content":{"@type":"inputMessageText","clear_draft":false,
            "link_preview_options":options,
            "text":{"@type":"formattedText","text":input,"entities":entities}},
            "@extra":{"kind":"edit","seq":self.action_seq}}),
        );
    }

    pub(super) fn edit_result(&mut self, event: &Value) {
        let failed = event["@type"] == "error";
        if let Some(editing) = &mut self.editing
            && event["@extra"]["seq"] == editing.seq
        {
            if failed {
                editing.busy = false;
            } else {
                self.editing = None;
            }
        }
        if failed {
            self.error = Some("Не удалось изменить сообщение".into());
        }
    }

    pub fn delete_message(&mut self, chat: i64, id: i64, for_all: bool) {
        if self.stage != Stage::Ready || !self.dialogs.contains_key(&chat) || id <= 0 {
            return;
        }
        self.error = None;
        self.requests.push(
            json!({"@type":"deleteMessages","chat_id":chat,"message_ids":[id],"revoke":for_all,
            "@extra":{"kind":"delete"}}),
        );
    }

    pub(super) fn forget_message(&mut self, id: i64) {
        if self.message_menu.as_ref().is_some_and(|m| m.id == id) {
            self.message_menu = None;
        }
        if self.editing.as_ref().is_some_and(|e| e.id == id) {
            self.editing = None;
        }
    }

    pub(super) fn stop_actions(&mut self) {
        self.message_menu = None;
        self.editing = None;
    }
}

#[test]
fn reaction_menu_checks_permissions_and_discards_late_replies() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 42;
    s.apply(&json!({"@type":"updateNewMessage","message":{"id":7,"chat_id":42,
        "content":{"@type":"messageText","text":{"text":"Hello"}},
        "interaction_info":{"reactions":{"reactions":[
            {"type":{"@type":"reactionTypeEmoji","emoji":"👍"},"is_chosen":true,"total_count":2},
            {"type":{"@type":"reactionTypePaid"},"total_count":1}]}}}}));
    assert!(s.open_message_menu(7));
    let old = s.take_requests();
    assert!(s.open_message_menu(7));
    let requests = s.take_requests();
    assert_eq!(requests[0]["@type"],"getMessageAvailableReactions");
    let reply = |req: &Value| json!({"@type":"availableReactions","@extra":req["@extra"],"top_reactions":[
        {"type":{"@type":"reactionTypeEmoji","emoji":"👍"}},{"type":{"@type":"reactionTypePaid"}}],
        "recent_reactions":[{"type":{"@type":"reactionTypeEmoji","emoji":"👍"}},
        {"type":{"@type":"reactionTypeCustomEmoji","custom_emoji_id":"123"}}]});
    s.apply(&reply(&old[0]));
    assert!(s.message_menu.as_ref().unwrap().reactions.is_empty());
    s.apply(&reply(&requests[0]));
    s.take_requests();
    let items = s.message_menu.as_ref().unwrap().reactions.clone();
    assert_eq!(items.len(),2);
    let paid = s.history.rows[&7].interaction.reactions[1].clone();
    s.react(7,&paid);
    s.react(7,&items[0]);
    s.react(7,&items[1]);
    let changes = s.take_requests();
    assert_eq!(changes.len(),2);
    assert_eq!(changes[0]["@type"],"removeMessageReaction");
    assert_eq!(changes[1]["@type"],"addMessageReaction");
    assert_eq!(changes[1]["reaction_type"]["custom_emoji_id"],"123");
    assert!(s.take_pin().is_none() && s.take_requests().is_empty());
    for (pinned, expected) in [(false,"pinChatMessage"),(true,"unpinChatMessage")] {
        s.history.touch(7, |r| r.pinned = pinned);
        s.open_message_menu(7);
        let request = s.take_requests().pop().unwrap();
        s.apply(&json!({"@type":"messageProperties","@extra":request["@extra"],"can_be_pinned_or_unpinned":true}));
        assert_eq!(s.take_pin(), Some((42, 7, pinned)));
        s.pin_message(42, 7, !pinned);
        assert_eq!(s.take_requests()[0]["@type"],expected);
    }
}

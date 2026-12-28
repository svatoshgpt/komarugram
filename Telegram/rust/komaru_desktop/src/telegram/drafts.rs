use super::*;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub custom: Vec<(std::ops::Range<usize>, i64)>,
    pub reply: Option<i64>,
}

#[derive(Default)]
pub(super) struct DraftState {
    current: Draft,
    protected: bool,
    dirty: bool,
    pending: Option<u64>,
}

impl DraftState {
    pub(super) fn receive(&mut self, value: &Value) {
        if self.dirty || self.pending.is_some() {
            return;
        }
        let content = &value["content"];
        let reply = &value["reply_to"];
        let custom: Vec<_> = history::marks(&content["text"]).into_iter().filter_map(|(range, mark)| {
            if let Mark::Custom(id) = mark { Some((range, id)) } else { None }
        }).collect();
        self.protected = !value.is_null()
            && (content["@type"] != "draftMessageContentText"
                || content["text"]["entities"]
                    .as_array()
                    .is_some_and(|v| v.len() != custom.len())
                || (!reply.is_null()
                    && (reply["@type"] != "inputMessageReplyToMessage"
                        || !reply["quote"].is_null()
                        || number(&reply["checklist_task_id"]) != 0
                        || !text(&reply["poll_option_id"]).is_empty()))
                || !value["suggested_post_info"].is_null()
                || !matches!(text(&value["effect_id"]), "" | "0"));
        self.current = if self.protected {
            Draft::default()
        } else {
            Draft {
                custom,
                text: text(&content["text"]["text"]).to_owned(),
                reply: reply["message_id"].as_i64().filter(|v| *v > 0),
            }
        };
    }
}

impl Dialog {
    pub fn draft(&self) -> &Draft {
        &self.draft.current
    }

    pub fn protected_draft(&self) -> bool {
        self.draft.protected
    }
}

impl Draft {
    pub(super) fn entities(&self) -> Vec<Value> {
        self.custom.iter().filter_map(|(range, id)| {
            let part = self.text.get(range.clone())?;
            Some(json!({"@type":"textEntity","offset":self.text[..range.start].encode_utf16().count(),
                "length":part.encode_utf16().count(),"type":{"@type":"textEntityTypeCustomEmoji",
                "custom_emoji_id":id.to_string()}}))
        }).collect()
    }

    pub(super) fn target(&self) -> Value {
        self.reply.map_or(
            Value::Null,
            |id| json!({"@type":"inputMessageReplyToMessage","message_id":id}),
        )
    }
}

impl Session {
    /// A draft that can not be changed here.
    pub fn draft_locked(&self) -> bool {
        self.thread().is_some_and(Dialog::protected_draft)
    }

    pub fn draft(&self) -> Option<&Draft> {
        self.thread().map(Dialog::draft)
    }

    pub fn change_draft(&mut self, draft: Draft) -> bool {
        let ready = self.stage == Stage::Ready;
        let Some(dialog) = self.thread_mut(self.history.chat, self.history.topic) else {
            return false;
        };
        let d = &mut dialog.draft;
        if !ready || d.protected || d.current == draft {
            return false;
        }
        d.current = draft;
        d.dirty = true;
        true
    }

    pub fn save_draft(&mut self, chat: i64) {
        let topic = if chat == self.history.chat { self.history.topic } else { 0 };
        let place = if topic == 0 { Value::Null } else { self.place() };
        let (ready, seq) = (self.stage == Stage::Ready, self.draft_seq + 1);
        let Some(dialog) = self.thread_mut(chat, topic) else {
            return;
        };
        let d = &mut dialog.draft;
        if !d.dirty || d.protected || !ready {
            return;
        }
        if d.current.text.chars().count() > 4096 {
            self.error = Some("Черновик длиннее 4096 символов. Сократите сообщение".into());
            return;
        }
        let value = if d.current.text.is_empty() && d.current.reply.is_none() {
            Value::Null
        } else {
            json!({"@type":"draftMessage","reply_to":d.current.target(),
                "content":{"@type":"draftMessageContentText",
                "text":{"@type":"formattedText","text":d.current.text,"entities":d.current.entities()}}})
        };
        d.pending = Some(seq);
        d.dirty = false;
        self.draft_seq = seq;
        self.requests.push(
            json!({"@type":"setChatDraftMessage","chat_id":chat,"topic_id":place,"draft_message":value,
            "@extra":{"kind":"draft","chat":chat,"topic":topic,"seq":self.draft_seq}}),
        );
    }

    pub fn unsaved_drafts(&self) -> bool {
        self.dialogs
            .values()
            .any(|d| d.draft.dirty || d.draft.pending.is_some())
    }

    pub(super) fn draft_result(&mut self, extra: &Value, failed: bool) {
        let Some(dialog) = self.thread_mut(number(&extra["chat"]), number(&extra["topic"])) else {
            return;
        };
        let d = &mut dialog.draft;
        if d.pending.as_ref().is_some_and(|seq| extra["seq"] == *seq) {
            d.pending = None;
            if failed {
                d.dirty = true;
                self.error = Some("Не удалось сохранить черновик в Telegram".into());
            }
        }
    }

    pub(super) fn prepare_text(&mut self, input: &str) -> (Value, bool, u64) {
        let chat = self.history.chat;
        let topic = self.history.topic;
        let Some(dialog) = self.thread_mut(chat, topic) else {
            return (Value::Null, false, 0);
        };
        if dialog.protected_draft() {
            return (Value::Null, false, 0);
        }
        let draft = Draft {
            text: input.to_owned(),
            custom: if dialog.draft().text == input { dialog.draft().custom.clone() } else { vec![] },
            reply: dialog.draft().reply,
        };
        dialog.draft = DraftState::default();
        self.draft_seq += 1;
        let reply = draft.target();
        self.sending.insert(self.draft_seq, (chat, draft));
        self.sending_topics.insert(self.draft_seq, topic);
        (reply, true, self.draft_seq)
    }

    pub(super) fn sent_text(&mut self, extra: &Value, failed: bool) {
        let topic = extra["seq"].as_u64().and_then(|seq| self.sending_topics.remove(&seq)).unwrap_or(0);
        let Some((chat, draft)) = extra["seq"]
            .as_u64()
            .and_then(|seq| self.sending.remove(&seq))
        else {
            return;
        };
        if failed
            && let Some(dialog) = self.thread_mut(chat, topic)
            && !dialog.protected_draft()
            && dialog.draft() == &Draft::default()
        {
            dialog.draft.current = draft;
            dialog.draft.dirty = true;
            self.save_draft(chat);
        }
    }
}

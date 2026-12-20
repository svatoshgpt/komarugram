use super::{number, text};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const MAX_HISTORY: usize = 1000;

#[derive(Clone)]
pub struct Row {
    pub id: i64,
    pub user: Option<i64>,
    pub sender_chat: Option<i64>,
    pub outgoing: bool,
    pub body: String,
    pub timestamp: i64,
    pub status: &'static str,
}

fn body(content: &Value) -> String {
    let label = match text(&content["@type"]) {
        "messageText" => return text(&content["text"]["text"]).to_owned(),
        "messagePhoto" => "Фото",
        "messageVideo" => "Видео",
        "messageVideoNote" => "Видеосообщение",
        "messageVoiceNote" => "Голосовое сообщение",
        "messageSticker" => "Стикер",
        "messageAnimation" => "GIF",
        "messageDocument" => "Файл",
        "messageAudio" => "Аудио",
        "messageCall" => "Звонок",
        "messagePoll" => "Опрос",
        "messageLocation" => "Геопозиция",
        "messageContact" => "Контакт",
        "messageExpiredPhoto" | "messageExpiredVideo" => "Срок действия истёк",
        "" => return String::new(),
        _ => "Сообщение",
    };
    let caption = text(&content["caption"]["text"]);
    if caption.is_empty() {
        format!("[{label}]")
    } else {
        format!("[{label}] {caption}")
    }
}

pub(super) fn preview(content: &Value) -> String {
    body(content)
        .chars()
        .take(110)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Row {
    fn new(message: &Value) -> Self {
        Self {
            id: number(&message["id"]),
            user: message["sender_id"]["user_id"].as_i64(),
            sender_chat: message["sender_id"]["chat_id"].as_i64(),
            outgoing: message["is_outgoing"] == true,
            body: body(&message["content"]),
            timestamp: number(&message["date"]),
            status: match text(&message["sending_state"]["@type"]) {
                "messageSendingStatePending" => "Отправка…",
                "messageSendingStateFailed" => "Ошибка отправки",
                _ => "",
            },
        }
    }
}

#[derive(Default)]
pub struct History {
    pub chat: i64,
    pub rows: BTreeMap<i64, Arc<Row>>,
    pub loading: bool,
    pub end: bool,
    pub has_newer: bool,
    newer: bool,
    pub(super) generation: u64,
    pending_changes: HashMap<i64, Option<String>>,
    anchor: i64,
}

impl History {
    pub(super) fn new(chat: i64, generation: u64) -> Self {
        Self {
            chat,
            generation,
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub fn full(&self) -> bool {
        self.rows.len() >= MAX_HISTORY
    }

    pub(super) fn load(&mut self, newer: bool) -> Option<Value> {
        if self.chat == 0 || self.loading || (if newer { !self.has_newer } else { self.end }) {
            return None;
        }
        self.newer = newer;
        self.loading = true;
        self.anchor = (if newer {
            self.rows.last_key_value()
        } else {
            self.rows.first_key_value()
        })
        .map(|(&id, _)| id)
        .unwrap_or_default();
        Some(
            json!({"@type":"getChatHistory","chat_id":self.chat,"from_message_id":self.anchor,
            "offset":if newer && self.anchor!=0 {-49}else{0},"limit":50,"only_local":false,
            "@extra":{"kind":"history","generation":self.generation}}),
        )
    }

    pub(super) fn finish(&mut self, event: &Value) -> bool {
        self.loading = false;
        let changes = std::mem::take(&mut self.pending_changes);
        let Some(messages) = event["messages"].as_array() else {
            return false;
        };
        let mut advanced = false;
        for message in messages {
            if message["chat_id"] != self.chat {
                continue;
            }
            let mut row = Row::new(message);
            if let Some(change) = changes.get(&row.id) {
                let Some(content) = change else { continue };
                row.body = content.clone();
            }
            if self.anchor != 0
                && (if self.newer {
                    row.id <= self.anchor
                } else {
                    row.id >= self.anchor
                })
            {
                continue;
            }
            advanced = true;
            self.rows.entry(row.id).or_insert_with(|| Arc::new(row));
        }
        while self.rows.len() > MAX_HISTORY {
            if self.newer {
                self.rows.pop_first();
                self.end = false;
            } else {
                self.rows.pop_last();
                self.has_newer = true;
            }
        }
        if self.newer {
            self.has_newer = advanced && self.anchor != 0;
            return false;
        }
        self.end = !advanced;
        advanced && self.anchor == 0 && self.rows.len() < 20
    }

    pub(super) fn insert(&mut self, message: &Value) {
        let row = Row::new(message);
        if self.has_newer
            && self
                .rows
                .last_key_value()
                .is_some_and(|(&id, _)| row.id > id)
        {
            return;
        }
        self.rows.insert(row.id, Arc::new(row));
        if self.rows.len() > MAX_HISTORY {
            self.rows.pop_first();
            self.end = false;
        }
    }

    pub(super) fn remove(&mut self, id: i64) {
        self.rows.remove(&id);
        if self.loading {
            self.pending_changes.insert(id, None);
        }
    }

    pub(super) fn edit(&mut self, id: i64, content: &Value) {
        let updated = body(content);
        if let Some(row) = self.rows.get_mut(&id) {
            Arc::make_mut(row).body = updated;
        } else if self.loading {
            self.pending_changes.insert(id, Some(updated));
        }
    }
}

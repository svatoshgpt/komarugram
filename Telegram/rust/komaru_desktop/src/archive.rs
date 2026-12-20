use serde::Deserialize;
use serde::de::IgnoredAny;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

pub struct Archive {
    pub conversations: Vec<Conversation>,
}

pub struct Conversation {
    pub title: String,
    pub messages: Vec<Message>,
}

pub struct Message {
    pub sender: Option<String>,
    pub date: Option<String>,
    pub text: String,
    pub attachment: Option<String>,
    pub action: Option<String>,
}

#[derive(Deserialize)]
struct Export {
    chats: Option<ExportDialogs>,
    left_chats: Option<ExportDialogs>,
    name: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    messages: Option<Vec<ExportMessage>>,
}

#[derive(Deserialize)]
struct ExportDialogs {
    list: Vec<ExportDialog>,
}

#[derive(Deserialize)]
struct ExportDialog {
    name: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    messages: Vec<ExportMessage>,
}

#[derive(Deserialize)]
struct ExportMessage {
    from: Option<String>,
    actor: Option<String>,
    date: Option<String>,
    text: Option<ExportText>,
    action: Option<String>,
    media_type: Option<String>,
    photo: Option<IgnoredAny>,
    file: Option<IgnoredAny>,
    rich_message: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ExportText {
    Plain(String),
    Parts(Vec<TextPart>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TextPart {
    Plain(String),
    Entity { text: String },
}

impl From<ExportDialog> for Conversation {
    fn from(dialog: ExportDialog) -> Self {
        let title = dialog
            .name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                match dialog.kind.as_deref() {
                    Some("saved_messages") => "Избранное",
                    Some("replies") => "Ответы",
                    Some("verification_codes") => "Коды подтверждения",
                    _ => "Чат без названия",
                }
                .to_owned()
            });
        Self {
            title,
            messages: dialog.messages.into_iter().map(Message::from).collect(),
        }
    }
}

impl From<ExportMessage> for Message {
    fn from(message: ExportMessage) -> Self {
        let text = match message.text {
            Some(ExportText::Plain(text)) => text,
            Some(ExportText::Parts(parts)) => parts
                .into_iter()
                .map(|part| match part {
                    TextPart::Plain(text) | TextPart::Entity { text } => text,
                })
                .collect(),
            None => String::new(),
        };
        let attachment = match message.media_type.as_deref() {
            Some("animation") => Some("GIF"),
            Some("video_file") => Some("Видео"),
            Some("video_message") => Some("Видеосообщение"),
            Some("voice_message") => Some("Голосовое сообщение"),
            Some("audio_file") => Some("Аудио"),
            Some("sticker") => Some("Стикер"),
            _ if message.photo.is_some() => Some("Фото"),
            _ if message.file.is_some() || message.media_type.is_some() => Some("Файл"),
            _ if message.rich_message.is_some() => Some("Форматированное сообщение"),
            _ => None,
        };
        Self {
            sender: message.from.or(message.actor),
            date: message.date,
            text,
            attachment: attachment.map(str::to_owned),
            action: message.action.map(|action| action.replace('_', " ")),
        }
    }
}

pub fn open(path: &Path) -> io::Result<Archive> {
    let path = if path.is_dir() {
        path.join("result.json")
    } else {
        path.to_owned()
    };
    read_export(BufReader::new(File::open(path)?))
}

fn read_export(reader: impl Read) -> io::Result<Archive> {
    let export: Export = serde_json::from_reader(reader)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let conversations = if let Some(messages) = export.messages {
        vec![ExportDialog {
            name: export.name,
            kind: export.kind,
            messages,
        }
        .into()]
    } else if export.chats.is_some() || export.left_chats.is_some() {
        export
            .chats
            .into_iter()
            .chain(export.left_chats)
            .flat_map(|dialogs| dialogs.list)
            .map(Conversation::from)
            .collect()
    } else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "В JSON нет истории чатов Telegram",
        ));
    };
    Ok(Archive { conversations })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_single_chat_and_combines_formatted_text() {
        let json = r#"{
          "type": "saved_messages",
          "id": 123,
          "messages": [
            {"id": 1, "type": "message", "date": "2026-12-20T19:00:00",
             "text": ["Привет, ", {"type": "bold", "text": "мир"}, "!"]},
            {"id": 2, "type": "message", "text": "", "media_type": "animation",
             "file": "video_files/example.mp4"}
          ]
        }"#;
        let archive = read_export(json.as_bytes()).unwrap();
        let chat = &archive.conversations[0];
        assert_eq!(chat.title, "Избранное");
        assert_eq!(chat.messages[0].text, "Привет, мир!");
        assert_eq!(chat.messages[1].attachment.as_deref(), Some("GIF"));
    }

    #[test]
    fn keeps_current_and_left_chats_in_order() {
        let json = r#"{
          "personal_information": {"user_id": 123},
          "chats": {"list": [{"name": "Чат", "messages": [
            {"id": 1, "actor": "Анна", "action": "join_group_by_link", "text": ""}
          ]}]},
          "left_chats": {"list": [{"name": null, "messages": []}]}
        }"#;
        let archive = read_export(json.as_bytes()).unwrap();
        assert_eq!(archive.conversations.len(), 2);
        assert_eq!(archive.conversations[0].title, "Чат");
        let event = &archive.conversations[0].messages[0];
        assert_eq!(event.sender.as_deref(), Some("Анна"));
        assert_eq!(event.action.as_deref(), Some("join group by link"));
        assert_eq!(archive.conversations[1].title, "Чат без названия");
    }

    #[test]
    fn distinguishes_empty_history_from_unrelated_json() {
        let empty = read_export(r#"{"chats":{"list":[]}}"#.as_bytes()).unwrap();
        assert!(empty.conversations.is_empty());
        assert!(read_export(r#"{"other":[]}"#.as_bytes()).is_err());
    }
}

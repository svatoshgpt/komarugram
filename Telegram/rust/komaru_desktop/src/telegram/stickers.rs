//! Stickers, reactions and files that are sent.

use super::*;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct StickerSet {
    pub id: i64,
    pub title: String,
    pub stickers: Vec<Media>,
    pub cover: Option<Media>,
    pub custom_ids: Vec<i64>,
    count: i64,
    asked: bool,
}

#[derive(Default)]
pub struct Stickers {
    pub sets: Vec<StickerSet>,
    pub custom: Vec<StickerSet>,
    pub matches: Vec<Media>,
    pub keywords: Vec<String>,
    query: String,
    pub recent: Vec<Media>,
    pub favorite: Vec<Media>,
    pub loaded: bool,
    /// Grows with every change.
    pub revision: u64,
}

fn list(value: &Value) -> Vec<Media> {
    value["stickers"].as_array().into_iter().flatten().filter_map(Media::parse).collect()
}

fn long(value: &Value) -> i64 {
    value.as_i64().or_else(|| value.as_str()?.parse().ok()).unwrap_or(0)
}

impl Stickers {
    pub fn current_query(&self) -> &str {
        &self.query
    }

    pub fn keywords_for(&self, query: &str) -> &[String] {
        if query == self.query { &self.keywords } else { &[] }
    }
}

impl StickerSet {
    /// How many places it needs, also before it is loaded.
    pub fn len(&self) -> usize {
        if self.stickers.is_empty() { usize::try_from(self.count).unwrap_or(0).min(200) } else { self.stickers.len() }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a file is sent as, by its name.
fn content(path: &Path, caption: &str) -> Value {
    attachment(path, None, caption, false)
}

/// A video without its size goes as a file, the server looks what it is.
fn attachment(path: &Path, video: Option<[i64; 3]>, caption: &str, document: bool) -> Value {
    let extension = path.extension().and_then(|part| part.to_str()).unwrap_or("").to_lowercase();
    let file = json!({"@type":"inputFileLocal","path":path.to_string_lossy()});
    let caption = json!({"@type":"formattedText","text":caption,"entities":[]});
    if let Some([width, height, duration]) = video.filter(|_| !document) {
        return json!({"@type":"inputMessageVideo",
            "video":{"@type":"inputVideo","video":file,"added_sticker_file_ids":[],"width":width,"height":height,
                "duration":duration,"supports_streaming":true},"caption":caption});
    }
    match if document { "" } else { extension.as_str() } {
        "jpg" | "jpeg" | "png" | "webp" => json!({"@type":"inputMessagePhoto",
            "photo":{"@type":"inputPhoto","photo":file,"added_sticker_file_ids":[],"width":0,"height":0},
            "caption":caption}),
        _ => json!({"@type":"inputMessageDocument",
            "document":{"@type":"inputDocument","document":file,"disable_content_type_detection":document},
            "caption":caption}),
    }
}

impl Session {
    pub fn load_stickers(&mut self) {
        if self.stage != Stage::Ready {
            return;
        }
        self.stickers.loaded = true;
        for (part, request) in [
            ("sets", json!({"@type":"getInstalledStickerSets","sticker_type":{"@type":"stickerTypeRegular"}})),
            ("custom", json!({"@type":"getInstalledStickerSets","sticker_type":{"@type":"stickerTypeCustomEmoji"}})),
            ("recent", json!({"@type":"getRecentStickers","is_attached":false})),
            ("favorite", json!({"@type":"getFavoriteStickers"})),
        ] {
            let mut request = request;
            request["@extra"] = json!({"kind":"stickers","part":part});
            self.requests.push(request);
        }
    }

    pub fn load_sticker_set(&mut self, id: i64) {
        if let Some(set) = self.stickers.sets.iter_mut().chain(&mut self.stickers.custom).find(|set| set.id == id && !set.asked) {
            set.asked = true;
            self.requests.push(json!({"@type":"getStickerSet","set_id":id.to_string(),
                "@extra":{"kind":"stickers","part":"set","set":id}}));
        }
    }

    pub fn search_stickers(&mut self, query: &str) {
        if query == self.stickers.query {
            return;
        }
        self.stickers.query = query.into();
        self.stickers.keywords.clear();
        self.stickers.matches.clear();
        self.stickers.revision += 1;
        if query.is_empty() || self.stage != Stage::Ready {
            return;
        }
        self.requests.push(json!({"@type":"searchEmojis","text":query,"input_language_codes":["ru","en"],
            "@extra":{"kind":"stickers","part":"keywords","query":query}}));
        self.requests.push(json!({"@type":"getStickers","sticker_type":{"@type":"stickerTypeRegular"},
            "query":query,"limit":100,"chat_id":self.history.chat,
            "@extra":{"kind":"stickers","part":"matches","query":query}}));
    }

    pub(super) fn stickers_reply(&mut self, event: &Value) {
        if event["@type"] == "error" {
            return;
        }
        let extra = &event["@extra"];
        if extra["query"].as_str().is_some_and(|q| q != self.stickers.query) {
            return;
        }
        if extra["part"] == "set" && self.stickers.custom.iter().any(|set| set.id == number(&extra["set"])) {
            self.custom_reply(event);
        }
        let known = &mut self.stickers;
        known.revision += 1;
        match text(&event["@extra"]["part"]) {
            "keywords" => known.keywords = event["emojis"].as_array().into_iter().flatten()
                .filter_map(|v| v.as_str().map(str::to_owned)).collect(),
            "matches" => known.matches = list(event),
            "sets" | "custom" => {
                let sets = if extra["part"] == "custom" { &mut known.custom } else { &mut known.sets };
                let old = std::mem::take(sets);
                *sets = event["sets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|set| {
                        let id = long(&set["id"]);
                        let same = old.iter().find(|old| old.id == id && old.count == number(&set["size"]));
                        same.cloned().unwrap_or_else(|| StickerSet {
                            id,
                            cover: set["covers"].as_array().into_iter().flatten().find_map(Media::parse),
                            title: text(&set["title"]).to_owned(),
                            count: number(&set["size"]),
                            ..Default::default()
                        })
                    })
                    .collect();
            }
            "recent" => known.recent = list(event),
            "favorite" => known.favorite = list(event),
            "set" => {
                let id = number(&event["@extra"]["set"]);
                if let Some(set) = known.sets.iter_mut().chain(&mut known.custom).find(|set| set.id == id) {
                    (set.stickers, set.custom_ids) = event["stickers"].as_array().into_iter().flatten()
                        .filter_map(|item| Some((Media::parse(item)?, long(&item["full_type"]["custom_emoji_id"]))))
                        .unzip();
                    set.count = set.stickers.len() as i64;
                }
            }
            _ => {}
        }
    }

    /// Sends something that is not a text, with the current answer.
    pub(super) fn send_content(&mut self, content: Value) {
        self.send_group(vec![content]);
    }

    fn send_group(&mut self, mut items: Vec<Value>) {
        if self.history.chat == 0 || self.stage != Stage::Ready || !self.can_write() {
            return;
        }
        if self.history.has_newer {
            self.latest();
        }
        let reply = self.draft().map(|draft| draft.target());
        if let Some(mut draft) = self.draft().cloned()
            && draft.reply.take().is_some()
        {
            self.change_draft(draft);
            self.save_draft(self.history.chat);
        }
        let mut request = json!({"chat_id":self.history.chat,"topic_id":self.place(),"reply_to":reply,
            "@extra":{"kind":"send","generation":self.history.generation}});
        if items.len() == 1 {
            request["@type"] = json!("sendMessage");
            request["input_message_content"] = items.pop().unwrap();
        } else {
            request["@type"] = json!("sendMessageAlbum");
            request["input_message_contents"] = Value::Array(items);
        }
        self.requests.push(request);
        self.error = None;
    }

    /// Whether voice messages are allowed for everybody here.
    pub fn can_send_voice(&self) -> bool {
        let chat = self.history.chat;
        self.can_write() && self.dialogs.get(&chat).is_some_and(|d| {
            d.private || self.group(chat).is_some_and(|group| group.admin)
                || d.permissions["can_send_voice_notes"] != false
        })
    }

    pub fn send_voice(&mut self, path: &Path, duration: i64, waveform: &str) {
        self.send_content(json!({"@type":"inputMessageVoiceNote","voice_note":{"@type":"inputVoiceNote",
            "voice_note":{"@type":"inputFileLocal","path":path},"duration":duration,"waveform":waveform}}));
    }

    pub fn send_sticker(&mut self, sticker: &Media) {
        self.send_content(json!({"@type":"inputMessageSticker",
            "sticker":{"@type":"inputSticker","sticker":{"@type":"inputFileId","id":sticker.id},
                "width":sticker.width,"height":sticker.height},
            "emoji":sticker.title}));
    }

    pub fn file_content(path: &Path, caption: &str) -> Value {
        content(path, caption)
    }

    /// The text goes with the first one.
    pub fn send_files(&mut self, files: &[(PathBuf, Option<[i64; 3]>)], caption: &str, document: bool) {
        if files.is_empty() || files.len() > 10 { return; }
        let mut group = Vec::new();
        let mut documents = false;
        for (i, (file, video)) in files.iter().enumerate() {
            let item = attachment(file, *video, if i == 0 { caption } else { "" }, document);
            let is_doc = item["@type"] == "inputMessageDocument";
            if !group.is_empty() && documents != is_doc {
                self.send_group(std::mem::take(&mut group));
            }
            group.push(item);
            documents = is_doc;
        }
        self.send_group(group);
    }

    pub fn react(&mut self, message: i64, item: &Reaction) {
        let chat = self.history.chat;
        if self.stage != Stage::Ready || chat == 0 || message <= 0 {
            return;
        }
        let Some(row) = self.history.rows.get(&message) else { return };
        if item.paid { return; }
        let chosen = row.interaction.reactions.iter().any(|r| r.chosen && r.same(item));
        let reaction = match item.custom {
            Some(id) => json!({"@type":"reactionTypeCustomEmoji","custom_emoji_id":id.to_string()}),
            None => json!({"@type":"reactionTypeEmoji","emoji":item.emoji}),
        };
        self.requests.push(if !chosen {
            json!({"@type":"addMessageReaction","chat_id":chat,"message_id":message,
                "reaction_type":reaction,"is_big":false,"update_recent_reactions":true})
        } else {
            json!({"@type":"removeMessageReaction","chat_id":chat,"message_id":message,"reaction_type":reaction})
        });
    }

    pub fn mute_chat(&mut self, chat: i64, muted: bool) {
        let Some(dialog) = self.dialogs.get_mut(&chat) else {
            return;
        };
        dialog.muted = muted;
        self.requests.push(json!({"@type":"setChatNotificationSettings","chat_id":chat,
            "notification_settings":{"@type":"chatNotificationSettings",
                "use_default_mute_for":!muted,"mute_for":if muted { i32::MAX } else { 0 },
                "use_default_sound":true,"use_default_show_preview":true,
                "use_default_mute_stories":true,"use_default_story_sound":true,
                "use_default_show_story_poster":true,
                "use_default_disable_pinned_message_notifications":true,
                "use_default_disable_mention_notifications":true}}));
    }
}

#[test]
fn sticker_sets_are_loaded_once() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.load_stickers();
    let requests = s.take_requests();
    s.apply(&json!({"@type":"stickerSets","@extra":requests[0]["@extra"],
        "sets":[{"id":"9007199254740993","title":"Коты","size":2}]}));
    let id = 9_007_199_254_740_993;
    assert_eq!((s.stickers.sets[0].id, s.stickers.sets[0].len()), (id, 2));
    s.load_sticker_set(id);
    s.load_sticker_set(id);
    let requests = s.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["set_id"], "9007199254740993");
    s.apply(&json!({"@type":"stickerSet","@extra":requests[0]["@extra"],"stickers":[
        {"@type":"sticker","width":512,"height":512,"emoji":"🐱","format":{"@type":"stickerFormatWebp"},
            "sticker":{"id":7,"size":1000}}]}));
    let sticker = &s.stickers.sets[0].stickers[0];
    assert_eq!((sticker.id, sticker.thumb, sticker.title.as_str()), (7, Some(7), "🐱"));
    assert_eq!(content(Path::new("a.PNG"), "б")["@type"], "inputMessagePhoto");
    assert_eq!(content(Path::new("a.zip"), "б")["caption"]["text"], "б");
}

#[test]
fn custom_sets_and_late_search_results() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.load_stickers();
    let sets = s.take_requests().into_iter().find(|r| r["sticker_type"]["@type"] == "stickerTypeCustomEmoji").unwrap();
    s.apply(&json!({"@type":"stickerSets","@extra":sets["@extra"],"sets":[{"id":"7","size":1}]}));
    s.load_sticker_set(7);
    let request = s.take_requests().pop().unwrap();
    s.apply(&json!({"@type":"stickerSet","@extra":request["@extra"],"stickers":[{"@type":"sticker",
        "emoji":"🐱","format":{"@type":"stickerFormatWebp"},"sticker":{"id":7,"size":1000},
        "full_type":{"custom_emoji_id":"9007199254740993"}}]}));
    assert_eq!(s.stickers.custom[0].custom_ids, [9007199254740993]);
    assert!(s.stickers.sets.is_empty());
    s.search_stickers("cat");
    let old = s.take_requests();
    s.search_stickers("dog");
    s.apply(&json!({"@type":"emojis","@extra":old[0]["@extra"],"emojis":["🐱"]}));
    assert!(s.stickers.keywords.is_empty());
}

#[test]
fn sending_files_groups_compatible_items_and_preserves_caption() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 42;
    let paths = [("photo.png", None), ("film.mp4", Some([640, 360, 9])), ("notes.txt", None)]
        .map(|(name, video)| (PathBuf::from(name), video));
    s.send_files(&paths, "Caption", false);
    let r = s.take_requests();
    assert_eq!(r.len(),2);
    assert_eq!(r[0]["@type"],"sendMessageAlbum");
    let album = &r[0]["input_message_contents"];
    assert_eq!(album[0]["@type"],"inputMessagePhoto");
    assert_eq!(album[1]["@type"],"inputMessageVideo");
    assert_eq!((&album[1]["video"]["width"], &album[1]["video"]["duration"]), (&json!(640), &json!(9)));
    s.send_files(&[(PathBuf::from("strange.mp4"), None)], "", false);
    assert_eq!(s.take_requests()[0]["input_message_content"]["@type"], "inputMessageDocument");
    assert_eq!(album[0]["caption"]["text"],"Caption");
    assert_eq!(album[1]["caption"]["text"],"");
    assert_eq!(r[1]["input_message_content"]["@type"],"inputMessageDocument");
    s.send_files(&paths[..1], "Document", true);
    let r = s.take_requests();
    let doc = &r[0]["input_message_content"];
    assert_eq!(doc["@type"],"inputMessageDocument");
    assert_eq!(doc["document"]["disable_content_type_detection"],true);
    assert_eq!(doc["document"]["document"]["path"],"photo.png");
    assert_eq!(doc["caption"]["text"],"Document");
}

#[test]
fn a_voice_message_has_its_length_and_waveform() {
    let mut s = Session { stage: Stage::Ready, my_id: 1, ..Default::default() };
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":-5,"title":"Test","type":{"supergroup_id":5},
        "permissions":{"can_send_basic_messages":true,"can_send_voice_notes":false}}}));
    s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":5,"status":{"@type":"chatMemberStatusMember"}}}));
    s.select(-5);
    s.take_requests();
    assert!(!s.can_send_voice());
    s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":5,"status":{"@type":"chatMemberStatusCreator"}}}));
    assert!(s.can_send_voice());
    s.send_voice(Path::new("a.ogg"), 3, "AAAA");
    let request = s.take_requests().pop().unwrap();
    let note = &request["input_message_content"]["voice_note"];
    assert_eq!((request["@type"].as_str(), note["@type"].as_str()), (Some("sendMessage"), Some("inputVoiceNote")));
    assert_eq!((note["duration"].as_i64(), note["waveform"].as_str()), (Some(3), Some("AAAA")));
    assert_eq!(note["voice_note"]["path"], "a.ogg");
}

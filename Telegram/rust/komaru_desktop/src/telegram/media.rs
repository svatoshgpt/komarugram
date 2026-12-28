use super::{Session, Stage, number, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Photo,
    Animation,
    Video,
    Audio,
    Document,
    Sticker,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    pub id: i64,
    pub kind: Kind,
    pub spoiler: bool,
    pub thumb: Option<i64>,
    /// A picture that is good enough for a message.
    pub view: Option<i64>,
    pub mini: Option<std::sync::Arc<str>>,
    pub duration: i64,
    pub width: i64,
    pub height: i64,
    pub bytes: i64,
    pub title: String,
    /// A video in a circle or a voice message.
    pub note: bool,
    /// It is destroyed after it was opened.
    pub secret: bool,
    /// A sticker that moves.
    pub lottie: bool,
    /// It is a small video, not lines.
    pub webm: bool,
    /// Loudness of a voice message, as it was received.
    pub wave: Option<std::sync::Arc<str>>,
}

fn file_id(file: &Value) -> Option<i64> {
    file["id"]
        .as_i64()
        .filter(|id| (1..=i32::MAX as i64).contains(id))
}

fn small(file: &Value) -> Option<i64> {
    (number(&file["size"]).max(number(&file["expected_size"])) <= 512 * 1024)
        .then(|| file_id(file))
        .flatten()
}

impl Media {
    /// The video of a userpic, a chosen emoji has only its picture.
    pub(super) fn of_photo(photo: &Value) -> Option<Self> {
        let full = &photo["animation"];
        let own = if full.is_object() { full } else { &photo["small_animation"] };
        let side = number(&own["length"]);
        let mut media = Self::parse(&json!({"@type":"animation","animation":own["file"]}))?;
        (media.width, media.height) = (side, side);
        photo["sticker"].is_null().then_some(media)
    }

    pub(super) fn parse(content: &Value) -> Option<Self> {
        let secret = content["is_secret"] == true;
        if secret && !matches!(text(&content["@type"]), "messagePhoto" | "messageVideo") {
            return None;
        }
        let (kind, object, key) = match text(&content["@type"]) {
            "messageAnimation" => (Kind::Animation, &content["animation"], "animation"),
            "animation" => (Kind::Animation, content, "animation"),
            "messageVideo" => (Kind::Video, &content["video"], "video"),
            "messageVideoNote" => (Kind::Video, &content["video_note"], "video"),
            "messageAudio" => (Kind::Audio, &content["audio"], "audio"),
            "audio" => (Kind::Audio, content, "audio"),
            "messageVoiceNote" => (Kind::Audio, &content["voice_note"], "voice"),
            "messageSticker" => (Kind::Sticker, &content["sticker"], "sticker"),
            "sticker" => (Kind::Sticker, content, "sticker"),
            "messageDocument" => (Kind::Document, &content["document"], "document"),
            "messagePhoto" => {
                let sizes = content["photo"]["sizes"].as_array()?;
                let largest = sizes
                    .iter()
                    .filter(|s| file_id(&s["photo"]).is_some())
                    .max_by_key(|s| number(&s["width"]).max(number(&s["height"])))?;
                (Kind::Photo, largest, "photo")
            }
            _ => return None,
        };
        let file = &object[key];
        let id = file_id(file)?;
        let thumb = if kind == Kind::Photo {
            content["photo"]["sizes"]
                .as_array()?
                .iter()
                .filter(|s| {
                    number(&s["width"]).max(number(&s["height"])) <= 800
                        && small(&s["photo"]).is_some_and(|t| t != id)
                })
                .max_by_key(|s| number(&s["width"]).max(number(&s["height"])))
                .and_then(|s| small(&s["photo"]))
                // The only size, there is nothing smaller.
                .or_else(|| (number(&object["width"]).max(number(&object["height"])) <= 1280).then(|| small(file)).flatten())
        } else if kind == Kind::Sticker && object["format"]["@type"] == "stickerFormatWebp" {
            // It is small enough to be shown itself.
            small(file)
        } else {
            let t = if kind == Kind::Audio {
                &object["album_cover_thumbnail"]
            } else {
                &object["thumbnail"]
            };
            match text(&t["format"]["@type"]) {
                "thumbnailFormatJpeg" | "thumbnailFormatPng" | "thumbnailFormatWebp" => {
                    small(&t["file"]).filter(|t| *t != id)
                }
                _ => None,
            }
        };
        // The best of the usual sizes, a video can have a cover.
        let sizes = if kind == Kind::Photo { &content["photo"]["sizes"] } else { &content["cover"]["sizes"] };
        let view = sizes
            .as_array()
            .into_iter()
            .flatten()
            .map(|size| (number(&size["width"]).max(number(&size["height"])), &size["photo"]))
            .filter(|(side, _)| *side <= 1280)
            .max_by_key(|(side, _)| *side)
            .and_then(|(_, file)| file_id(file));
        let title = [text(&object["performer"]), text(&object["title"])]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" — ");
        Some(Self {
            id,
            kind,
            secret,
            spoiler: (secret || content["has_spoiler"] == true) && matches!(kind, Kind::Photo | Kind::Video | Kind::Animation),
            thumb,
            view,
            mini: if kind == Kind::Photo {
                &content["photo"]["minithumbnail"]
            } else if kind == Kind::Audio {
                &object["album_cover_minithumbnail"]
            } else {
                &object["minithumbnail"]
            }["data"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 8192)
                .map(Into::into),
            duration: number(&object["duration"]),
            width: number(&object["width"]).max(number(&object["length"])),
            height: number(&object["height"]).max(number(&object["length"])),
            bytes: number(&file["size"]).max(number(&file["expected_size"])),
            note: matches!(text(&content["@type"]), "messageVideoNote" | "messageVoiceNote"),
            lottie: kind == Kind::Sticker && matches!(text(&object["format"]["@type"]), "stickerFormatTgs" | "stickerFormatWebm"),
            webm: object["format"]["@type"] == "stickerFormatWebm",
            wave: object["waveform"].as_str().filter(|wave| !wave.is_empty() && wave.len() <= 512).map(Into::into),
            title: if kind == Kind::Sticker {
                text(&object["emoji"]).to_owned()
            } else if title.is_empty() {
                text(&object["file_name"]).to_owned()
            } else {
                title
            },
        })
    }
}

#[derive(Default)]
pub struct Attachments {
    pub gifs: Vec<Media>,
    pub open: bool,
    pub loading: bool,
    pub failed: bool,
    pub previews: HashMap<i64, Option<PathBuf>>,
    downloads: HashMap<i64, u64>,
    pub active: Option<Media>,
    pub ready: Option<PathBuf>,
    serial: u64,
    playlist: u64,
    selection: u64,
    pub origin: Option<i64>,
    pub songs: Vec<(i64, Media)>,
    pub(super) song_chat: Option<i64>,
}

impl Attachments {
    pub(super) fn downloading(&self, id: i64) -> bool {
        self.downloads.contains_key(&id) || self.active.as_ref().is_some_and(|m| m.id == id)
    }

    pub fn playing(&self, file: i64, row: i64) -> bool {
        self.origin == Some(row) && self.active.as_ref().is_some_and(|m| m.id == file)
    }

    pub fn playing_animation(&self, file: i64, row: Option<i64>) -> bool {
        self.origin == row
            && self
                .active
                .as_ref()
                .is_some_and(|m| m.kind == Kind::Animation && m.id == file)
    }
}

fn path(event: &Value, id: i64) -> Option<PathBuf> {
    let local = &event["local"];
    if event["@type"] != "file" || event["id"] != id || local["is_downloading_completed"] != true {
        return None;
    }
    let path = PathBuf::from(text(&local["path"]));
    path.is_absolute().then_some(path)
}

pub(super) fn songs<'a>(rows: impl Iterator<Item = &'a super::Row>) -> Vec<(i64, Media)> {
    rows.filter_map(|row| {
        let song = row.media.as_ref().filter(|m| m.kind == Kind::Audio && !m.note)?;
        Some((row.id, song.clone()))
    }).collect()
}

impl Session {
    pub fn gifs(&mut self, open: bool) {
        let a = &mut self.attachments;
        a.open = open && self.stage == Stage::Ready && self.history.chat != 0;
        a.playlist += 1;
        a.loading = a.open;
        a.failed = false;
        a.gifs.clear();
        if a.open {
            self.requests.push(
                json!({"@type":"getSavedAnimations","@extra":{"kind":"gifs","token":a.playlist}}),
            );
        }
    }

    pub fn send_gif(&mut self, id: i64) {
        if !self.attachments.open || self.history.chat == 0 || self.stage != Stage::Ready {
            return;
        }
        let Some(gif) = self.attachments.gifs.iter().find(|g| g.id == id) else {
            return;
        };
        let animation = json!({"@type":"inputAnimation","animation":{"@type":"inputFileId","id":id},
            "added_sticker_file_ids":[],"width":gif.width,"height":gif.height,"duration":gif.duration});
        self.send_content(json!({"@type":"inputMessageAnimation","animation":animation}));
    }

    pub fn previews(&mut self, visible: &[i64]) {
        let a = &mut self.attachments;
        let wanted: HashSet<_> = visible.iter().copied().take(184).collect();
        a.previews.retain(|id, _| wanted.contains(id));
        a.downloads.retain(|id, _| {
            if wanted.contains(id) {
                return true;
            }
            if !a.active.as_ref().is_some_and(|m| m.id == *id)
                && !self.loading_photos.keys().any(|(_, f)| f == id)
            {
                self.requests.push(
                    json!({"@type":"cancelDownloadFile","file_id":id,"only_if_pending":false}),
                );
            }
            false
        });
        for &id in visible.iter().take(184) {
            if a.downloads.len() >= 8 {
                break;
            }
            if a.downloads.contains_key(&id) || a.previews.contains_key(&id) {
                continue;
            }
            a.serial += 1;
            a.downloads.insert(id, a.serial);
            self.requests.push(json!({"@type":"downloadFile","file_id":id,"priority":3,"offset":0,"limit":0,"synchronous":true,
                "@extra":{"kind":"preview","file":id,"token":a.serial}}));
        }
    }

    pub fn stop_hidden_animation(&mut self, visible: bool) -> bool {
        if visible
            || !self
                .attachments
                .active
                .as_ref()
                .is_some_and(|m| m.kind == Kind::Animation)
        {
            return false;
        }
        self.stop_media();
        true
    }

    pub fn stop_media(&mut self) {
        let a = &mut self.attachments;
        if let Some(old) = a.active.take()
            && a.ready.is_none()
            && !a.downloads.contains_key(&old.id)
            && !self.loading_photos.keys().any(|&(_, f)| f == old.id)
        {
            self.requests.push(
                json!({"@type":"cancelDownloadFile","file_id":old.id,"only_if_pending":false}),
            );
        }
        a.ready = None;
        a.selection += 1;
        a.origin = None;
        a.songs.clear();
        a.song_chat = None;
    }

    pub fn open_row(&mut self, id: i64) {
        if let Some(media) = self.history.rows.get(&id).and_then(|r| r.media.clone()) {
            let music = media.kind == Kind::Audio && !media.note;
            self.open_media(media);
            self.attachments.origin = Some(id);
            if music {
                self.attachments.songs = songs(self.history.rows.values().rev().map(AsRef::as_ref));
            }
        }
    }

    pub fn play_song(&mut self, index: usize) {
        let Some((id, media)) = self.attachments.songs.get(index).cloned() else { return };
        let chat = self.attachments.song_chat;
        let queue = std::mem::take(&mut self.attachments.songs);
        self.open_media(media);
        self.attachments.song_chat = chat;
        self.attachments.songs = queue;
        self.attachments.origin = Some(id);
    }

    pub fn open_media(&mut self, media: Media) {
        if self.stage != Stage::Ready || self.history.chat == 0 && !self.mine.open && self.profile.chat == 0 {
            return;
        }
        self.stop_media();
        self.error = None;
        let a = &mut self.attachments;
        self.requests.push(json!({"@type":"downloadFile","file_id":media.id,"priority":20,"offset":0,"limit":0,"synchronous":true,
            "@extra":{"kind":"media","file":media.id,"token":a.selection}}));
        a.active = Some(media);
    }

    /// Tells that a secret media was seen or a voice message was heard.
    fn content_opened(&mut self) {
        let a = &self.attachments;
        let (Some(media), Some(id)) = (&a.active, a.origin) else { return };
        let known = self.history.rows.get(&id).filter(|row| !row.outgoing && row.media.as_ref().is_some_and(|own| own.id == media.id));
        if known.is_some() && (media.secret || media.note) {
            self.requests.push(json!({"@type":"openMessageContent","chat_id":self.history.chat,"message_id":id}));
        }
    }

    pub(super) fn media_reply(&mut self, event: &Value) {
        let a = &mut self.attachments;
        let extra = &event["@extra"];
        let id = number(&extra["file"]);
        let token = &extra["token"];
        match text(&extra["kind"]) {
            "gifs" if a.open && *token == a.playlist => {
                a.loading = false;
                a.failed = event["@type"] != "animations";
                a.gifs = event["animations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Media::parse)
                    .collect();
            }
            "preview" if a.downloads.get(&id).is_some_and(|n| *token == *n) => {
                a.downloads.remove(&id);
                a.previews.insert(id, path(event, id));
            }
            "media" if *token == a.selection && a.active.as_ref().is_some_and(|m| m.id == id) => {
                a.ready = path(event, id);
                if a.ready.is_none() {
                    a.active = None;
                    a.origin = None;
                    self.error = Some("Не удалось загрузить файл".into());
                } else {
                    self.content_opened();
                }
            }
            _ => {}
        }
    }
}

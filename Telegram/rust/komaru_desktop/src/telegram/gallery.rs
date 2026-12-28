//! Photos and videos of a chat one after another, by `media_view_overlay_widget.cpp`.

use super::*;
use std::collections::BTreeMap;

/// How many are asked for at once.
const PAGE: i64 = 40;

#[derive(Default)]
pub struct Gallery {
    chat: i64,
    /// Nothing for photos and videos together.
    filter: Option<&'static str>,
    pub stories: bool,
    seq: u64,
    /// There are no others between them.
    rows: BTreeMap<i64, Arc<Row>>,
    /// Older and newer ones: whether they are asked for and whether there are no more.
    loading: [bool; 2],
    end: [bool; 2],
    total: i64,
    /// A message and its number from the last one.
    place: Option<(i64, i64)>,
    /// Where to go when others are loaded.
    waiting: Option<bool>,
}

fn suits(row: &Row) -> bool {
    row.id > 0
        && row.media.as_ref().is_some_and(|media| {
            !media.secret && (media.kind == Kind::Photo || media.kind == Kind::Video && !media.note)
        })
}

impl Gallery {
    fn beside(&self, id: i64, newer: bool) -> Option<i64> {
        if newer {
            self.rows.range(id + 1..).next().map(|(id, _)| *id)
        } else {
            self.rows.range(..id).next_back().map(|(id, _)| *id)
        }
    }
}

impl Session {
    /// The message that is shown over the window.
    pub fn gallery_row(&self) -> Option<&Arc<Row>> {
        let id = self.attachments.origin?;
        if let Some(row) = self.gallery.rows.get(&id).filter(|_| self.gallery.stories || self.gallery.filter.is_some()) {
            return Some(row);
        }
        self.history.rows.get(&id).or_else(|| self.gallery.rows.get(&id))
    }

    /// Opens a media of a message and gets ready to go to others.
    pub fn open_gallery(&mut self, id: i64) {
        self.open_row(id);
        self.gallery = Gallery { seq: self.gallery.seq + 1, ..Default::default() };
        if !self.history.rows.get(&id).is_some_and(|row| suits(row)) {
            return;
        }
        let rows = self.history.rows.iter().filter(|(_, row)| suits(row));
        self.gallery = Gallery {
            chat: self.history.chat,
            seq: self.gallery.seq + 1,
            rows: rows.map(|(id, row)| (*id, row.clone())).collect(),
            end: [self.history.end, !self.history.has_newer],
            ..Default::default()
        };
        self.find_place(id);
    }

    /// Opens a media of messages that were found in a chat from the last one.
    pub fn open_found(&mut self, rows: &[Arc<Row>], chat: i64, filter: &'static str, end: bool, id: i64) {
        let Some(row) = rows.iter().find(|row| row.id == id) else { return };
        let Some(media) = row.media.clone() else { return };
        let music = media.kind == Kind::Audio && !media.note;
        self.open_media(media);
        self.attachments.origin = Some(id);
        if music {
            self.attachments.song_chat = Some(chat);
            self.attachments.songs = super::media::songs(rows.iter().map(AsRef::as_ref));
        }
        let seq = self.gallery.seq + 1;
        self.gallery = Gallery { seq, ..Default::default() };
        if suits(row) {
            self.gallery = Gallery {
                chat,
                filter: Some(filter),
                seq,
                rows: rows.iter().filter(|row| suits(row)).map(|row| (row.id, row.clone())).collect(),
                end: [end, true],
                ..Default::default()
            };
            self.find_place(id);
        }
    }

    fn find_place(&mut self, id: i64) {
        let (seq, chat) = (self.gallery.seq, self.gallery.chat);
        let filter = self.gallery.filter.unwrap_or("searchMessagesFilterPhotoAndVideo");
        self.requests.push(json!({"@type":"getChatMessageCount","chat_id":chat,
            "filter":{"@type":filter},"return_local":false,
            "@extra":{"kind":"gallery","part":"count","seq":seq}}));
        self.requests.push(json!({"@type":"getChatMessagePosition","chat_id":chat,"message_id":id,
            "filter":{"@type":filter},
            "@extra":{"kind":"gallery","part":"place","seq":seq,"message":id}}));
        self.more_media(id);
    }

    /// Opens one of the stories, they go one after another by their numbers.
    pub fn open_story(&mut self, rows: &[Arc<Row>], id: i64) {
        let rows: BTreeMap<_, _> = rows.iter().map(|row| (row.id, row.clone())).collect();
        let Some(media) = rows.get(&id).and_then(|row| row.media.clone()) else {
            return;
        };
        self.open_media(media);
        self.attachments.origin = Some(id);
        self.gallery = Gallery {
            stories: true,
            seq: self.gallery.seq + 1,
            end: [true; 2],
            total: rows.len() as i64,
            place: rows.last_key_value().map(|(id, _)| (*id, 1)),
            rows,
            ..Default::default()
        };
    }

    pub fn showing_story(&self) -> bool {
        self.gallery.stories && self.gallery_row().is_some()
    }

    /// Whether there is a media before or after the shown one.
    pub fn gallery_side(&self, newer: bool) -> bool {
        let Some(id) = self.attachments.origin.filter(|id| self.gallery.rows.contains_key(id)) else {
            return false;
        };
        self.gallery.beside(id, newer).is_some() || !self.gallery.end[usize::from(newer)]
    }

    /// The number of the shown one from the first and how many there are.
    pub fn gallery_place(&self) -> Option<(i64, i64)> {
        let g = &self.gallery;
        let id = self.attachments.origin.filter(|id| g.rows.contains_key(id))?;
        let (known, place) = g.place?;
        let between = g.rows.range(known.min(id)..known.max(id)).count() as i64;
        let place = if id > known { place - between } else { place + between };
        let number = g.total - place + 1;
        (1..=g.total).contains(&number).then_some((number, g.total))
    }

    pub fn gallery_step(&mut self, newer: bool) {
        let Some(id) = self.attachments.origin.filter(|id| self.gallery.rows.contains_key(id)) else {
            return;
        };
        let Some(next) = self.gallery.beside(id, newer) else {
            if !self.gallery.end[usize::from(newer)] {
                self.gallery.waiting = Some(newer);
                self.more_media(id);
            }
            return;
        };
        self.gallery.waiting = None;
        if let Some(media) = self.gallery.rows[&next].media.clone() {
            self.open_media(media);
            self.attachments.origin = Some(next);
            self.more_media(next);
        }
    }

    /// Loads others when the shown one is near an edge.
    fn more_media(&mut self, id: i64) {
        for newer in [false, true] {
            let side = usize::from(newer);
            let g = &mut self.gallery;
            let left = if newer { g.rows.range(id + 1..).count() } else { g.rows.range(..id).count() };
            if g.loading[side] || g.end[side] || left > 3 {
                continue;
            }
            let edge = if newer { g.rows.last_key_value() } else { g.rows.first_key_value() };
            let Some((&edge, _)) = edge else { continue };
            g.loading[side] = true;
            self.requests.push(json!({"@type":"searchChatMessages","chat_id":g.chat,"query":"",
                "from_message_id":edge,"offset":if newer { 1 - PAGE } else { 0 },"limit":PAGE,
                "filter":{"@type":g.filter.unwrap_or("searchMessagesFilterPhotoAndVideo")},
                "@extra":{"kind":"gallery","part":"more","seq":g.seq,"newer":newer,"edge":edge}}));
        }
    }

    pub(super) fn gallery_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let g = &mut self.gallery;
        if extra["seq"] != g.seq {
            return;
        }
        let error = event["@type"] == "error";
        match text(&extra["part"]) {
            "count" if !error => g.total = number(&event["count"]),
            "place" if !error => g.place = Some((number(&extra["message"]), number(&event["count"]))),
            "more" => {
                let newer = extra["newer"] == true;
                let edge = number(&extra["edge"]);
                g.loading[usize::from(newer)] = false;
                let mut added = false;
                for message in event["messages"].as_array().into_iter().flatten() {
                    let row = Row::new(message);
                    if message["chat_id"] == g.chat && suits(&row) && (row.id > edge) == newer && row.id != edge {
                        added |= g.rows.insert(row.id, Arc::new(row)).is_none();
                    }
                }
                if !added {
                    // It can be tried again after an error.
                    g.end[usize::from(newer)] = !error;
                    g.waiting = None;
                } else if g.waiting == Some(newer) {
                    self.gallery_step(newer);
                }
            }
            _ => {}
        }
    }
}

#[test]
fn photos_go_one_after_another() {
    let photo = |id: i64| json!({"id":id,"chat_id":7,"content":{"@type":"messagePhoto","caption":{"text":""},
        "photo":{"sizes":[{"photo":{"id":id * 10,"size":9},"width":9,"height":9}]}}});
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":7,"title":"Чат","type":{"user_id":7}}}));
    s.select(7);
    for id in [50, 60] {
        s.apply(&json!({"@type":"updateNewMessage","message":photo(id)}));
    }
    s.history.end = false;
    s.take_requests();
    s.open_gallery(60);
    let requests = s.take_requests();
    let part = |name: &str| requests.iter().find(|r| r["@extra"]["part"] == name).unwrap()["@extra"].clone();
    s.apply(&json!({"@type":"count","count":4,"@extra":part("count")}));
    s.apply(&json!({"@type":"count","count":1,"@extra":part("place")}));
    assert_eq!(s.gallery_place(), Some((4, 4)));
    assert!(s.gallery_side(false) && !s.gallery_side(true));
    s.gallery_step(false);
    assert_eq!((s.gallery_place(), s.gallery_row().unwrap().id), (Some((3, 4)), 50));
    // The next one is shown as soon as it is known.
    s.gallery_step(false);
    s.apply(&json!({"@type":"foundChatMessages","messages":[photo(50),photo(40),photo(30)],"@extra":part("more")}));
    assert_eq!((s.gallery_place(), s.gallery_row().unwrap().id), (Some((2, 4)), 40));
    s.gallery_step(false);
    assert_eq!(s.gallery_place(), Some((1, 4)));
    s.take_requests();
    s.gallery_step(true);
    assert_eq!(s.gallery_row().unwrap().id, 40);
}

#[test]
fn shared_music_keeps_order_and_ignores_voice_and_old_downloads() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 7;
    let rows = [3, 2, 1].map(|id| {
        let content = if id == 2 {
            json!({"@type":"messageVoiceNote","voice_note":{"voice":{"id":12}}})
        } else {
            json!({"@type":"messageAudio","audio":{"audio":{"id":id + 10}}})
        };
        Arc::new(Row::new(&json!({"id":id,"chat_id":7,"content":content})))
    });
    s.open_found(&rows, 7, "searchMessagesFilterAudio", true, 3);
    let extra = s.take_requests()[0]["@extra"].clone();
    assert_eq!(s.attachments.songs.iter().map(|t| t.0).collect::<Vec<_>>(), [3, 1]);
    s.play_song(1);
    s.apply(&json!({"@type":"error","@extra":extra}));
    assert!(s.attachments.playing(11, 1));
    s.stop_media();
    assert!(s.attachments.songs.is_empty());
}

//! The own profile, by `info/stories/info_stories_inner_widget.cpp`.

use super::*;

const PAGE: i64 = 30;

/// Which stories are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Saved,
    Archive,
    Album(i64),
}

/// Colors over the photo, as 0xRRGGBB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backdrop {
    pub edge: u32,
    pub center: Option<u32>,
    /// Only a gift has them.
    pub text: Option<u32>,
    pub pattern: Option<u32>,
}

#[derive(Default)]
pub struct Mine {
    pub open: bool,
    seq: u64,
    pub about: Option<Arc<Row>>,
    pub usernames: Vec<String>,
    pub photo: Option<Media>,
    /// It is played over the photo.
    pub moving: Option<Media>,
    /// The data center of the photo.
    pub center: Option<u8>,
    pub audio: Option<Media>,
    /// The performer and the title.
    pub song: [String; 2],
    pub level: Option<i64>,
    pub gifts: i64,
    pub archive: i64,
    pub active: Vec<Arc<Row>>,
    /// Active stories: how many there are and how many are new.
    pub fresh: (usize, usize),
    pub albums: Vec<(i64, String)>,
    pub can_post: bool,
    /// Close friends.
    pub close: Vec<i64>,
    pub shelf: Shelf,
    pub stories: Vec<Arc<Row>>,
    pub pinned: Vec<i64>,
    pub loading: bool,
    pub known: bool,
    pub end: bool,
    pub total: i64,
    /// How many were given and the last of them, some can not be shown.
    taken: (i64, i64),
    pub(super) color: Option<i64>,
    pub pattern: Option<i64>,
    pub(super) gift: Option<Backdrop>,
    /// Colors of profiles for light and for dark themes by their numbers.
    pub(super) colors: HashMap<i64, [Vec<u32>; 2]>,
}

/// Numbers of files have the data center after the type.
pub(super) fn data_center(remote: &str) -> Option<u8> {
    use base64::Engine;
    let packed = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(remote.trim_end_matches('=')).ok()?;
    let mut bytes = vec![];
    let mut rest = packed.into_iter();
    while let Some(byte) = rest.next().filter(|_| bytes.len() < 8) {
        match byte {
            // Zeros are packed with their count.
            0 => bytes.resize(bytes.len() + usize::from(rest.next()?), 0),
            byte => bytes.push(byte),
        }
    }
    bytes.get(4).copied().filter(|center| (1..=5).contains(center))
}

/// A story as a message, so it is shown and opened like them.
pub(super) fn story(data: &Value, user: i64) -> Option<Row> {
    let content = &data["content"];
    let (kind, key) = match text(&content["@type"]) {
        "storyContentPhoto" => ("messagePhoto", "photo"),
        "storyContentVideo" => ("messageVideo", "video"),
        _ => return None,
    };
    let row = Row::new(&json!({"id":data["id"],"date":data["date"],"is_outgoing":true,"sender_id":{"user_id":user},
        "content":{"@type":kind,key:content[key],"caption":data["caption"]}}));
    row.media.is_some().then_some(row)
}

fn colors(list: &Value) -> Vec<u32> {
    list.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|color| color as u32).collect()
}

impl Mine {
    pub(super) fn about(formatted: &Value) -> Arc<Row> {
        Arc::new(Row::new(&json!({"id":-1,"content":{"@type":"messageText","text":formatted}})))
    }

    pub(super) fn names(&mut self, owner: &Value) {
        let names = owner["usernames"]["active_usernames"].as_array();
        self.usernames = names.into_iter().flatten().map(|name| text(name).to_owned()).collect();
    }

    /// Colors and the pattern of a user or a chat.
    pub(super) fn look(&mut self, owner: &Value) {
        self.color = owner["profile_accent_color_id"].as_i64().filter(|id| *id >= 0);
        let kind = &owner["emoji_status"]["type"];
        let gift = &kind["backdrop_colors"];
        let color = |name: &str| gift[name].as_u64().map(|color| color as u32);
        self.gift = color("edge_color").map(|edge| Backdrop {
            edge,
            center: color("center_color"),
            text: color("text_color"),
            pattern: color("symbol_color"),
        });
        let own = if self.gift.is_some() {
            &kind["symbol_custom_emoji_id"]
        } else {
            &owner["profile_background_custom_emoji_id"]
        };
        self.pattern = text(own).parse().ok().filter(|id| *id != 0);
    }

    pub(super) fn user(&mut self, user: &Value) {
        self.names(user);
        self.look(user);
    }

    pub(super) fn full(&mut self, info: &Value) {
        let about = &info["bio"];
        self.about = (!text(&about["text"]).is_empty()).then(|| Self::about(about));
        let photo = &info["photo"];
        self.photo = Media::parse(&json!({"@type":"messagePhoto","photo":photo}));
        self.moving = Media::of_photo(photo);
        self.center = data_center(text(&photo["sizes"][0]["photo"]["remote"]["id"]));
        let audio = &info["first_profile_audio"];
        self.audio = Media::parse(audio);
        self.song = ["performer", "title"].map(|part| text(&audio[part]).to_owned());
        if self.song[1].is_empty() {
            self.song[1] = text(&audio["file_name"]).to_owned();
        }
        self.level = info["rating"]["level"].as_i64();
        self.gifts = number(&info["gift_count"]);
    }
}

impl Session {
    fn ask_mine(&mut self, part: &str, mut request: Value) {
        request["@extra"] = json!({"kind":"mine","part":part,"seq":self.mine.seq});
        self.requests.push(request);
    }

    pub fn open_mine(&mut self) {
        if self.stage != Stage::Ready || self.my_id == 0 {
            return;
        }
        self.request_my_chat();
        self.mine.open = true;
        self.load_mine();
        self.show_shelf(Shelf::Saved);
        self.load_close_friends();
    }

    /// Reads everything once more without closing it.
    pub(super) fn reload_mine(&mut self) {
        if self.mine.open {
            self.load_mine();
            self.show_shelf(self.mine.shelf);
        }
    }

    fn load_mine(&mut self) {
        let me = self.my_id;
        self.mine.seq += 1;
        self.ask_mine("full", json!({"@type":"getUserFullInfo","user_id":me}));
        self.ask_mine("archive", json!({"@type":"getChatArchivedStories","chat_id":me,"from_story_id":0,"limit":1}));
        self.ask_mine("active", json!({"@type":"getChatActiveStories","chat_id":me}));
        self.ask_mine("albums", json!({"@type":"getChatStoryAlbums","chat_id":me}));
        self.ask_mine("post", json!({"@type":"canPostStory","chat_id":me}));
    }

    pub fn close_mine(&mut self) {
        self.mine.open = false;
        self.close_gifts();
        self.mine.seq += 1;
        self.mine.loading = false;
    }

    pub fn show_shelf(&mut self, shelf: Shelf) {
        let mine = &mut self.mine;
        if mine.shelf != shelf {
            mine.stories.clear();
            mine.known = false;
            mine.total = 0;
        }
        mine.shelf = shelf;
        mine.taken = (0, 0);
        mine.end = false;
        mine.loading = false;
        self.more_stories();
    }

    pub fn more_stories(&mut self) {
        let mine = &mut self.mine;
        if !mine.open || mine.loading || mine.end {
            return;
        }
        mine.loading = true;
        let (count, last) = mine.taken;
        let mut request = match mine.shelf {
            Shelf::Saved => json!({"@type":"getChatPostedToChatPageStories","from_story_id":last}),
            Shelf::Archive => json!({"@type":"getChatArchivedStories","from_story_id":last}),
            Shelf::Album(id) => json!({"@type":"getStoryAlbumStories","story_album_id":id,"offset":count}),
        };
        request["chat_id"] = self.my_id.into();
        request["limit"] = PAGE.into();
        request["@extra"] = json!({"kind":"mine","part":"stories","seq":mine.seq,"from":count,"shelf":format!("{:?}", mine.shelf)});
        self.requests.push(request);
    }

    pub(super) fn profile_colors(&mut self, event: &Value) {
        for own in event["colors"].as_array().into_iter().flatten() {
            let themes = ["light_theme_colors", "dark_theme_colors"].map(|name| colors(&own[name]["background_colors"]));
            self.mine.colors.insert(number(&own["id"]), themes);
        }
    }

    /// Colors of the own profile, nothing when they are usual.
    pub fn my_backdrop(&self, dark: bool) -> Option<Backdrop> {
        self.backdrop_of(&self.mine, dark)
    }

    pub fn backdrop_of(&self, own: &Mine, dark: bool) -> Option<Backdrop> {
        if own.gift.is_some() {
            return own.gift;
        }
        let list = &self.mine.colors.get(&own.color?)?[usize::from(dark)];
        Some(Backdrop { edge: *list.first()?, center: list.get(1).copied(), ..Default::default() })
    }

    pub(super) fn mine_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        if extra["seq"] != self.mine.seq || !self.mine.open {
            return;
        }
        let error = event["@type"] == "error";
        let me = self.my_id;
        let mine = &mut self.mine;
        match text(&extra["part"]) {
            "full" if !error => mine.full(event),
            "archive" if !error => mine.archive = number(&event["total_count"]),
            "albums" if !error => {
                let list = event["albums"].as_array().into_iter().flatten();
                mine.albums = list.map(|album| (number(&album["id"]), text(&album["name"]).to_owned())).collect();
            }
            "post" => mine.can_post = event["@type"] == "canPostStoryResultOk",
            "active" if !error => {
                let read = number(&event["max_read_story_id"]);
                let list = event["stories"].as_array().into_iter().flatten();
                let ids: Vec<_> = list.map(|story| number(&story["story_id"])).collect();
                mine.fresh = (ids.len(), ids.iter().filter(|id| **id > read).count());
                mine.active.retain(|row| ids.contains(&row.id));
                for id in ids.into_iter().filter(|id| !self.mine.active.iter().any(|row| row.id == *id)).collect::<Vec<_>>() {
                    self.ask_mine("one", json!({"@type":"getStory","story_poster_chat_id":me,"story_id":id,"only_local":false}));
                }
            }
            "one" if !error => {
                if let Some(row) = story(event, me) {
                    mine.active.push(Arc::new(row));
                    mine.active.sort_by_key(|row| row.id);
                }
            }
            "stories" if extra["shelf"] == format!("{:?}", mine.shelf) && extra["from"] == mine.taken.0 => {
                mine.loading = false;
                if error {
                    mine.end = true;
                    return;
                }
                if mine.taken.0 == 0 {
                    mine.stories.clear();
                    mine.pinned = event["pinned_story_ids"].as_array().into_iter().flatten().map(number).collect();
                }
                let list = event["stories"].as_array().map_or(&[][..], Vec::as_slice);
                for row in list.iter().filter_map(|data| story(data, me)) {
                    if !mine.stories.iter().any(|old| old.id == row.id) {
                        mine.stories.push(Arc::new(row));
                    }
                }
                let last = list.iter().map(|data| number(&data["id"])).filter(|id| !mine.pinned.contains(id)).min();
                mine.taken = (mine.taken.0 + list.len() as i64, last.unwrap_or(mine.taken.1));
                mine.total = number(&event["total_count"]).max(mine.taken.0);
                mine.end = list.is_empty() || mine.taken.0 >= mine.total;
                mine.known = true;
            }
            _ => {}
        }
    }
}

#[test]
fn my_profile_has_stories_and_colors() {
    let mut s = Session { stage: Stage::Ready, my_id: 7, ..Default::default() };
    s.apply(&json!({"@type":"updateProfileAccentColors","colors":[{"id":3,
        "light_theme_colors":{"background_colors":[1]},"dark_theme_colors":{"background_colors":[2, 3]}}]}));
    s.apply(&json!({"@type":"updateUser","user":{"id":7,"first_name":"Я","profile_accent_color_id":3,
        "profile_background_custom_emoji_id":"12","usernames":{"active_usernames":["a","b"]}}}));
    assert_eq!(s.my_backdrop(true), Some(Backdrop { edge: 2, center: Some(3), ..Default::default() }));
    assert_eq!(s.my_backdrop(false).unwrap().center, None);
    assert_eq!((s.mine.pattern, s.mine.usernames.len()), (Some(12), 2));
    s.open_mine();
    let ask = |s: &mut Session, name: &str| {
        s.take_requests().into_iter().find(|r| r["@type"] == name).expect("no request")
    };
    let first = ask(&mut s, "getChatPostedToChatPageStories");
    let photo = |id: i64| json!({"id":id,"date":5,"caption":{"text":"а"},"content":{"@type":"storyContentPhoto",
        "photo":{"sizes":[{"photo":{"id":id * 10,"size":9},"width":9,"height":16}]}}});
    s.apply(&json!({"@type":"stories","@extra":first["@extra"],"total_count":3,"pinned_story_ids":[2],
        "stories":[photo(2), photo(9)]}));
    assert!(s.mine.stories.len() == 2 && !s.mine.end);
    s.more_stories();
    let next = ask(&mut s, "getChatPostedToChatPageStories");
    // The pinned one is not the place to go on from.
    assert_eq!(next["from_story_id"], 9);
    s.apply(&json!({"@type":"stories","@extra":first["@extra"],"total_count":3,"stories":[photo(8)]}));
    assert_eq!(s.mine.stories.len(), 2);
    s.apply(&json!({"@type":"stories","@extra":next["@extra"],"total_count":3,"stories":[photo(8)]}));
    assert!(s.mine.stories.len() == 3 && s.mine.end);
    // It opens without a chat.
    let rows = s.mine.stories.clone();
    s.open_story(&rows, 9);
    assert_eq!((s.gallery_place(), s.gallery_row().unwrap().id), (Some((3, 3)), 9));
    assert!(s.gallery_side(false) && !s.gallery_side(true));
    s.gallery_step(false);
    assert_eq!((s.gallery_place(), s.gallery_row().unwrap().id), (Some((2, 3)), 8));
    s.show_shelf(Shelf::Archive);
    assert!(s.mine.stories.is_empty() && s.mine.loading);
    s.close_mine();
    s.more_stories();
    assert!(!s.mine.loading);
}

#[test]
fn data_centers_are_in_numbers_of_files() {
    use base64::Engine;
    let pack = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    assert_eq!(data_center(&pack(&[2, 0, 3, 4, 0, 3, 9, 9])), Some(4));
    assert_eq!(data_center(&pack(&[1, 2, 0, 2, 2, 0, 3, 9])), Some(2));
    assert_eq!((data_center(""), data_center("???"), data_center(&pack(&[2, 0]))), (None, None, None));
}

#[test]
fn userpics_can_move() {
    let file = |id: i64| json!({"id":id,"size":9});
    let mut photo = json!({"sizes":[{"photo":file(1),"width":640,"height":640}],
        "small_animation":{"length":160,"file":file(2)},"animation":{"length":640,"file":file(3)}});
    let mut own = Mine::default();
    own.full(&json!({"photo":photo}));
    assert_eq!(own.photo.as_ref().map(|media| media.id), Some(1));
    assert_eq!(own.moving.as_ref().map(|media| (media.id, media.width, media.bytes)), Some((3, 640, 9)));
    photo["animation"] = Value::Null;
    own.full(&json!({"photo":photo}));
    assert_eq!(own.moving.as_ref().map(|media| media.id), Some(2));
    photo["sticker"] = json!({"type":{}});
    own.full(&json!({"photo":photo}));
    assert_eq!(own.moving, None);
    own.full(&json!({}));
    assert_eq!((own.photo, own.moving), (None, None));
}

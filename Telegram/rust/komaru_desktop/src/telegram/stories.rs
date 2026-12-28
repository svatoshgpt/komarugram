//! Posting stories and albums of them, by `api/api_stories.cpp` and `data/data_stories.cpp`.

use super::mine::Shelf;
use super::*;

/// Who can see a story.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Audience {
    #[default]
    Everyone,
    Contacts,
    Close,
    Selected,
}

#[derive(Clone, Debug)]
pub struct NewStory {
    pub path: String,
    /// Seconds of a video, nothing for a photo.
    pub video: Option<f64>,
    pub caption: String,
    pub audience: Audience,
    /// The ones who can not see it for everyone and for contacts, then the chosen ones.
    pub people: [Vec<i64>; 3],
    pub hours: i64,
    pub keep: bool,
    pub screenshots: bool,
    pub album: Option<i64>,
}

impl Default for NewStory {
    fn default() -> Self {
        Self {
            path: String::new(),
            video: None,
            caption: String::new(),
            audience: Audience::Everyone,
            people: Default::default(),
            hours: 24,
            keep: true,
            screenshots: true,
            album: None,
        }
    }
}

impl Session {
    fn ask_story(&mut self, part: &str, mut request: Value) {
        if self.stage != Stage::Ready {
            return;
        }
        request["@extra"] = json!({"kind":"story","part":part});
        self.requests.push(request);
    }

    pub fn post_story(&mut self, story: &NewStory) {
        let file = json!({"@type":"inputFileLocal","path":story.path});
        let content = match story.video {
            Some(seconds) => json!({"@type":"inputStoryContentVideo","video":file,"added_sticker_file_ids":[],
                "duration":seconds,"cover_frame_timestamp":0.0,"is_animation":false}),
            None => json!({"@type":"inputStoryContentPhoto","photo":file,"added_sticker_file_ids":[]}),
        };
        let [everyone, contacts, chosen] = &story.people;
        let privacy = match story.audience {
            Audience::Everyone => json!({"@type":"storyPrivacySettingsEveryone","except_user_ids":everyone}),
            Audience::Contacts => json!({"@type":"storyPrivacySettingsContacts","except_user_ids":contacts}),
            Audience::Close => json!({"@type":"storyPrivacySettingsCloseFriends"}),
            Audience::Selected => json!({"@type":"storyPrivacySettingsSelectedUsers","user_ids":chosen}),
        };
        let albums: Vec<_> = story.album.filter(|_| story.keep).into_iter().collect();
        self.ask_story("post", json!({"@type":"postStory","chat_id":self.my_id,"content":content,
            "caption":{"@type":"formattedText","text":story.caption,"entities":[]},"privacy_settings":privacy,
            "album_ids":albums,"active_period":story.hours * 3600,"is_posted_to_chat_page":story.keep,
            "protect_content":!story.screenshots}));
    }

    pub fn load_close_friends(&mut self) {
        self.ask_story("close", json!({"@type":"getCloseFriends"}));
    }

    pub fn set_close_friends(&mut self, people: Vec<i64>) {
        self.ask_story("close set", json!({"@type":"setCloseFriends","user_ids":people}));
        self.mine.close = people;
    }

    pub fn keep_story(&mut self, id: i64, keep: bool) {
        self.ask_story("done", json!({"@type":"toggleStoryIsPostedToChatPage","story_poster_chat_id":self.my_id,
            "story_id":id,"is_posted_to_chat_page":keep}));
    }

    pub fn delete_story(&mut self, id: i64) {
        self.ask_story("done", json!({"@type":"deleteStory","story_poster_chat_id":self.my_id,"story_id":id}));
    }

    pub fn new_album(&mut self, name: &str) {
        self.ask_story("album", json!({"@type":"createStoryAlbum","chat_id":self.my_id,"name":name,"story_ids":[]}));
    }

    pub fn rename_album(&mut self, id: i64, name: &str) {
        self.ask_story("done", json!({"@type":"setStoryAlbumName","chat_id":self.my_id,"story_album_id":id,"name":name}));
    }

    pub fn delete_album(&mut self, id: i64) {
        self.ask_story("done", json!({"@type":"deleteStoryAlbum","chat_id":self.my_id,"story_album_id":id}));
        self.mine.albums.retain(|(own, _)| *own != id);
        if self.mine.shelf == Shelf::Album(id) {
            self.show_shelf(Shelf::Saved);
        }
    }

    /// Changes what is in an album.
    pub fn fill_album(&mut self, id: i64, added: Vec<i64>, removed: Vec<i64>) {
        for (kind, list) in [("removeStoryAlbumStories", removed), ("addStoryAlbumStories", added)] {
            if !list.is_empty() {
                self.ask_story("done", json!({"@type":kind,"chat_id":self.my_id,"story_album_id":id,"story_ids":list}));
            }
        }
    }

    pub(super) fn story_reply(&mut self, event: &Value) {
        let part = text(&event["@extra"]["part"]).to_owned();
        if event["@type"] == "error" {
            if part == "close" {
                return;
            }
            self.account.notice = Some(match text(&event["message"]) {
                "ALBUMS_TOO_MANY" => ["Больше альбомов создать нельзя. Удалите один из старых.", "Please remove one of the existing albums to add a new one."],
                "STORIES_TOO_MUCH" => ["Слишком много активных историй.", "You have too many active stories."],
                message if message.starts_with("STORY_SEND_FLOOD") => ["Лимит историй исчерпан, попробуйте позже.", "You have reached the limit of stories, try later."],
                "PREMIUM_ACCOUNT_REQUIRED" => ["Нужна подписка Telegram Premium.", "Telegram Premium is required."],
                _ if part == "post" => ["Не удалось опубликовать историю.", "Could not post the story."],
                _ => ["Не получилось, попробуйте позже.", "Could not do it, try later."],
            });
            self.reload_mine();
            return;
        }
        match part.as_str() {
            "close" => self.mine.close = event["user_ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect(),
            "album" => {
                let id = number(&event["id"]);
                self.mine.albums.push((id, text(&event["name"]).to_owned()));
                if self.mine.open {
                    self.show_shelf(Shelf::Album(id));
                }
            }
            "done" => self.reload_mine(),
            _ => {}
        }
    }

    /// The posted story has got to the server or has not.
    pub(super) fn story_update(&mut self, posted: bool) {
        self.account.notice = Some(if posted {
            ["История опубликована.", "Story posted."]
        } else {
            ["Не удалось опубликовать историю.", "Could not post the story."]
        });
        self.reload_mine();
    }
}

#[test]
fn stories_are_posted_and_put_to_albums() {
    let mut s = Session { stage: Stage::Ready, my_id: 7, ..Default::default() };
    s.post_story(&NewStory { path: "C:/a.jpg".into(), audience: Audience::Contacts, people: [vec![1], vec![2], vec![3]],
        screenshots: false, album: Some(4), ..Default::default() });
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["privacy_settings"], json!({"@type":"storyPrivacySettingsContacts","except_user_ids":[2]}));
    assert_eq!((&request["active_period"], &request["album_ids"]), (&json!(86400), &json!([4])));
    assert!(request["protect_content"] == true && request["content"]["@type"] == "inputStoryContentPhoto");
    s.post_story(&NewStory { video: Some(3.5), keep: false, album: Some(4), ..Default::default() });
    let request = s.take_requests().pop().unwrap();
    assert!(request["content"]["duration"] == 3.5 && request["album_ids"] == json!([]));
    s.apply(&json!({"@type":"error","code":400,"message":"STORY_SEND_FLOOD_WEEKLY_5","@extra":request["@extra"]}));
    assert!(s.account.notice.take().unwrap()[0].contains("Лимит"));
    s.open_mine();
    s.take_requests();
    s.new_album("Коты");
    let request = s.take_requests().pop().unwrap();
    s.apply(&json!({"@type":"storyAlbum","id":9,"name":"Коты","@extra":request["@extra"]}));
    assert_eq!(s.mine.shelf, Shelf::Album(9));
    s.take_requests();
    s.fill_album(9, vec![1, 2], vec![]);
    assert_eq!(s.take_requests().len(), 1);
    s.delete_album(9);
    assert!(s.mine.albums.is_empty() && s.mine.shelf == Shelf::Saved);
    s.take_requests();
    s.apply(&json!({"@type":"updateStoryPostSucceeded","story":{},"old_story_id":1}));
    assert!(s.account.notice.is_some() && !s.take_requests().is_empty());
}

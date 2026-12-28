//! Who is online and what they do, by `data/data_peer_values.cpp`.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Presence {
    #[default]
    Hidden,
    Bot,
    /// An account of Telegram itself: notifications or support.
    Service(bool),
    /// Until this time, unless something else is told.
    Online(i64),
    /// The time of the last visit.
    Seen(i64),
    Recently,
    Week,
    Month,
}

impl Presence {
    fn parse(status: &Value) -> Self {
        match text(&status["@type"]) {
            "userStatusOnline" => Self::Online(number(&status["expires"])),
            "userStatusOffline" => Self::Seen(number(&status["was_online"])),
            "userStatusRecently" => Self::Recently,
            "userStatusLastWeek" => Self::Week,
            "userStatusLastMonth" => Self::Month,
            _ => Self::Hidden,
        }
    }

    pub fn online(self, now: i64) -> bool {
        matches!(self, Self::Online(till) if till == 0 || till > now)
    }
}

/// What somebody does in a chat now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doing {
    pub who: Option<Peer>,
    pub what: [&'static str; 2],
    pub since: std::time::Instant,
}

/// A short face and a color of a peer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// The file of the small photo.
    pub photo: Option<i64>,
    pub mini: Option<Arc<str>>,
    pub accent: Option<u8>,
    pub verified: bool,
    pub premium: bool,
    /// The account does not exist any more.
    pub deleted: bool,
    pub contact: bool,
    pub(super) support: bool,
    /// An emoji after the name.
    pub status: Option<i64>,
}

pub(super) fn emoji_status(status: &Value) -> Option<i64> {
    let kind = &status["type"];
    let id = [&kind["custom_emoji_id"], &kind["model_custom_emoji_id"]].into_iter().find_map(Value::as_str)?;
    id.parse().ok().filter(|id| *id != 0)
}

impl Face {
    pub(super) fn parse(photo: &Value, owner: &Value) -> Self {
        Self {
            photo: photo["small"]["id"].as_i64().filter(|id| *id > 0),
            mini: photo["minithumbnail"]["data"].as_str().map(Into::into),
            accent: owner["accent_color_id"].as_i64().and_then(|id| u8::try_from(id).ok()),
            verified: owner["verification_status"]["is_verified"] == true
                || owner["is_verified"] == true,
            premium: owner["is_premium"] == true,
            contact: owner["is_contact"] == true,
            support: owner["is_support"] == true,
            deleted: owner["type"]["@type"] == "userTypeDeleted",
            status: emoji_status(&owner["emoji_status"]),
        }
    }
}

impl Session {
    pub fn presence(&self, user: i64) -> Presence {
        self.presences.get(&user).copied().unwrap_or_default()
    }

    pub fn members(&self, chat: i64) -> (i64, i64) {
        let peer = self.dialogs.get(&chat).and_then(|dialog| dialog.peer_id);
        let all = peer.and_then(|peer| self.members.get(&peer)).copied().unwrap_or(0);
        (all, self.online_members.get(&chat).copied().unwrap_or(0))
    }

    /// Something that was told not long ago.
    pub fn doing(&self, chat: i64) -> Option<&Doing> {
        const LIMIT: std::time::Duration = std::time::Duration::from_secs(6);
        self.doings.get(&chat).filter(|doing| doing.since.elapsed() < LIMIT)
    }

    pub fn peer_name(&self, peer: Peer) -> &str {
        match peer {
            Peer::User(id) => self.users.get(&id).map_or("", String::as_str),
            Peer::Chat(id) => self.dialogs.get(&id).map_or("", |dialog| dialog.title.as_str()),
        }
    }

    /// One of the 8 colors of names.
    pub fn peer_color(&self, peer: Peer) -> usize {
        // By `ColorIndexToPaletteIndex`.
        const PLACES: [usize; 7] = [0, 7, 4, 1, 6, 3, 5];
        let (id, face) = match peer {
            Peer::User(id) => (id, self.faces.get(&id)),
            Peer::Chat(id) => {
                let dialog = self.dialogs.get(&id);
                let own = dialog.and_then(|dialog| dialog.peer_id).unwrap_or(id);
                (own, dialog.map(|dialog| &dialog.face))
            }
        };
        let own = face.and_then(|face| face.accent).map(usize::from);
        PLACES[own.unwrap_or(id.unsigned_abs() as usize) % PLACES.len()]
    }

    pub(super) fn presence_update(&mut self, kind: &str, event: &Value) -> bool {
        let chat = number(&event["chat_id"]);
        match kind {
            "updateUserStatus" => {
                let known = self.presences.entry(number(&event["user_id"])).or_default();
                if !matches!(known, Presence::Bot | Presence::Service(_)) {
                    *known = Presence::parse(&event["status"]);
                }
            }
            "updateSupergroup" | "updateBasicGroup" => {
                let group = if kind == "updateSupergroup" { "supergroup" } else { "basic_group" };
                let group = &event[group];
                if kind == "updateSupergroup" {
                    self.search_group(group);
                } else {
                    self.members.insert(number(&group["id"]), number(&group["member_count"]));
                }
                self.group_update(group);
            }
            "updateSupergroupFullInfo" => {
                let count = number(&event["supergroup_full_info"]["member_count"]);
                if count > 0 {
                    self.members.insert(number(&event["supergroup_id"]), count);
                }
            }
            "updateChatOnlineMemberCount" => {
                self.online_members.insert(chat, number(&event["online_member_count"]));
            }
            "updateChatAction" => {
                let what = match text(&event["action"]["@type"]) {
                    "chatActionTyping" => ["печатает", "typing"],
                    "chatActionRecordingVoiceNote" => ["записывает голосовое", "recording a voice message"],
                    "chatActionUploadingVoiceNote" => ["отправляет голосовое", "sending a voice message"],
                    "chatActionRecordingVideo" | "chatActionRecordingVideoNote" => {
                        ["записывает видео", "recording a video"]
                    }
                    "chatActionUploadingVideo" | "chatActionUploadingVideoNote" => {
                        ["отправляет видео", "sending a video"]
                    }
                    "chatActionUploadingPhoto" => ["отправляет фото", "sending a photo"],
                    "chatActionUploadingDocument" => ["отправляет файл", "sending a file"],
                    "chatActionChoosingSticker" => ["выбирает стикер", "choosing a sticker"],
                    "chatActionStartPlayingGame" => ["играет", "playing a game"],
                    _ => {
                        return self.doings.remove(&chat).is_some();
                    }
                };
                let who = Peer::sender(&event["sender_id"]);
                self.doings.insert(chat, Doing { who, what, since: std::time::Instant::now() });
            }
            _ => return false,
        }
        true
    }

    pub(super) fn user_update(&mut self, user: &Value) {
        let id = number(&user["id"]);
        let bot = user["type"]["@type"] == "userTypeBot";
        if bot && user["type"]["has_main_web_app"] == true {
            self.web_apps.insert(id, number(&user["type"]["active_user_count"]));
        } else {
            self.web_apps.remove(&id);
        }
        // `isServiceUser` of the original.
        let presence = match id {
            333_000 | 777_000 => Presence::Service(true),
            _ if bot => Presence::Bot,
            _ if id % 1000 == 0 => Presence::Service(false),
            _ => Presence::parse(&user["status"]),
        };
        self.presences.insert(id, presence);
        self.faces.insert(id, Face::parse(&user["profile_photo"], user));
    }
}

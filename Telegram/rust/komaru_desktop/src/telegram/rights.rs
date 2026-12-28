//! Where it is allowed to write, by `Data::CanSendAnything`.

use super::*;

/// The chat with answers to comments, `isRepliesChat` of the original.
pub const REPLIES: i64 = 1_271_266_957;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub channel: bool,
    pub forum: bool,
    pub member: bool,
    pub admin: bool,
    pub owner: bool,
    /// The name and the photo can be changed.
    pub manages: bool,
    pub(super) direct: bool,
    pub(super) giga: bool,
    pub(super) polls: Option<bool>,
    pub(super) change_info: Option<bool>,
    rights: u32,
    banned: bool,
    /// Nothing when it depends on the rules for everybody.
    writes: Option<bool>,
    /// Others can write without joining.
    open: bool,
}

/// What stands at the bottom of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writing {
    Allowed,
    /// Only the notifications can be turned on and off.
    Listening,
    Join,
    Forbidden,
}

impl Group {
    pub(super) fn right(&self, key: &str) -> bool {
        manage::ADMIN.iter().position(|&s| s==key).is_some_and(|i| self.rights & (1<<i) != 0)
    }

    fn parse(group: &Value) -> Self {
        let channel = group["is_channel"] == true;
        let status = &group["status"];
        let (member, writes) = match text(&status["@type"]) {
            "chatMemberStatusCreator" => (status["is_member"] != false, Some(true)),
            "chatMemberStatusAdministrator" => {
                (true, Some(!channel || status["rights"]["can_post_messages"] == true))
            }
            "chatMemberStatusRestricted" => (
                status["is_member"] == true,
                Some(status["permissions"]["can_send_basic_messages"] == true),
            ),
            "chatMemberStatusLeft" => (false, channel.then_some(false)),
            "chatMemberStatusBanned" => (false, Some(false)),
            _ => (true, channel.then_some(false)),
        };
        Self {
            channel,
            forum: group["is_forum"] == true,
            member,
            owner: status["@type"] == "chatMemberStatusCreator",
            admin: matches!(text(&status["@type"]), "chatMemberStatusCreator" | "chatMemberStatusAdministrator"),
            manages: status["@type"] == "chatMemberStatusCreator" || status["rights"]["can_change_info"] == true,
            direct: group["is_direct_messages_group"] == true,
            giga: group["is_broadcast_group"] == true,
            polls: status["permissions"]["can_send_polls"].as_bool(),
            change_info: status["permissions"]["can_change_info"].as_bool(),
            rights: manage::ADMIN.iter().enumerate().fold(0, |mask,(i,&key)| {
                mask | (((status["rights"][key] == true) as u32) << i)
            }),
            banned: status["@type"] == "chatMemberStatusBanned",
            writes,
            open: group["has_linked_chat"] == true && group["join_to_send_messages"] != true,
        }
    }
}

impl Session {
    pub(super) fn group_update(&mut self, group: &Value) {
        self.groups.insert(number(&group["id"]), Group::parse(group));
    }

    pub fn group(&self, chat: i64) -> Option<&Group> {
        let dialog = self.dialogs.get(&chat).filter(|dialog| !dialog.private)?;
        self.groups.get(&dialog.peer_id?)
    }

    pub fn writing(&self, chat: i64) -> Writing {
        let Some(dialog) = self.dialogs.get(&chat) else {
            return Writing::Allowed;
        };
        if dialog.private {
            return if dialog.peer_id == Some(REPLIES) { Writing::Listening } else { Writing::Allowed };
        }
        let everybody = || if dialog.can_write { Writing::Allowed } else { Writing::Forbidden };
        let Some(group) = self.group(chat) else {
            return everybody();
        };
        match (group.writes, group.member) {
            _ if group.banned => Writing::Forbidden,
            (Some(true), _) => Writing::Allowed,
            (_, false) if !group.open => Writing::Join,
            (Some(false), _) if group.channel => Writing::Listening,
            (Some(false), _) => Writing::Forbidden,
            (None, _) if self.history.chat == chat && self.open_topic().is_some_and(|topic| topic.closed) => {
                Writing::Forbidden
            }
            (None, _) => everybody(),
        }
    }

    pub(super) fn can_write(&self) -> bool {
        self.writing(self.history.chat) == Writing::Allowed
    }

    pub fn join(&mut self, chat: i64) {
        if self.stage == Stage::Ready {
            self.requests.push(json!({"@type":"joinChat","chat_id":chat,"@extra":{"kind":"join"}}));
        }
    }
}

#[test]
fn channels_are_read_and_groups_are_written_to() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    let mut chat = |id: i64, channel: bool, status: Value, free: bool| {
        s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":id,"is_channel":channel,"status":status}}));
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":-id,"title":"а","type":{"supergroup_id":id,"is_channel":channel},
            "permissions":{"can_send_basic_messages":free}}}));
        s.writing(-id)
    };
    let member = json!({"@type":"chatMemberStatusMember"});
    let left = json!({"@type":"chatMemberStatusLeft"});
    let admin = json!({"@type":"chatMemberStatusAdministrator","rights":{"can_post_messages":true}});
    assert_eq!(chat(1, true, member.clone(), true), Writing::Listening);
    assert_eq!(chat(2, true, left.clone(), true), Writing::Join);
    assert_eq!(chat(3, true, admin.clone(), true), Writing::Allowed);
    assert_eq!(chat(4, false, member.clone(), true), Writing::Allowed);
    assert_eq!(chat(5, false, member, false), Writing::Forbidden);
    assert_eq!(chat(6, false, admin, false), Writing::Allowed);
    assert_eq!(chat(7, false, left, true), Writing::Join);
    assert_eq!(chat(8, false, json!({"@type":"chatMemberStatusBanned"}), true), Writing::Forbidden);
    s.select(-1);
    s.take_requests();
    assert!(!s.submit("а"));
    assert!(s.take_requests().is_empty());
}

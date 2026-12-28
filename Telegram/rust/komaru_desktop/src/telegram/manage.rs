use super::*;
use std::collections::VecDeque;

pub const DELAYS: [i64; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];
pub const ADMIN: &[&str] = &[
    "can_change_info",
    "can_post_messages",
    "can_edit_messages",
    "can_delete_messages",
    "can_manage_direct_messages",
    "can_invite_users",
    "can_restrict_members",
    "can_pin_messages",
    "can_manage_topics",
    "can_manage_video_chats",
    "can_promote_members",
    "is_anonymous",
    "can_post_stories",
    "can_edit_stories",
    "can_delete_stories",
    "can_manage_tags",
];

#[derive(Default, Clone, Copy)]
pub struct Access {
    pub owner: bool,
    pub info: bool,
    pub permissions: bool,
    pub history: bool,
    pub invite: bool,
    pub promote: bool,
    pub restrict: bool,
    pub admin: bool,
    pub channel: bool,
    pub supergroup: bool,
    pub forum: bool,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum List {
    #[default]
    Members,
    Admins,
    Banned,
    Links,
}

#[derive(Default)]
pub struct Manage {
    pub chat: i64,
    pub full: Value,
    pub items: Vec<Value>,
    pub list: List,
    pub more: bool,
    pub busy: bool,
    pub saved: bool,
    pub error: Option<String>,
    seq: u64,
    queue: VecDeque<Value>,
    current: Value,
}

pub enum Change {
    Info(String, String, Option<String>),
    Username(String),
    History(bool),
    Permissions(Value, i64),
    Admin(i64, Value),
    CreateLink,
    Revoke(String),
}

impl Session {
    pub fn access(&self, chat: i64) -> Access {
        let Some(d) = self.dialogs.get(&chat) else { return Access::default() };
        let Some(g) = self.group(chat) else { return Access::default() };
        if !g.member || g.direct {
            return Access::default();
        }
        let can = |key| g.owner || g.right(key);
        let info = g.manages || (!d.channel && g.change_info.unwrap_or(d.permissions["can_change_info"] == true));
        let restrict = can("can_restrict_members");
        let permissions = !d.channel && !g.giga && restrict;
        Access {
            visible: info || permissions || (d.supergroup && g.admin),
            owner: g.owner,
            info,
            permissions,
            restrict,
            admin: g.admin,
            history: d.supergroup && permissions && !g.forum && self.chat_username(chat).is_empty(),
            invite: can("can_invite_users"),
            promote: can("can_promote_members"),
            supergroup: d.supergroup,
            channel: d.channel,
            forum: g.forum,
        }
    }

    pub fn manage_right(&self, key: &str) -> bool {
        self.group(self.manage.chat).is_some_and(|g| g.owner || g.right(key))
    }

    pub fn close_manage(&mut self) {
        self.manage = Manage { seq: self.manage.seq + 1, ..Default::default() };
    }

    pub fn open_manage(&mut self) {
        self.close_manage();
        let chat = self.history.chat;
        if self.stage != Stage::Ready || !self.access(chat).visible {
            return;
        }
        let d = &self.dialogs[&chat];
        self.manage.chat = chat;
        self.manage_request(
            if d.supergroup {
                json!({"@type":"getSupergroupFullInfo","supergroup_id":d.peer_id})
            } else {
                json!({"@type":"getBasicGroupFullInfo","basic_group_id":d.peer_id})
            },
            "full",
        );
    }

    fn manage_request(&mut self, mut request: Value, part: &str) {
        let m = &mut self.manage;
        m.seq += 1;
        m.busy = true;
        m.error = None;
        request["@extra"] = json!({"kind":"manage","chat":m.chat,"seq":m.seq,"part":part});
        self.requests.push(request);
    }

    pub fn manage_list(&mut self, list: List, append: bool) {
        let chat = self.manage.chat;
        let a = self.access(chat);
        if chat == 0 || self.history.chat != chat || self.manage.busy || !a.visible {
            return;
        }
        if (list == List::Links && !a.invite) || (list == List::Banned && (!a.supergroup || !a.admin)) {
            return;
        }
        let m = &mut self.manage;
        if !append {
            m.items.clear();
        }
        m.list = list;
        m.error = None;
        m.more = false;
        let r = if list == List::Links {
            let last = m.items.last().unwrap_or(&Value::Null);
            json!({"@type":"getChatInviteLinks","chat_id":chat,"creator_user_id":self.my_id,
                "is_revoked":false,"offset_date":number(&last["date"]),"offset_invite_link":text(&last["invite_link"]),"limit":100})
        } else if a.supergroup {
            let kind = match list {
                List::Admins => "supergroupMembersFilterAdministrators",
                List::Banned => "supergroupMembersFilterBanned",
                _ => "supergroupMembersFilterRecent",
            };
            json!({"@type":"getSupergroupMembers","supergroup_id":self.dialogs[&chat].peer_id,
                "filter":{"@type":kind,"query":""},"offset":m.items.len(),"limit":100})
        } else {
            m.items = m.full["members"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| {
                    list != List::Admins
                        || matches!(
                            text(&v["status"]["@type"]),
                            "chatMemberStatusCreator" | "chatMemberStatusAdministrator"
                        )
                })
                .cloned()
                .collect();
            return;
        };
        self.manage_request(r, "list");
    }

    pub fn save_manage(&mut self, change: Change) {
        let chat = self.manage.chat;
        let a = self.access(chat);
        if self.stage != Stage::Ready
            || chat == 0
            || chat != self.history.chat
            || !a.visible
            || self.manage.busy
            || self.manage.full.is_null()
        {
            return;
        }
        let d = &self.dialogs[&chat];
        let full = &self.manage.full;
        let mut q = VecDeque::new();
        match change {
            Change::Info(title, description, photo)
                if a.info
                    && !title.trim().is_empty()
                    && title.encode_utf16().count() <= 128
                    && description.encode_utf16().count() <= 255 =>
            {
                if title != d.title {
                    q.push_back(json!({"@type":"setChatTitle","chat_id":chat,"title":title}));
                }
                if description != text(&full["description"]) {
                    q.push_back(json!({"@type":"setChatDescription","chat_id":chat,"description":description}));
                }
                if let Some(path) = photo {
                    q.push_back(json!({"@type":"setChatPhoto","chat_id":chat,
                        "photo":{"@type":"inputChatPhotoStatic","photo":{"@type":"inputFileLocal","path":path}}}));
                }
            }
            Change::Username(username) if a.owner && a.supergroup => {
                if username != self.chat_username(chat) {
                    q.push_back(
                        json!({"@type":"setSupergroupUsername","supergroup_id":d.peer_id,"username":username}),
                    );
                }
            }
            Change::History(on) if a.history => {
                if full["is_all_history_available"] != on {
                    q.push_back(json!({"@type":"toggleSupergroupIsAllHistoryAvailable","supergroup_id":d.peer_id,"is_all_history_available":on}));
                }
            }
            Change::Permissions(mut value, delay)
                if a.permissions && DELAYS.contains(&delay) && value.is_object() =>
            {
                value["@type"] = json!("chatPermissions");
                if value != d.permissions {
                    q.push_back(json!({"@type":"setChatPermissions","chat_id":chat,"permissions":value}));
                }
                if a.supergroup && delay != number(&full["slow_mode_delay"]) {
                    q.push_back(json!({"@type":"setChatSlowModeDelay","chat_id":chat,"slow_mode_delay":delay}));
                }
            }
            Change::Admin(id, mut rights) if a.promote && id > 0 && id != self.my_id && rights.is_object() => {
                let Some(member) = self.manage.items.iter().find(|m| m["member_id"]["user_id"] == id) else {
                    return;
                };
                let status = &member["status"];
                if status["@type"] != "chatMemberStatusMember"
                    && !(status["@type"] == "chatMemberStatusAdministrator" && status["can_be_edited"] == true)
                {
                    return;
                }
                if ADMIN
                    .iter()
                    .any(|&key| rights[key] == true && !self.manage_right(key) && status["rights"][key] != true)
                {
                    return;
                }
                rights["@type"] = json!("chatAdministratorRights");
                rights["can_manage_chat"] = json!(true);
                q.push_back(json!({"@type":"setChatMemberStatus","chat_id":chat,"member_id":member["member_id"],
                    "status":{"@type":"chatMemberStatusAdministrator","rights":rights}}));
            }
            Change::CreateLink if a.invite => q.push_back(json!({"@type":"createChatInviteLink","chat_id":chat,
                "name":"","expiration_date":0,"member_limit":0,"creates_join_request":false})),
            Change::Revoke(link) if a.invite && self.manage.items.iter().any(|v| v["invite_link"] == link) => {
                q.push_back(json!({"@type":"revokeChatInviteLink","chat_id":chat,"invite_link":link}))
            }
            _ => {
                self.manage.error = Some("INVALID_DATA_OR_PERMISSIONS".into());
                return;
            }
        }
        self.manage.queue = q;
        self.manage_next();
    }

    fn manage_next(&mut self) {
        if let Some(r) = self.manage.queue.pop_front() {
            self.manage.current = r.clone();
            self.manage_request(r, "save");
        } else {
            self.manage.saved = true;
        }
    }

    pub(super) fn manage_reply(&mut self, event: &Value) {
        let e = &event["@extra"];
        let m = &mut self.manage;
        if !m.busy || e["seq"] != m.seq || e["chat"] != m.chat || self.history.chat != m.chat {
            return;
        }
        m.busy = false;
        if event["@type"] == "error" {
            m.queue.clear();
            m.error = Some(event["message"].as_str().unwrap_or("REQUEST_FAILED").to_owned());
            return;
        }
        match text(&e["part"]) {
            "full" => m.full = event.clone(),
            "list" => {
                let key = if m.list == List::Links { "invite_links" } else { "members" };
                let items = event[key].as_array().map_or(&[][..], Vec::as_slice);
                m.items.extend_from_slice(items);
                m.more = !items.is_empty() && (m.items.len() as i64) < number(&event["total_count"]);
            }
            "save" => {
                let r = &m.current;
                let Some(d) = self.dialogs.get_mut(&m.chat) else { return };
                match text(&r["@type"]) {
                    "setChatTitle" => d.title = text(&r["title"]).into(),
                    "setChatDescription" => m.full["description"] = r["description"].clone(),
                    "setSupergroupUsername" => {
                        self.group_usernames.insert(d.peer_id.unwrap(), text(&r["username"]).into());
                    }
                    "toggleSupergroupIsAllHistoryAvailable" => {
                        m.full["is_all_history_available"] = r["is_all_history_available"].clone()
                    }
                    "setChatPermissions" => {
                        d.permissions = r["permissions"].clone();
                        d.can_write = d.permissions["can_send_basic_messages"] != false;
                    }
                    "setChatSlowModeDelay" => m.full["slow_mode_delay"] = r["slow_mode_delay"].clone(),
                    "setChatMemberStatus" => {
                        if let Some(members) = m.full["members"].as_array_mut() {
                            for member in members.iter_mut().filter(|v| v["member_id"] == r["member_id"]) {
                                member["status"] = r["status"].clone();
                                member["status"]["can_be_edited"] = json!(true);
                            }
                        }
                    }
                    _ => (),
                }
                self.manage_next();
            }
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> Session {
        let mut s = Session { stage: Stage::Ready, my_id: 1, ..Default::default() };
        for id in [5, 6] {
            s.apply(&json!({"@type":"updateNewChat","chat":{"id":-id,"title":"Test","type":{"supergroup_id":id},
                "permissions":{"@type":"chatPermissions","can_change_info":false,"can_send_basic_messages":true}}}));
            s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":id,"status":{"@type":"chatMemberStatusCreator"}}}));
        }
        s.select(-5);
        s.take_requests();
        s
    }
    fn open(s: &mut Session) {
        s.open_manage();
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "getSupergroupFullInfo");
        s.apply(&json!({"@type":"supergroupFullInfo","@extra":r["@extra"],"description":"old"}));
    }

    #[test]
    fn manage_visibility_uses_actual_rights() {
        let mut s = setup();
        for (status, visible) in [
            ("chatMemberStatusMember", false),
            ("chatMemberStatusAdministrator", true),
            ("chatMemberStatusCreator", true),
            ("chatMemberStatusLeft", false),
        ] {
            s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":5,"status":{"@type":status}}}));
            assert_eq!(s.access(-5).visible, visible);
        }
        s.apply(&json!({"@type":"updateChatPermissions","chat_id":-5,"permissions":{"can_change_info":true}}));
        s.apply(
            &json!({"@type":"updateSupergroup","supergroup":{"id":5,"status":{"@type":"chatMemberStatusMember"}}}),
        );
        assert!(s.access(-5).info && !s.access(-5).permissions);
        s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":5,"is_direct_messages_group":true,"status":{"@type":"chatMemberStatusCreator"}}}));
        assert!(!s.access(-5).visible);
    }

    #[test]
    fn save_stops_on_failure_and_ignores_old_replies() {
        let mut s = setup();
        open(&mut s);
        s.save_manage(Change::Info("New".into(), "new".into(), Some("photo.jpg".into())));
        let r = s.take_requests();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["@type"], "setChatTitle");
        s.apply(&json!({"@type":"ok","@extra":r[0]["@extra"]}));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "setChatDescription");
        s.apply(&json!({"@type":"error","message":"DENIED","@extra":r["@extra"]}));
        assert_eq!(s.manage.error.as_deref(), Some("DENIED"));
        assert_eq!(s.manage.full["description"], "old");
        assert_eq!(s.dialogs[&-5].title, "New");
        assert!(s.take_requests().is_empty());
        s.manage_list(List::Admins, false);
        let old = s.take_requests().pop().unwrap();
        s.select(-6);
        s.take_requests();
        open(&mut s);
        s.apply(&json!({"@type":"chatMembers","members":[{}],"@extra":old["@extra"]}));
        assert!(s.manage.items.is_empty());
    }

    #[test]
    fn ownership_and_uneditable_admin_are_protected() {
        let mut s = setup();
        open(&mut s);
        for kind in ["chatMemberStatusCreator", "chatMemberStatusAdministrator"] {
            s.manage.items = vec![json!({"member_id":{"user_id":2},"status":{"@type":kind,"can_be_edited":false}})];
            s.save_manage(Change::Admin(2, json!({"can_delete_messages":true})));
            assert!(s.take_requests().is_empty());
        }
        s.manage.items = vec![
            json!({"member_id":{"@type":"messageSenderUser","user_id":2},"status":{"@type":"chatMemberStatusMember"}}),
        ];
        s.save_manage(Change::Admin(2, json!({"can_delete_messages":true})));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "setChatMemberStatus");
        assert_eq!(r["status"]["rights"]["can_delete_messages"], true);
    }

    #[test]
    fn permission_save_is_ordered_and_a_failed_delay_does_not_replace_the_old_one() {
        let mut s = setup();
        open(&mut s);
        s.manage.full["slow_mode_delay"] = json!(30);
        let mut permissions = s.dialogs[&-5].permissions.clone();
        permissions["can_send_polls"] = json!(true);
        s.save_manage(Change::Permissions(permissions, 60));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "setChatPermissions");
        assert_eq!(r["permissions"]["can_send_polls"], true);
        assert!(s.dialogs[&-5].permissions["can_send_polls"].is_null());
        s.apply(&json!({"@type":"ok","@extra":r["@extra"]}));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "setChatSlowModeDelay");
        assert_eq!(r["slow_mode_delay"], 60);
        s.apply(&json!({"@type":"error","message":"REJECTED","@extra":r["@extra"]}));
        assert_eq!(s.manage.full["slow_mode_delay"], 30);
        assert_eq!(s.dialogs[&-5].permissions["can_send_polls"], true);
    }

    #[test]
    fn invite_actions_and_history_are_scoped_to_the_current_group() {
        let mut s = setup();
        open(&mut s);
        s.manage_list(List::Links, false);
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "getChatInviteLinks");
        assert_eq!(r["creator_user_id"], 1);
        s.apply(&json!({"@type":"chatInviteLinks","invite_links":[{"invite_link":"sample"}],"@extra":r["@extra"]}));
        s.save_manage(Change::Revoke("unknown".into()));
        assert!(s.take_requests().is_empty());
        s.save_manage(Change::Revoke("sample".into()));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "revokeChatInviteLink");
        assert_eq!(r["chat_id"], -5);
        s.apply(&json!({"@type":"chatInviteLinks","@extra":r["@extra"]}));
        s.save_manage(Change::CreateLink);
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["@type"], "createChatInviteLink");
        s.apply(&json!({"@type":"chatInviteLink","@extra":r["@extra"]}));
        s.save_manage(Change::History(true));
        let r = s.take_requests().pop().unwrap();
        assert_eq!(r["supergroup_id"], 5);
        assert_eq!(r["is_all_history_available"], true);
        s.select(-6);
        s.apply(&json!({"@type":"ok","@extra":r["@extra"]}));
        assert!(s.manage.full.is_null());
    }
}

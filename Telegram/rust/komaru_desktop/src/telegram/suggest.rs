use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub start: usize,
    pub token: String,
}

impl Query {
    pub fn parse(value: &str, caret: usize) -> Option<Self> {
        let before = value.get(..caret)?;
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let (mut start, mut sign) = before.char_indices().rev().find(|&(_, c)| !word(c))?;
        if sign == '@' && before[..start].starts_with('/') && before[1..start].chars().all(word) {
            start = 0;
            sign = '/';
        }
        if !matches!(sign, '@' | '#' | '/' | ':') || (sign == '/' && start != 0)
            || before[..start].ends_with(word) || (sign == ':' && start + 1 == caret) {
            return None;
        }
        let token = &before[start..];
        (token.chars().count() <= 128).then(|| Self { start, token: token.to_owned() })
    }

    pub fn insertion(&self, value: &str, choice: &str) -> (std::ops::Range<usize>, String) {
        let mut end = self.start + self.token.len();
        let emoji = self.token.starts_with(':');
        if emoji && value[end..].starts_with(':') {
            end += 1;
        }
        let mut insert = choice.to_string();
        if !emoji && !value[end..].starts_with(char::is_whitespace) {
            insert.push(' ');
        }
        (value[..self.start].encode_utf16().count()..value[..end].encode_utf16().count(), insert)
    }
}

#[derive(Default)]
pub struct Suggestions {
    seq: u64,
    prefix: String,
    pub rows: Vec<Choice>,
}

pub struct Choice {
    pub text: String,
    pub detail: String,
    pub user: Option<i64>,
}

impl Session {
    pub fn suggest(&mut self, query: Option<&Query>) {
        self.suggestions = Suggestions { seq: self.suggestions.seq + 1, ..Default::default() };
        let chat = self.history.chat;
        let Some(d) = self.dialogs.get(&chat) else { return };
        let Some(query) = query.filter(|_| self.stage == Stage::Ready && self.can_write()) else { return };
        let prefix = &query.token[1..];
        self.suggestions.prefix = prefix.to_lowercase();
        let extra = json!({"kind":"suggest","seq":self.suggestions.seq,"chat":chat,"topic":self.history.topic});
        let peer = d.peer_id.unwrap_or(0);
        let mut request = match query.token.as_bytes()[0] {
            b'@' => {
                if query.start == 0 {
                    self.requests.push(json!({"@type":"getTopChats","category":{"@type":"topChatCategoryInlineBots"},
                        "limit":20,"@extra":extra}));
                }
                if d.private || d.channel { return; }
                json!({"@type":"searchChatMembers","chat_id":chat,"query":prefix,"limit":50,
                    "filter":{"@type":"chatMembersFilterMention","topic_id":self.place()}})
            }
            b'/' if d.private && self.presence(peer) == Presence::Bot =>
                json!({"@type":"getUserFullInfo","user_id":peer}),
            b'/' if d.private || d.channel => return,
            b'/' if d.supergroup => json!({"@type":"getSupergroupFullInfo","supergroup_id":peer}),
            b'/' => json!({"@type":"getBasicGroupFullInfo","basic_group_id":peer}),
            b':' => json!({"@type":"searchEmojis","text":prefix,"input_language_codes":["ru","en"]}),
            b'#' => json!({"@type":"searchHashtags","prefix":prefix,"limit":50}),
            _ => return,
        };
        request["@extra"] = extra;
        self.requests.push(request);
    }

    pub(super) fn suggest_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let s = &mut self.suggestions;
        if extra["seq"] != s.seq || extra["chat"] != self.history.chat || extra["topic"] != self.history.topic {
            return;
        }
        let values = |key: &str| event[key].as_array().into_iter().flatten();
        let prefix = &s.prefix;
        let mut rows = Vec::new();
        match text(&event["@type"]) {
            "chats" | "chatMembers" => {
                let inline = event["@type"] == "chats";
                let users = values("chat_ids").filter_map(|id| self.dialogs.get(&number(id))?.peer_id)
                    .chain(values("members").filter_map(|m| m["member_id"]["user_id"].as_i64()));
                for id in users {
                    let Some(name) = self.usernames.get(&id) else { continue };
                    if name.is_empty() || name.eq_ignore_ascii_case(prefix)
                        || (inline && !name.to_lowercase().starts_with(prefix)) {
                        continue;
                    }
                    rows.push(Choice { text: format!("@{name}"), user: Some(id),
                        detail: self.users.get(&id).cloned().unwrap_or_default() });
                }
                if inline {
                    rows.append(&mut s.rows);
                }
            }
            "supergroupFullInfo" | "basicGroupFullInfo" | "userFullInfo" => {
                let private = event["@type"] == "userFullInfo";
                for info in values("bot_commands").chain(event.get("bot_info")) {
                    let id = if private { self.history.chat } else { number(&info["bot_user_id"]) };
                    let username = self.usernames.get(&id);
                    for command in info["commands"].as_array().into_iter().flatten() {
                        let name = text(&command["command"]);
                        if name.is_empty() { continue; }
                        let mut label = format!("/{name}");
                        if (!private || prefix.contains('@')) && let Some(user) = username {
                            label.push('@');
                            label.push_str(user);
                        }
                        if label[1..].to_lowercase().starts_with(prefix) {
                            rows.push(Choice { text: label, detail: text(&command["description"]).into(), user: Some(id) });
                        }
                    }
                }
            }
            "hashtags" | "emojis" => {
                let tags = event["@type"] == "hashtags";
                for value in values(if tags { "hashtags" } else { "emojis" }).filter_map(Value::as_str) {
                    if value.is_empty() || (tags && value.to_lowercase() == *prefix) { continue; }
                    rows.push(Choice { text: if tags { format!("#{value}") } else { value.into() },
                        detail: String::new(), user: None });
                }
            }
            _ => return,
        }
        let mut seen = std::collections::HashSet::new();
        s.rows.extend(rows);
        s.rows.retain(|row| seen.insert(row.text.clone()));
    }
}

#[test]
fn utf16_range_and_boundaries() {
    let parse = |s: &str| Query::parse(s, s.len());
    assert!(parse("a@b").is_none() && parse("https:").is_none() && parse("a/b").is_none());
    assert_eq!(parse("/help@bo").unwrap().token, "/help@bo");
    let q = parse("🐱 #кот").unwrap();
    assert_eq!(q.insertion("🐱 #кот", "#котик"), (3..7, "#котик ".into()));
    assert_eq!(parse(":cat").unwrap().insertion(":cat:", "🐱"), (0..5, "🐱".into()));
}

#[test]
fn stale_and_anonymous_mentions_are_ignored() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":-5,"type":{"supergroup_id":5}}}));
    s.history.chat = -5;
    s.usernames.insert(7, "seven".into());
    let mut ask = |token: &str| {
        s.suggest(Query::parse(token, token.len()).as_ref());
        s.take_requests().pop().unwrap()
    };
    let old = ask(":cat");
    let new = ask("@se");
    assert_eq!(new["filter"]["@type"], "chatMembersFilterMention");
    s.apply(&json!({"@type":"chatMembers","@extra":new["@extra"],
        "members":[{"member_id":{"user_id":6}},{"member_id":{"user_id":7}}]}));
    s.apply(&json!({"@type":"emojis","@extra":old["@extra"],"emojis":["🐱"]}));
    assert_eq!(s.suggestions.rows.len(), 1);
    assert_eq!(s.suggestions.rows[0].text, "@seven");
    s.suggest(Query::parse("/he",3).as_ref());
    let req = s.take_requests().pop().unwrap();
    assert_eq!(req["@type"], "getSupergroupFullInfo");
    s.apply(&json!({"@type":"supergroupFullInfo","@extra":req["@extra"],
        "bot_commands":[{"bot_user_id":7,"commands":[{"command":"help"},{"command":"start"}]}]}));
    assert_eq!(s.suggestions.rows[0].text, "/help@seven");
}

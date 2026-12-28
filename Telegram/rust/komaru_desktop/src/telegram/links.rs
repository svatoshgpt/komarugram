//! Links to chats and buttons of bots.

use super::*;

/// What a bot has answered to a button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    /// It is shown until it is closed.
    pub alert: bool,
    pub url: String,
}

/// A public name and a post of a link to Telegram.
pub fn username(link: &str) -> Option<(&str, Option<i64>)> {
    const OTHER: [&str; 21] = [
        "joinchat", "addstickers", "addemoji", "addtheme", "addlist", "share", "proxy", "socks", "login",
        "confirmphone", "setlanguage", "giftcode", "boost", "invoice", "contact", "nft", "call", "iv", "bg",
        "stars", "auction",
    ];
    let lower = link.to_ascii_lowercase();
    let start = ["https://t.me/", "http://t.me/", "https://telegram.me/", "http://telegram.me/"]
        .into_iter()
        .find(|start| lower.starts_with(start))?;
    let rest = &link[start.len()..];
    // Links with something more are for the browser.
    if rest.contains(['?', '#']) {
        return None;
    }
    let mut parts = rest.trim_end_matches('/').split('/');
    let name = parts.next()?;
    let good = (4..=32).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !OTHER.contains(&name.to_ascii_lowercase().as_str());
    let post = match parts.next() {
        Some(post) => Some(post.parse::<i64>().ok().filter(|post| (1..1 << 40).contains(post))?),
        None => None,
    };
    (good && parts.next().is_none()).then_some((name, post))
}

impl Session {
    pub fn open_username(&mut self, name: &str, post: Option<i64>) {
        if self.stage == Stage::Ready {
            self.requests.push(json!({"@type":"searchPublicChat","username":name,
                "@extra":{"kind":"username","post":post}}));
        }
    }

    pub(super) fn username_reply(&mut self, event: &Value) {
        let id = number(&event["id"]);
        if event["@type"] == "error" || !self.dialogs.contains_key(&id) {
            self.account.notice = Some(["Такого чата нет", "There is no such chat"]);
            return;
        }
        // Numbers of the server are in the upper bits.
        let post = event["@extra"]["post"].as_i64().map(|post| post << 20);
        self.opened = Some((id, post));
    }

    /// Presses a button that is answered by its bot.
    pub fn press(&mut self, message: i64, row: usize, column: usize) {
        let chat = self.history.chat;
        let button = self.history.rows.get(&message).and_then(|m| m.buttons.get(row)?.get(column));
        let Some((_, Press::Callback(data))) = button else {
            return;
        };
        let data = data.clone();
        if self.stage != Stage::Ready || message <= 0 || !self.pressed.insert((message, row, column)) {
            return;
        }
        self.requests.push(json!({"@type":"getCallbackQueryAnswer","chat_id":chat,"message_id":message,
            "payload":{"@type":"callbackQueryPayloadData","data":data},
            "@extra":{"kind":"button","chat":chat,"message":message,"row":row,"column":column}}));
    }

    pub(super) fn button_reply(&mut self, event: &Value) {
        let extra = &event["@extra"];
        let place = |name: &str| usize::try_from(number(&extra[name])).unwrap_or(0);
        self.pressed.remove(&(number(&extra["message"]), place("row"), place("column")));
        if extra["chat"] != self.history.chat {
            return;
        }
        if event["@type"] == "error" {
            self.account.notice = Some(["Бот не ответил", "The bot did not answer"]);
            return;
        }
        let answer = Answer {
            text: text(&event["text"]).to_owned(),
            alert: event["show_alert"] == true,
            url: text(&event["url"]).to_owned(),
        };
        if !answer.text.is_empty() || !answer.url.is_empty() {
            self.bot_answer = Some(answer);
        }
    }
}

#[test]
fn links_to_chats_are_told_from_others() {
    assert_eq!(username("https://t.me/komaru"), Some(("komaru", None)));
    assert_eq!(username("https://T.me/komaru/15"), Some(("komaru", Some(15))));
    for other in [
        "https://t.me/+abcdef", "https://t.me/joinchat/abc", "https://t.me/c/1/2", "https://t.me/komaru?start=1",
        "https://example.com/komaru", "https://t.me/s/komaru", "https://t.me/proxy", "https://t.me/komaru/1/2",
        "https://t.me/", "https://t.me/komaru/abc",
    ] {
        assert_eq!(username(other), None, "{other}");
    }
}

#[test]
fn buttons_wait_for_their_bot() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":7,"title":"Бот","type":{"user_id":7}}}));
    s.select(7);
    s.apply(&json!({"@type":"updateNewMessage","message":{"id":3,"chat_id":7,"content":{"@type":"messageText",
        "text":{"text":"а"}},"reply_markup":{"@type":"replyMarkupInlineKeyboard","rows":[[
            {"text":"Да","type":{"@type":"inlineKeyboardButtonTypeCallback","data":"AQI="}}]]}}}));
    s.take_requests();
    s.press(3, 0, 0);
    s.press(3, 0, 0);
    s.press(3, 1, 0);
    let requests = s.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["payload"]["data"], "AQI=");
    s.apply(&json!({"@type":"callbackQueryAnswer","@extra":requests[0]["@extra"],"text":"Готово","show_alert":true}));
    assert!(s.pressed.is_empty() && s.bot_answer.as_ref().unwrap().alert);
    s.apply(&json!({"@type":"updateMessageEdited","chat_id":7,"message_id":3,"edit_date":5}));
    assert!(s.history.rows[&3].buttons.is_empty() && s.history.rows[&3].edited);
}

#[test]
fn folders_have_their_own_lists() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    for (id, place) in [(7, 5), (8, 6)] {
        s.apply(&json!({"@type":"updateNewChat","chat":{"id":id,"title":"Чат","type":{"user_id":id},"unread_count":id - 7,
            "positions":[{"list":{"@type":"chatListMain"},"order":"9"},
                {"list":{"@type":"chatListFolder","chat_folder_id":place},"order":"3","is_pinned":true}]}}));
    }
    s.apply(&json!({"@type":"updateChatFolders","main_chat_list_position":1,"chat_folders":[
        {"id":5,"name":{"text":{"text":"A"}},"icon":{"name":"Cat"}},{"id":6,"name":{"text":{"text":"B"}}}]}));
    assert_eq!(s.folders(), [5, MAIN, 6]);
    let requests = s.take_requests();
    assert_eq!(requests.iter().filter(|r| r["@type"] == "loadChats").count(), 2);
    assert_eq!(s.order.len(), 2);
    s.open_folder_list(6);
    s.take_requests();
    assert_eq!((s.order.as_slice(), s.list_unread(6), s.list_unread(5)), (&[8][..], (1, false), (0, true)));
    assert!(s.dialogs[&8].pinned(6) && !s.dialogs[&8].pinned(MAIN));
    s.apply(&json!({"@type":"updateChatFolders","chat_folders":[]}));
    s.take_requests();
    assert_eq!((s.list(), s.order.len()), (MAIN, 2));
}

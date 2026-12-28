use super::original::{color, elided, line};
use super::*;
use komaru_desktop::telegram::{Peer, suggest::Query};
use komaru_style as st;

#[derive(Default)]
pub(super) struct List {
    query: Option<(i64, i64, Query)>,
    index: usize,
    dismissed: bool,
    scroll: gpui::ScrollHandle,
}

impl LiveWindow {
    fn current_query(&self) -> Option<(i64, i64, Query)> {
        if !self.message_field() || !self.editable() || self.editor.composing()
            || !self.editor.selection().is_empty() || self.popup.is_some() || self.settings
            || self.session.history.chat == 0 {
            return None;
        }
        let query = Query::parse(&self.editor.value, self.editor.caret)?;
        Some((self.session.history.chat, self.session.history.topic, query))
    }

    pub(super) fn sync_suggest(&mut self, cx: &mut Context<Self>) {
        let query = self.current_query();
        if self.suggest.query == query { return; }
        self.suggest = List { query, ..Default::default() };
        self.session.suggest(self.suggest.query.as_ref().map(|(_, _, query)| query));
        self.flush_requests(cx);
    }

    fn choose_suggestion(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(current) = self.current_query() else { return };
        if self.suggest.query.as_ref() != Some(&current) || self.suggest.dismissed { return; }
        let Some(row) = self.session.suggestions.rows.get(index) else { return };
        let (range, text) = current.2.insertion(&self.editor.value, &row.text);
        self.editor.replace(Some(range), &text, false);
        self.suggest.dismissed = true;
        self.draft_changed(cx);
        self.calculate(false, cx);
        cx.notify();
    }

    pub(super) fn suggest_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let len = self.session.suggestions.rows.len();
        if len == 0 || self.suggest.dismissed || self.suggest.query.is_none()
            || self.suggest.query != self.current_query() {
            return false;
        }
        let emoji = self.suggest.query.as_ref().is_some_and(|q| q.2.token.starts_with(':'));
        let i = self.suggest.index;
        match key.key.as_str() {
            "up" | "down" | "left" | "right" if emoji || matches!(key.key.as_str(), "up" | "down") => {
                let step = if matches!(key.key.as_str(), "left" | "up") { len - 1 } else { 1 };
                self.suggest.index = (i + step) % len;
                self.suggest.scroll.scroll_to_item(self.suggest.index);
            }
            "enter" | "tab" => self.choose_suggestion(i, cx),
            "escape" => self.suggest.dismissed = true,
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn suggestion_list(&self, cx: &mut Context<Self>) -> Option<Div> {
        let rows = &self.session.suggestions.rows;
        let (_, _, q) = self.suggest.query.as_ref()?;
        if self.suggest.dismissed || rows.is_empty() { return None; }
        let emoji = q.token.starts_with(':');
        let pad = st::mentionPadding;
        let style = st::defaultEmojiSuggestions;
        let list = div().id("suggestions").occlude().flex().track_scroll(&self.suggest.scroll)
            .when(emoji, |s| s.overflow_x_scroll().bg(color(style.bg))
                .max_w(px(st::emojiSuggestionsScrolledWidth)).rounded(px(st::roundRadiusSmall)))
            .when(!emoji, |s| s.flex_col().overflow_y_scroll().bg(color(st::mentionBg))
                .max_h(px(st::mentionHeight * 4.5)).w_full())
            .children(rows.iter().enumerate().map(|(i, row)| {
                let over = color(if emoji { style.overBg } else { st::mentionBgOver });
                let button = div().id(("suggest", i)).flex().items_center().flex_shrink_0().cursor_pointer()
                    .when(self.suggest.index == i, |s| s.bg(over)).hover(move |s| s.bg(over))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.focus.focus(window);
                        v.choose_suggestion(i, cx);
                    }));
                if emoji {
                    return button.size(px(st::emojiSuggestionSize)).justify_center()
                        .child(emoji::view(&row.text, st::emojiSize * 4. / 3.));
                }
                let mention = q.token.starts_with('@');
                button.h(px(st::mentionHeight)).pl(px(pad.left)).pr(px(pad.right)).gap(px(pad.left))
                    .when_some(row.user, |s, id| s.child(self.userpic(Peer::User(id), st::mentionPhotoSize)))
                    .child(line(st::semiboldFont).flex().min_w_0().text_color(color(st::mentionNameFg))
                        .child(elided(if mention { row.detail.clone() } else { row.text.clone() })))
                    .child(line(st::mentionFont).flex().min_w_0().text_color(color(if mention {
                        st::mentionFgActive
                    } else { st::mentionFg })).child(elided(if mention { row.text.clone() } else { row.detail.clone() })))
            }));
        Some(div().flex().flex_shrink_0().when(emoji, |s| s.pl(px(st::historyAttach.width))).child(list))
    }

    pub(super) fn check_suggestions(&mut self, cx: &mut Context<Self>) {
        let key = |s| gpui::Keystroke::parse(s).unwrap();
        self.demo_suggest("mention");
        assert!(self.suggest_key(&key("down"), cx));
        assert!(self.suggest_key(&key("enter"), cx));
        assert_eq!(self.editor.value, "Привет, @petr ");
        assert!(self.session.take_requests().iter().all(|r| r["@type"] != "sendMessage"));
        self.demo_suggest("emoji");
        assert!(self.suggest_key(&key("right"), cx));
        assert!(self.suggest_key(&key("tab"), cx));
        assert_eq!(self.editor.value, "😺");
        self.demo_suggest("hashtag");
        assert!(self.suggest_key(&key("escape"), cx));
        assert!(!self.suggest_key(&key("enter"), cx));
        assert_eq!(self.editor.value, "#ра");
        self.editor = Default::default();
        self.draft_changed(cx);
        self.sync_suggest(cx);
    }

    pub(super) fn demo_suggest(&mut self, kind: &str) {
        use serde_json::json;
        for (id, name, username) in [(501, "Анна Смирнова", "anna"), (502, "Пётр", "petr"), (503, "Гемка", "gem_bot")] {
            self.session.apply(&json!({"@type":"updateUser","user":{"id":id,"first_name":name,
                "usernames":{"active_usernames":[username]}}}));
        }
        let (token, mut event) = match kind {
            "command" => ("/", json!({"@type":"supergroupFullInfo","bot_commands":[{"bot_user_id":503,
                "commands":[{"command":"help","description":"Справка"},{"command":"start","description":"Начать"}]}]})),
            "emoji" => (":кот", json!({"@type":"emojis","emojis":["🐱","😺","😻","🐈","😸","😽","😼"]})),
            "hashtag" => ("#ра", json!({"@type":"hashtags","hashtags":["работа","разработка","расписание"]})),
            _ => ("Привет, @", json!({"@type":"chatMembers","members":[{"member_id":{"user_id":501}},
                {"member_id":{"user_id":502}},{"member_id":{"user_id":503}}]})),
        };
        self.editor = Editor::from_text(token);
        self.suggest = List { query: self.current_query(), ..Default::default() };
        self.session.suggest(self.suggest.query.as_ref().map(|q| &q.2));
        if let Some(request) = self.session.take_requests().pop() {
            event["@extra"] = request["@extra"].clone();
            self.session.apply(&event);
        }
    }
}

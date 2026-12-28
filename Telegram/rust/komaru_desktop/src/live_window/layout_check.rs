use super::*;
use serde_json::json;

const GIFT_FILE: i64 = 8400;
const GIFT_EMOJI: [&str; 12] = ["🧸", "🔮", "🍀", "🌙", "🎁", "🎩", "🎄", "🐱", "🎂", "💎", "🍓", "⭐"];

fn gift_fixture(n: usize) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("komaru-gift-emoji-{n}.png"))
}

/// Moving stickers are taken from a folder when it is given.
fn moving_stickers() -> Vec<std::path::PathBuf> {
    let Some(folder) = std::env::var_os("KOMARU_STICKERS") else { return vec![] };
    let mut files: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path()).collect();
    files.sort();
    files
}

pub(super) fn sticker_format() -> serde_json::Value {
    let kind = match moving_stickers().first().and_then(|file| file.extension()?.to_str()) {
        Some("webm") => "stickerFormatWebm",
        Some(_) => "stickerFormatTgs",
        None => "stickerFormatWebp",
    };
    json!({"@type":kind})
}

fn gift_sticker(id: i64) -> serde_json::Value {
    json!({"@type":"sticker","width":512,"height":512,"format":sticker_format(),
        "sticker":{"id":GIFT_FILE + id,"size":1000},
        "full_type":{"@type":"stickerFullTypeCustomEmoji","custom_emoji_id":(900 + id).to_string()}})
}

/// What the server could answer about the settings.
fn account_reply(request: &serde_json::Value) -> serde_json::Value {
    let now = visuals::unix_now();
    let rule = |kind: &str| json!({"@type":format!("userPrivacySettingRule{kind}")});
    match request["@type"].as_str().unwrap_or_default() {
        "getUserPrivacySettingRules" => match request["setting"]["@type"].as_str() {
            Some("userPrivacySettingShowPhoneNumber") => json!({"rules":[
                {"@type":"userPrivacySettingRuleAllowUsers","user_ids":[102, 104]},
                rule("RestrictAll")]}),
            Some("userPrivacySettingAllowCalls") => json!({"rules":[rule("AllowContacts"), rule("RestrictAll")]}),
            _ => json!({"rules":[rule("AllowAll")]}),
        },
        "getActiveSessions" => json!({"sessions":[
            {"id":"1","is_current":true,"device_model":"Мой компьютер","application_name":"KomaruGram Desktop",
                "application_version":"1.3","ip_address":"192.0.2.1","location":"Москва","last_active_date":now},
            {"id":"2","device_model":"Pixel 9","application_name":"Telegram Android","application_version":"12.2",
                "ip_address":"192.0.2.2","location":"Москва","last_active_date":now - 5000},
            {"id":"3","device_model":"Chrome 143","application_name":"Telegram Web","application_version":"2.2 K",
                "ip_address":"192.0.2.3","location":"Казань","last_active_date":now - 400_000}]}),
        "getPasswordState" => json!({"has_password":true,"password_hint":"кот"}),
        "getBlockedMessageSenders" => json!({"total_count":1,"senders":[{"user_id":106}]}),
        "getAccountTtl" => json!({"days":548}),
        "getDefaultMessageAutoDeleteTime" => json!({"time":0}),
        "getArchiveChatListSettings" => json!({"archive_and_mute_new_chats_from_unknown_users":true}),
        "getNewChatPrivacySettings" => json!({"allow_new_chats_from_unknown_users":true}),
        "getConnectedWebsites" => json!({"websites":[
            {"id":"5","domain_name":"example.com","browser":"Chrome","platform":"Windows","location":"Москва"}]}),
        "getRecommendedChatFolders" => json!({"chat_folders":[
            {"description":"Непрочитанные чаты","folder":{"name":{"text":{"text":"Новые"}}}}]}),
        "getScopeNotificationSettings" => json!({"mute_for":0,"show_preview":true}),
        "getStorageStatistics" => json!({"by_chat":[{"by_file_type":[
            {"file_type":{"@type":"fileTypeVideo"},"size":734_003_200},
            {"file_type":{"@type":"fileTypePhoto"},"size":88_080_384},
            {"file_type":{"@type":"fileTypeThumbnail"},"size":5_300_000}]}]}),
        "getStarTransactions" => json!({"star_amount":{"star_count":250},"transactions":[
            {"star_amount":{"star_count":500},"date":now - 90_000},
            {"star_amount":{"star_count":-250},"date":now - 80_000}]}),
        "getUserFullInfo" => json!({"bio":{"text":"Люблю котов"},"birthdate":{"day":24,"month":12}}),
        "getChatFolder" => json!({"name":{"text":{"text":"Работа"}},"include_groups":true,
            "included_chat_ids":[103],"exclude_muted":true}),
        _ => json!({"@type":"ok"}),
    }
}

impl LiveWindow {
    fn fill_account(&mut self) {
        self.session.apply(&json!({"@type":"updateChatFolders","main_chat_list_position":0,"chat_folders":[
            {"id":2,"name":{"text":{"text":"Работа"}},"icon":{"name":"Work"}},
            {"id":3,"name":{"text":{"text":"Личное"}},"icon":{"name":"Private"}},
            {"id":4,"name":{"text":{"text":"Каналы и новости"}},"icon":{"name":"Channels"}}]}));
        self.session.take_requests();
        for part in ["privacy", "recommended", "scopes", "me", "storage", "stars", "features"] {
            self.session.load_account(part);
        }
        for request in self.session.take_requests() {
            let mut reply = account_reply(&request);
            reply["@extra"] = request["@extra"].clone();
            self.session.apply(&reply);
        }
        self.device_names = Some([
            vec!["Микрофон (USB)".into()],
            vec!["Наушники (USB)".into(), "Динамики".into()],
            vec!["Веб-камера".into()],
        ]);
    }

    /// Every section and every box can be shown in both languages.
    fn settings_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for filled in [false, true] {
            if filled {
                self.fill_account();
            }
            for english in [false, true] {
                self.preferences.english = english;
                self.open_settings(cx);
                for section in settings::Section::ALL {
                    self.show_section(section, cx);
                    assert!(self.settings_layer(window, cx).is_some());
                }
                self.close_settings(cx);
                assert!(self.settings_layer(window, cx).is_none());
            }
        }
        self.preferences.english = false;
        let before = self.editor.value.clone();
        self.open_settings(cx);
        self.show_section(settings::Section::Search, cx);
        self.insert_field_text(None, "залго");
        assert_eq!(self.editor.value, "залго");
        self.settings_back(cx);
        assert_eq!((self.section, &self.editor.value), (settings::Section::Main, &before));
        // Two fields of the box keep their values.
        self.show_section(settings::Section::Profile, cx);
        let saved = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
        let answer = saved.clone();
        let popup = popups::Popup {
            body: popups::Body::Form {
                labels: vec!["a".into(), "b".into()],
                values: vec!["1".into(), "2".into()],
                active: 0,
                secret: false,
            },
            ok: Some((
                "ok".into(),
                std::rc::Rc::new(move |_, new, _| {
                    *answer.borrow_mut() = new.values;
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
        self.insert_field_text(None, "1");
        self.next_field(false, cx);
        self.insert_field_text(None, "2");
        self.submit(cx);
        assert_eq!(*saved.borrow(), ["11", "22"]);
        assert!(self.popup.is_none() && self.field.is_none());
        assert_eq!(self.editor.value, before);
        self.choose_chats("a", vec![45], false, |v, ids, _| v.lists.shadow = ids, cx);
        assert!(self.settings_layer(window, cx).is_some());
        self.accept_popup(cx);
        assert_eq!(std::mem::take(&mut self.lists.shadow), [45]);
        self.close_settings(cx);
    }

    pub fn shortcut_check(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Editor::check_selection();
        original::check();
        themes::check();
        popups::check();
        intro::check();
        top_bar::check();
        message::check();
        selecting::check();
        calendar::check();
        selector::check();
        emoji::check();
        settings_account::check();
        settings_komaru::check();
        my_profile::check();
        profile::check();
        scrollbar::check();
        my_gifts::check();
        story_post::check();
        viewer::check_order();
        spoiler::check_media();
        let mut v = Self::layout_check(window, cx, false, false);
        v.session
            .apply(&json!({"@type":"updateOption","name":"my_id","value":{"value":"45"}}));
        for (binding, expected) in [
            ("alt-down", 45),
            ("alt-up", -10),
            ("ctrl-pagedown", 45),
            ("ctrl-pageup", -10),
            ("ctrl-alt-end", 45),
            ("ctrl-alt-home", -10),
            ("ctrl-0", 45),
            ("ctrl-1", -10),
        ] {
            assert!(v.desktop_shortcut(&gpui::Keystroke::parse(binding).unwrap(), cx));
            assert_eq!(v.session.history.chat, expected, "{binding}");
        }
        let tab = gpui::Keystroke::parse("ctrl-tab").unwrap();
        assert!(v.desktop_shortcut(&tab, cx));
        assert_eq!(v.session.history.chat, -10);
        assert!(v.desktop_shortcut(&gpui::Keystroke::parse("escape").unwrap(), cx));
        assert!(v.switching.is_none());
        assert_eq!(v.session.history.chat, -10);
        assert!(v.desktop_shortcut(&tab, cx));
        v.finish_switch(true, cx);
        assert_eq!(v.session.history.chat, 45);
        assert!(v.desktop_shortcut(&gpui::Keystroke::parse("ctrl-shift-tab").unwrap(), cx));
        v.finish_switch(true, cx);
        assert_eq!(v.session.history.chat, -10);
        for binding in ["ctrl-shift-f", "ctrl-shift-а"] {
            assert!(v.desktop_shortcut(&gpui::Keystroke::parse(binding).unwrap(), cx));
            assert!(v.search_mode && v.in_chat_search);
            v.toggle_search(cx);
            assert!(!v.in_chat_search);
        }
        for binding in ["ctrl-f", "ctrl-а"] {
            assert!(v.desktop_shortcut(&gpui::Keystroke::parse(binding).unwrap(), cx));
            assert!(v.search_mode);
            v.toggle_search(cx);
        }
        v.check_suggestions(cx);
        v.edit_check(cx);
        v.settings_check(window, cx);
        v.check_agents(cx);
        assert!(v.desktop_shortcut(&gpui::Keystroke::parse("ctrl-9").unwrap(), cx));
        assert!(v.session.archived);
        assert!(v.desktop_shortcut(&tab, cx));
        v
    }

    fn open_checked_menu(&mut self, id: i64) {
        assert!(self.session.open_message_menu(id));
        let request = self.session.take_requests().pop().unwrap();
        self.session.apply(
            &json!({"@type":"messageProperties","@extra":request["@extra"],
            "can_be_edited":true,"can_be_saved":true,"can_be_deleted_only_for_self":true,
            "can_be_deleted_for_all_users":true}),
        );
    }

    fn edit_check(&mut self, cx: &mut Context<Self>) {
        let original = "Проверка переноса текста и времени сообщения";
        self.session.apply(
            &json!({"@type":"updateNewMessage","message":{"id":2,"chat_id":-10,
            "is_outgoing":true,"content":{"@type":"messageText","text":{"text":original}}}}),
        );
        self.editor = Editor::from_text("черновик");
        self.draft_changed(cx);
        for action in 0..5 {
            self.open_checked_menu(2);
            self.begin_edit(cx);
            assert!(self.session.editing.is_some());
            assert_eq!(self.editor.value, original);
            self.editor = Editor::from_text("новый текст");
            self.draft_changed(cx);
            assert_eq!(self.session.draft().unwrap().text, "черновик");
            match action {
                0 => self.cancel_edit(cx),
                1 => {
                    self.toggle_search(cx);
                    self.toggle_search(cx);
                }
                2 => {
                    self.set_reply(Some(1), cx);
                    self.set_reply(None, cx);
                }
                3 => {
                    self.session.save_edit("новый текст");
                    let extra = self.session.take_requests().pop().unwrap()["@extra"].clone();
                    self.apply_events(
                        std::iter::once(Ok(json!({"@type":"error","code":400,"@extra":extra}))),
                        cx,
                    );
                    assert_eq!(self.editor.value, "новый текст");
                    self.session.save_edit("новый текст");
                    let extra = self.session.take_requests().pop().unwrap()["@extra"].clone();
                    self.apply_events(
                        std::iter::once(Ok(json!({"@type":"message","@extra":extra}))),
                        cx,
                    );
                }
                _ => self.apply_events(
                    std::iter::once(Ok(json!({"@type":"updateDeleteMessages","chat_id":-10,
                        "message_ids":[2],"is_permanent":true,"from_cache":false}))),
                    cx,
                ),
            }
            assert!(self.session.editing.is_none());
            assert_eq!(self.editor.value, "черновик", "action {action}");
        }
    }

    pub fn proxy_check(window: &mut Window, cx: &mut Context<Self>, ready: bool) -> Self {
        let mut v = if ready {
            Self::layout_check(window, cx, false, false)
        } else {
            Self::country_check(window, cx, false)
        };
        let before = "черновик";
        v.editor = Editor::from_text(before);
        v.open_proxies(cx);
        v.fill_proxies(cx);
        v.check_proxies(cx);
        assert_eq!(v.editor.value, before);
        v
    }

    /// Proxies that are not real.
    fn fill_proxies(&mut self, cx: &mut Context<Self>) {
        self.session.load_proxies();
        let request = self.session.take_requests().pop().unwrap();
        self.session.apply(&json!({"@type":"addedProxies","@extra":request["@extra"],"proxies":[
            {"id":1,"is_enabled":false,"last_used_date":5,"comment":"","proxy":{"server":"очень-длинный-адрес-прокси.example.com",
                "port":1080,"type":{"@type":"proxyTypeSocks5","username":"","password":""}}},
            {"id":2,"is_enabled":false,"comment":"","proxy":{"server":"proxy.example.com",
                "port":8080,"type":{"@type":"proxyTypeHttp","username":"","password":""}}},
            {"id":3,"is_enabled":true,"last_used_date":9,"comment":"","proxy":{"server":"127.0.0.1","port":666,
                "type":{"@type":"proxyTypeMtproto","secret":"8561944064fc730cbfa4473562d8ec59"}}},
            {"id":4,"is_enabled":false,"comment":"KomaruGram WebSocket","proxy":{"server":"127.0.0.1","port":1,
                "type":{"@type":"proxyTypeMtproto","secret":"dd8561944064fc730cbfa4473562d8ec59"}}}
        ]}));
        for request in self.session.take_requests() {
            if request["@extra"]["proxy"] == 1 {
                self.session.apply(&json!({"@type":"seconds","seconds":0.0744,"@extra":request["@extra"]}));
            }
        }
        self.session.apply(&json!({"@type":"updateConnectionState","state":{"@type":"connectionStateReady"}}));
        self.refresh(cx);
    }

    fn preview_login(&mut self, step: &str, cx: &mut Context<Self>) {
        self.session = Session::default();
        let state = match step {
            "phone" => json!({"@type":"authorizationStateWaitPhoneNumber"}),
            "code" => json!({"@type":"authorizationStateWaitCode","code_info":{"phone_number":"7 900 000 0000",
                "type":{"@type":"authenticationCodeTypeTelegramMessage","length":5},"next_type":{},"timeout":0}}),
            "password" => json!({"@type":"authorizationStateWaitPassword","password_hint":"кот"}),
            "wait" => {
                self.session.qr_pending = true;
                json!({"@type":"authorizationStateWaitPhoneNumber"})
            }
            _ => json!({"@type":"authorizationStateWaitOtherDeviceConfirmation",
                "link":"tg://login?token=AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA"}),
        };
        self.session.apply(&json!({"@type":"updateAuthorizationState","authorization_state":state}));
        self.session.qr_pending = step == "wait";
        self.session.apply(&json!({"@type":"countries","@extra":{"kind":"countries"},"countries":[
            {"country_code":"RU","name":"Russian Federation","calling_codes":["7"]}
        ]}));
        self.session.country = Some("RU".into());
        self.fill_proxies(cx);
        self.sync_intro(cx);
        if step == "phone" {
            self.insert_field_text(None, "900 000 0000");
        } else if step == "code" {
            self.editor = Editor::from_text("123");
        }
        self.refresh(cx);
    }

    pub fn country_check(window: &mut Window, cx: &mut Context<Self>, picker: bool) -> Self {
        let mut v = Self::workspace(
            window,
            cx,
            None,
            Install::default(),
            false,
            Default::default(),
        );
        v.session.apply(&json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateWaitPhoneNumber"}}));
        v.session.apply(
            &json!({"@type":"countries","@extra":{"kind":"countries"},"countries":[
                {"country_code":"RU","name":"Russia","calling_codes":["7"]},
                {"country_code":"KZ","name":"Kazakhstan","calling_codes":["7"]}
            ]}),
        );
        v.check_phone(cx);
        v.saved_phone = Some(std::mem::take(&mut v.editor));
        v.editor = Editor::from_text("+7");
        if !picker {
            v.back(cx);
            assert_eq!(v.editor.value, "701 000 0000");
        }
        v
    }

    pub fn layout_check(
        window: &mut Window,
        cx: &mut Context<Self>,
        profile_open: bool,
        extras: bool,
    ) -> Self {
        let mut view = Self::workspace(
            window,
            cx,
            None,
            Install::default(),
            false,
            Default::default(),
        );
        let session = &mut view.session;
        session.apply(&json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateReady"}}));
        let title = "Тест длинного имени с эмодзи и несколькими бейджами";
        session.apply(&json!({"@type":"updateUser","user":{"id":45,"first_name":title}}));
        session.apply(&json!({"@type":"updateNewChat","chat":{
            "id":-10,"title":title,"type":{"@type":"chatTypeSupergroup","supergroup_id":45},
            "positions":[{"list":{"@type":"chatListMain"},"order":"20","is_pinned":true}],
            "last_message":{"id":2,"date":1700000000,"is_outgoing":true,"content":{"@type":"messageText","text":{"text":"Проверка интерфейса"}}}
        }}));
        session.apply(&json!({"@type":"updateNewChat","chat":{
            "id":45,"title":"Тестовый чат","type":{"@type":"chatTypePrivate","user_id":45},
            "positions":[{"list":{"@type":"chatListMain"},"order":"10"}],"unread_count":123
        }}));
        session.select(-10);
        for (id, outgoing) in [(1, false), (2, true)] {
            session.apply(&json!({"@type":"updateNewMessage","message":{"id":id,"chat_id":-10,
                "sender_id":{"user_id":45},"is_outgoing":outgoing,"date":1700000000+id,
                "content":{"@type":"messageText","text":{"text":"Проверка переноса текста и времени сообщения"}}}}));
        }
        if extras {
            session.pinned = Some((1, "Тест закреплённого сообщения".into()));
            session.change_draft(komaru_desktop::telegram::Draft {
                custom: vec![],
                text: "2+2=\n3*4=".into(),
                reply: Some(1),
            });
            let animation = json!({"@type":"animation","duration":5,"width":200,"height":120,
                "animation":{"id":33},"thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":34}}});
            session.apply(&json!({"@type":"updateNewMessage","message":{"id":3,"chat_id":-10,"date":1700000003,
                "content":{"@type":"messageAnimation","animation":animation}}}));
            session.apply(
                &json!({"@type":"updateCall","call":{"id":51,"user_id":45,"is_outgoing":false,
                "state":{"@type":"callStatePending"}}}),
            );
            view.selector.tab = selector::Tab::Gifs;
            view.selector.popup = true;
            let session = &mut view.session;
            session.gifs(true);
            let request = session.take_requests().pop().unwrap();
            session.apply(&json!({"@type":"animations","@extra":request["@extra"],"animations":[animation.clone(),animation]}));
            view.menu_position = gpui::point(px(400.), px(600.));
            view.open_checked_menu(2);
            if f32::from(window.viewport_size().width) > 900. {
                view.open_settings(cx);
            }
        }
        let face = komaru_desktop::badges::Face {
            color: None,
            alpha: 255,
        };
        view.badges.developers.insert(45, face);
        view.badges.supporters.insert(45, face);
        view.profile_open = profile_open;
        view.restore_draft();
        view.calculate(false, cx);
        view.refresh(cx);
        view
    }
}

#[cfg(debug_assertions)]
impl LiveWindow {
    /// A window with made up chats, to compare it with the original.
    pub fn preview(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::layout_check(window, cx, false, false);
        let now = visuals::unix_now();
        for (i, (name, kind, text, unread, ago, out, muted, pinned)) in [
            ("Избранное", "Private", "Список покупок", 0, 600, true, false, true),
            ("KomaruGram", "Channel", "Вышла новая сборка", 3, 4000, false, false, true),
            ("Анна Смирнова", "Private", "Привет! Ты завтра будешь?", 1, 7000, false, false, false),
            ("Чат разработчиков", "Group", "Проверьте, пожалуйста, последний коммит", 1284, 9000, false, true, false),
            ("Пётр", "Private", "Хорошо, договорились", 0, 90_000, true, false, false),
            ("Новости", "Channel", "Главное за день, коротко и по делу", 57, 200_000, false, true, false),
            ("Мама", "Private", "Позвони, как освободишься", 0, 300_000, false, false, false),
            ("Очень длинное название группы, которое не помещается", "Group", "Фото", 12, 1_000_000, false, false, false),
        ]
        .into_iter()
        .enumerate()
        {
            let id = 100 + i as i64;
            let kind = if kind == "Private" {
                json!({"@type":"chatTypePrivate","user_id":id})
            } else {
                json!({"@type":"chatTypeSupergroup","supergroup_id":id,"is_channel":kind == "Channel"})
            };
            let list = json!({"@type":"chatListMain"});
            view.session.apply(&json!({"@type":"updateNewChat","chat":{
                "id":id,"title":name,"type":kind,"unread_count":unread,
                "last_read_outbox_message_id":if i == 0 { 9 } else { 0 },
                "notification_settings":{"use_default_mute_for":false,"mute_for":if muted { 9999 } else { 0 }},
                "positions":[{"list":list,"order":(1000 - i).to_string(),"is_pinned":pinned},
                    {"list":{"@type":"chatListFolder","chat_folder_id":2 + i % 3},"order":(1000 - i).to_string()}],
                "last_message":{"id":5,"date":now - ago,"is_outgoing":out,
                    "content":{"@type":"messageText","text":{"text":text}}}
            }}));
        }
        view.session.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":107,"is_forum":true,"member_count":87,
            "status":{"@type":"chatMemberStatusMember"}}}));
        view.session.apply(&json!({"@type":"updateChatViewAsTopics","chat_id":107,"view_as_topics":true}));
        view.session.load_topics(107);
        for request in view.session.take_requests() {
            if request["@type"] == "getForumTopics" {
                let topics: Vec<_> = [
                    ("Общение", 0x6FB9F0, true, 2, false), ("Сборки", 0x8EEE98, false, 0, true), ("Ошибки", 0xFB6F5F, false, 5, false),
                    ("🐱 Коты", 0xCB86DB, false, 0, false),
                ].into_iter().enumerate().map(|(i, (name, color, general, unread, closed))| json!({
                    "info":{"chat_id":107,"forum_topic_id":i + 1,"name":name,"is_general":general,"is_closed":closed,
                        "icon":{"color":color,"custom_emoji_id":"0"}},
                    "is_pinned":i == 0,"unread_count":unread,"last_message":{"id":i + 1,"date":now - 5000 * i as i64,
                        "sender_id":{"user_id":501},"content":{"@type":"messageText","text":{"text":"Последнее сообщение темы"}}}})).collect();
                view.session.apply(&json!({"@type":"forumTopics","@extra":request["@extra"],"topics":topics}));
            }
        }
        view.session.apply(&json!({"@type":"updateNewChat","chat":{
            "id":300,"unread_count":2,"title":"Старый чат, Рабочие заметки, Переезд и всякое разное","type":{"@type":"chatTypePrivate","user_id":300},
            "positions":[{"list":{"@type":"chatListArchive"},"order":"5"}]}}));
        view.session
            .apply(&json!({"@type":"updateOption","name":"my_id","value":{"value":"45"}}));
        view.session.apply(&json!({"@type":"updateUser","user":{
            "id":45,"first_name":"Комару","phone_number":"79990000000","usernames":{"active_usernames":["komaru"],"editable_username":"komaru"}}}));
        view.demo_chat(now);
        if std::env::args().any(|arg| arg == "--spoilers") {
            view.demo_spoilers(now);
        }
        if std::env::args().any(|arg| arg == "--once") {
            view.demo_once(now);
        }
        if std::env::args().any(|arg| arg == "--custom-emoji") {
            view.demo_emoji(now);
        }
        if std::env::args().any(|arg| arg == "--polls") {
            view.demo_polls(now);
        }
        if std::env::args().any(|arg| arg == "--agents") {
            view.agents.demo = true;
            view.preferences.agents = true;
            view.lists.agent_prompt = "Отвечай коротко".into();
            view.sync_agents(cx);
        }
        view.menu = std::env::args().any(|arg| arg == "--menu");
        let value = |flag: &str| std::env::args().skip_while(|arg| arg != flag).nth(1);
        if std::env::args().any(|arg| arg == "--contours") {
            let art = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/art");
            for (id, name) in [(102, "bg_initial.jpg"), (104, "ayu/default/app.png")] {
                view.session.dialogs.get_mut(&id).unwrap().photo = Some(art.join(name));
                view.session.apply(&json!({"@type":"updateUserStatus","user_id":id,
                    "status":{"@type":"userStatusOnline","expires":now+900}}));
            }
        }
        if let Some(mode) = value("--send") {
            let art = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/art");
            let paths = match mode.as_str() {
                "album" => vec![art.join("bg_initial.jpg"), art.join("icon256.png"), art.join("cocoon.webp")],
                "file" => vec![art.join("background.tgv")],
                _ => vec![art.join("themeimage.jpg")],
            };
            view.confirm_files(paths, cx);
        }
        if std::env::args().any(|a| a == "--message-menu" || a == "--reactions") {
            let chat = view.session.history.chat;
            view.session.apply(&json!({"@type":"updateNewMessage","message":{"id":29,"chat_id":chat,
                "date":now,"sender_id":{"@type":"messageSenderUser","user_id":501},
                "content":{"@type":"messageText","text":{"text":"Готово к проверке"}},
                "interaction_info":{"reactions":{"reactions":[
                    {"type":{"@type":"reactionTypeEmoji","emoji":"👍"},"total_count":3,"is_chosen":true},
                    {"type":{"@type":"reactionTypeEmoji","emoji":"🔥"},"total_count":2}]}}}}));
        }
        if std::env::args().any(|a| a == "--message-menu") {
            view.session.open_message_menu(29);
            view.menu_position = gpui::point(px(780.), px(280.));
            for request in view.session.take_requests() {
                let extra = &request["@extra"];
                match request["@type"].as_str() {
                    Some("getMessageProperties") => {
                        view.session.apply(&json!({"@type":"messageProperties","@extra":extra,
                            "can_be_saved":true,"can_be_forwarded":true,"can_be_pinned_or_unpinned":true,
                            "can_be_deleted_only_for_self":true}));
                    }
                    Some("getMessageAvailableReactions") => {
                        let reactions: Vec<_> = ["🤔","🙏","❤️","🌚","👍","👎","😁","🔥","🎉","😢","👏","💯"]
                            .iter().map(|e| json!({"type":{"@type":"reactionTypeEmoji","emoji":e}})).collect();
                        view.session.apply(&json!({"@type":"availableReactions","@extra":extra,"top_reactions":reactions}));
                    }
                    _ => {}
                }
            }
        }
        if let Some(mode) = value("--voice") {
            view.demo_voice(&mode);
        }
        if std::env::args().any(|arg| arg == "--calendar") {
            view.refresh(cx);
            view.open_calendar(now, cx);
        }
        if std::env::args().any(|arg| arg == "--share") {
            view.session.apply(&json!({"@type":"updateOption","name":"my_id","value":{"value":"100"}}));
            view.open_share(view.session.history.chat, vec![1, 2, 8], cx);
        }
        view.session.apply(&json!({"@type":"updateChatPermissions","chat_id":103,
            "permissions":{"@type":"chatPermissions","can_send_polls":true,"can_send_basic_messages":true}}));
        if std::env::args().any(|arg| arg == "--create-poll") {
            view.open_poll(true, cx);
        }
        if std::env::args().any(|arg| arg == "--create-group" || arg == "--create-channel") {
            view.session.apply(&json!({"@type":"updateOption","name":"my_id","value":{"value":"100"}}));
            view.open_creation(std::env::args().any(|arg| arg == "--create-channel"), cx);
        }
        if let Some(kind) = value("--manage") {
            let page = std::env::args().skip_while(|arg| arg != "--manage").nth(2).unwrap_or_default();
            view.demo_manage(kind == "channel", &page, cx);
        }
        if std::env::args().any(|arg| arg == "--forward-panel") {
            view.demo_forward();
        }
        if std::env::args().any(|arg| arg == "--bot-keyboard") {
            view.demo_keyboard();
        }
        if let Some(kind) = value("--suggest") {
            view.demo_suggest(&kind);
        }
        if let Some(query) = value("--search") {
            view.demo_search(&query, now);
        }
        if let Some(name) = value("--theme") {
            let theme = komaru_style::Theme::ALL.into_iter().find(|theme| format!("{theme:?}").to_lowercase() == name);
            view.preferences.choose(theme.expect("no such theme"));
            visuals::apply_theme(view.preferences);
        }
        if let Some(scale) = value("--scale") {
            view.set_ui_scale(scale.parse().expect("a number"), cx);
        }
        for (flag, tab) in [
            ("--emoji", selector::Tab::Emoji),
            ("--stickers", selector::Tab::Stickers),
            ("--gifs", selector::Tab::Gifs),
        ] {
            if std::env::args().any(|arg| arg == flag) {
                view.side_profile = true;
                view.toggle_selector(cx);
                view.selector.tab = tab;
                view.session.gifs(tab == selector::Tab::Gifs);
                view.session.load_stickers();
                view.demo_selector();
                if std::env::args().any(|arg| arg == "--packs") {
                    view.preview_packs();
                }
            }
        }
        if std::env::args().any(|arg| arg == "--proxies") {
            view.open_proxies(cx);
            view.fill_proxies(cx);
        }
        let mut args = std::env::args().skip_while(|arg| arg != "--login").skip(1);
        if let Some(step) = args.next() {
            view.preview_login(&step, cx);
        }
        view.fill_account();
        let mut args = std::env::args().skip_while(|arg| arg != "--settings").skip(1);
        if let Some(name) = args.next() {
            view.open_settings(cx);
            let section =
                settings::Section::ALL.into_iter().find(|s| format!("{s:?}").to_lowercase() == name);
            view.show_section(section.expect("no such section"), cx);
        }
        if std::env::args().any(|arg| arg == "--story-editor") {
            view.demo_profile(cx);
            view.session.load_stickers();
            view.demo_selector();
            view.demo_editor(cx);
        }
        if std::env::args().any(|arg| arg == "--mine") {
            view.demo_profile(cx);
        }
        if std::env::args().any(|arg| arg == "--peer") {
            view.demo_peer(cx);
        }
        if std::env::args().any(|arg| arg == "--music") {
            view.side_profile = true;
            view.demo_peer(cx);
            view.session.open_part(komaru_desktop::telegram::Part::Shared(komaru_desktop::telegram::Shared::Music));
            view.answer_profile(false);
            view.session.open_shared(498);
        }
        if std::env::args().any(|arg| arg == "--notifications") {
            view.preview_notifications(cx);
        }
        if std::env::args().any(|arg| arg == "--bottom") {
            view.settings_scroll.set_offset(gpui::point(px(0.), px(-10_000.)));
        }
        view.refresh(cx);
        view
    }

    fn demo_search(&mut self, query: &str, now: i64) {
        use komaru_desktop::telegram::{Hit, SearchTab};
        self.search_mode = true;
        self.editor = Editor::from_text(query);
        let s = &mut self.session;
        s.search.tab = match std::env::args().skip_while(|a| a != "--search").nth(2).as_deref() {
            Some("channels") => SearchTab::Channels,
            Some("apps") => SearchTab::Apps,
            Some("posts") => SearchTab::Posts,
            _ => SearchTab::Chats,
        };
        let mut letters = query.chars();
        let title = letters.next().map(|c| format!("{}{}", c.to_uppercase(), letters.as_str())).unwrap_or_default();
        s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":101,"member_count":8120,"is_channel":true}}));
        for i in 0..=9 {
            let id = 600 + i;
            let channel = (1..=7).contains(&i);
            let name = match i {
                0 => format!("{title} Admin"),
                8 | 9 => format!("{title} Bot {}", i-7),
                _ => format!("{title} • Канал {i}"),
            };
            let usernames = json!({"active_usernames":[format!("komaru_{i}")]});
            let kind = if channel {
                s.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":id,"member_count":9337*i,"usernames":usernames}}));
                json!({"supergroup_id":id,"is_channel":true})
            } else {
                if i > 7 {
                    s.apply(&json!({"@type":"updateUser","user":{"id":id,"first_name":name,"usernames":usernames,
                        "type":{"@type":"userTypeBot","has_main_web_app":true,"active_user_count":183*i}}}));
                }
                json!({"user_id":id})
            };
            let positions = if i == 0 || (i == 1 && s.search.tab == SearchTab::Channels) {
                json!([{"list":{"@type":"chatListMain"},"order":"9000"}])
            } else { json!([]) };
            s.apply(&json!({"@type":"updateNewChat","chat":{"id":id,"title":name,"type":kind,"positions":positions,
                "is_verified":i==1,"last_message":{"id":2,"date":now-60,
                "content":{"@type":"messageText","text":{"text":"Обновление готово"}}}}}));
        }
        s.local_search(query);
        s.search.public = (602..=609).collect();
        if matches!(s.search.tab, SearchTab::Chats | SearchTab::Channels) {
            s.message_hits = (0..60).map(|i| Hit { id: 100-i, chat: 601+i%7, sender: None, date: now-i*60,
                body: format!("{query} — результат {}", i+1), label:false }).collect();
            s.search.total = 60;
        }
    }

    fn demo_emoji(&mut self, now: i64) {
        self.preferences.no_animations = std::env::args().any(|arg| arg == "--still");
        let entity = |i: i64, pos| json!({"offset":pos,"length":2,"type":{"@type":"textEntityTypeCustomEmoji",
            "custom_emoji_id":(i + 1).to_string()}});
        let chat = self.session.history.chat;
        for row in 0..4 {
            let count = if row == 3 { 3 } else { 10 };
            let entities = (0..count).map(|i| entity((row * 10 + i) % 30, i * 2)).collect::<Vec<_>>();
            self.session.apply(&json!({"@type":"updateNewMessage","message":{"id":40+row,"date":now,"chat_id":chat,
                "sender_id":{"@type":"messageSenderUser","user_id":501},
                "content":{"@type":"messageText","text":{"text":"🔵".repeat(count as usize),"entities":entities}},
                "interaction_info":{"reactions":{"reactions":[{"type":{"@type":"reactionTypeCustomEmoji","custom_emoji_id":"1"},
                    "total_count":3}]}}}}));
        }
        let list = (0..30).map(|i| json!({"@type":"sticker","format":{"@type":"stickerFormatTgs"},
            "sticker":{"id":12000+i,"size":1024},"thumbnail":{"format":{"@type":"thumbnailFormatWebp"},
            "file":{"id":13000+i,"size":1024}},"full_type":{"@type":"stickerFullTypeCustomEmoji",
            "custom_emoji_id":(i+1).to_string(),"needs_repainting":i%3==1}})).collect::<Vec<_>>();
        self.session.apply(&json!({"@type":"stickers","@extra":{"kind":"custom"},"stickers":list}));
        self.session.apply(&json!({"@type":"updateUser","user":{"id":501,"first_name":"Анна Смирнова","is_premium":true,
            "emoji_status":{"type":{"@type":"emojiStatusTypeCustomEmoji","custom_emoji_id":"2"}}}}));
        self.session.change_draft(komaru_desktop::telegram::Draft {
            text: "🔵🔵".into(), custom: vec![(0..4, 1), (4..8, 2)], reply: None,
        });
        self.restore_draft();
    }

    /// Polls, contacts and places, the word after the flag tells which of them.
    fn demo_polls(&mut self, now: i64) {
        let option = |text: &str, votes: i64, chosen: bool| json!({"text":{"text":text},"voter_count":votes,"is_chosen":chosen,
            "recent_voter_ids":if votes > 0 { json!([{"user_id":501},{"user_id":502}]) } else { json!([]) }});
        let poll = |id: i64, options: serde_json::Value, more: serde_json::Value| {
            let total: i64 = options.as_array().unwrap().iter().map(|own| own["voter_count"].as_i64().unwrap()).sum();
            let mut poll = json!({"id":id.to_string(),"question":{"text":"Куда едем в январе?"},"options":options,"total_voter_count":total,
                "is_anonymous":true,"type":{"@type":"pollTypeRegular"}});
            for (key, value) in more.as_object().unwrap() {
                poll[key] = value.clone();
            }
            json!({"@type":"messagePoll","poll":poll})
        };
        let places = |chosen: usize| json!([option("Море", 12, chosen == 0), option("Горы и длинная прогулка по снегу до самого верха, если хватит сил", 7, chosen == 1),
            option("Останемся дома 🐱", 2, chosen == 2)]);
        let named = json!([{"user_id":501},{"user_id":502},{"user_id":503}]);
        let quiz = json!({"@type":"pollTypeQuiz","correct_option_ids":[1],"explanation":{"text":"Коты спят до 16 часов в сутки."}});
        let hours = |chosen: usize| json!([option("8 часов", 3, chosen == 0), option("16 часов", 9, chosen == 1), option("Не спит", 1, false)]);
        let contact = |user: i64, name: &str, vcard: &str| json!({"@type":"messageContact","contact":{"user_id":user,"first_name":name,"phone_number":"79990001122","vcard":vcard}});
        let point = json!({"latitude":55.7558,"longitude":37.6173});
        let which = std::env::args().skip_while(|arg| arg != "--polls").nth(1).unwrap_or_default();
        let list = match which.as_str() {
            "quiz" => vec![
                (501, false, poll(5, hours(1), json!({"type":quiz,"question":{"text":"Сколько спит кот?"}}))),
                (501, false, poll(6, hours(0), json!({"type":quiz,"question":{"text":"Сколько спит кот?"},"is_anonymous":false,"can_get_voters":true,"recent_voter_ids":named}))),
                (45, true, poll(7, places(0), json!({"is_closed":true}))),
            ],
            "places" => vec![
                (501, false, contact(501, "Анна Смирнова", "")),
                (45, true, contact(0, "Мастер по окнам", "BEGIN:VCARD\nTEL:+79990001122\nEMAIL:a@example.com\nEND:VCARD")),
                (502, false, json!({"@type":"messageVenue","venue":{"location":point,"title":"Кофейня «Комару»","address":"Тверская, 1"}})),
                (501, false, json!({"@type":"messageLiveLocation","location":point,"live_period":3600})),
            ],
            _ => vec![
                (501, false, poll(1, places(9), json!({"close_date":now + 3000}))),
                (501, false, poll(2, places(9), json!({"allows_multiple_answers":true,"is_anonymous":false,"can_get_voters":true,"recent_voter_ids":named}))),
                (45, true, poll(3, places(0), json!({"is_anonymous":false,"can_get_voters":true,"recent_voter_ids":named}))),
            ],
        };
        for (i, (user, mine, content)) in list.into_iter().enumerate() {
            self.session.apply(&json!({"@type":"updateNewMessage","message":{"id":60 + i as i64,"chat_id":103,"date":now - 600 + i as i64,
                "is_outgoing":mine,"sender_id":{"@type":"messageSenderUser","user_id":user},"content":content}}));
        }
        if std::env::args().any(|arg| arg == "--fireworks") {
            (60..64).for_each(|id| self.demo_fireworks(id));
        }
        self.session.ask_maps((320, 240), 1.);
        for request in self.session.take_requests() {
            if request["@type"] == "getMapThumbnailFile" {
                self.session.apply(&json!({"@type":"file","id":77_001,"size":1000,"@extra":request["@extra"]}));
            }
        }
    }

    /// Every kind of a message, nothing of it is real.
    fn demo_spoilers(&mut self, now: i64) {
        let chat = self.session.history.chat;
        for id in 101..=103 {
            let content = if id == 103 {
                json!({"@type":"messageVideo","has_spoiler":true,"video":{"width":640,"height":480,
                    "duration":16,"video":{"id":303},"thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":id}}}})
            } else {
                json!({"@type":"messagePhoto","has_spoiler":true,"photo":{"sizes":[
                    {"width":360,"height":208,"photo":{"id":id}}]}})
            };
            let message = json!({"id":id,"chat_id":chat,"date":now - 104 + id,
                "media_album_id":if id > 101 { "12" } else { "0" },
                "sender_id":{"@type":"messageSenderUser","user_id":501},"content":content});
            self.session.apply(&json!({"@type":"updateNewMessage","message":message}));
            self.session.apply(&json!({"@type":"updateChatLastMessage","chat_id":chat,"last_message":message,
                "positions":[{"list":{"@type":"chatListMain"},"order":"1900"}]}));
        }
    }

    fn demo_once(&mut self, now: i64) {
        let chat = self.session.history.chat;
        for id in 111..=113 {
            let content = json!({"@type":"messagePhoto","is_secret":true,"photo":{"sizes":[
                {"width":360,"height":150,"photo":{"id":id - 10}}]}});
            let kind = if id == 111 { json!({"@type":"messageSelfDestructTypeImmediately"}) }
                else { json!({"@type":"messageSelfDestructTypeTimer","self_destruct_time":30}) };
            let message = json!({"id":id,"chat_id":chat,"date":now - 114 + id,"self_destruct_type":kind,
                "self_destruct_in":if id == 113 { 22. } else { 0. },
                "sender_id":{"@type":"messageSenderUser","user_id":501},"content":content});
            self.session.apply(&json!({"@type":"updateNewMessage","message":message}));
        }
    }

    fn demo_chat(&mut self, now: i64) {
        let art = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/art");
        self.viewer.fixtures =
            ["ayu/default/app.png", "ayu/extera2/app.png"].iter().map(|name| art.join(name)).collect();
        let group = 103;
        for (id, name, color) in [(501, "Анна Смирнова", 0), (502, "Пётр", 3), (503, "Гемка", 5)] {
            self.session.apply(&json!({"@type":"updateUser","user":{"id":id,"first_name":name,
                "accent_color_id":color,"status":{"@type":"userStatusOffline","was_online":now - id * 3}}}));
        }
        self.session.apply(&json!({"@type":"updateUser","user":{"id":102,"first_name":"Анна Смирнова",
            "status":{"@type":"userStatusOffline","was_online":now - 20}}}));
        self.session.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":group,"member_count":12345}}));
        self.session.apply(&json!({"@type":"updateChatOnlineMemberCount","chat_id":group,"online_member_count":87}));
        self.session.apply(&json!({"@type":"updateChatReadOutbox","chat_id":group,"last_read_outbox_message_id":14}));
        self.session.select(if std::env::args().any(|arg| arg == "--private") { 102 } else { group });
        let chat = self.session.history.chat;
        self.session.apply(&json!({"@type":"updateChatBusinessBotManageBar","chat_id":102,
            "business_bot_manage_bar":{"bot_user_id":503,"manage_url":"https://t.me","is_bot_paused":false,"can_bot_reply":true}}));
        self.session.pinned = Some((1, "Релиз переносим на пятницу, список задач в описании".into()));
        let photo = |id: i64, w: i64, h: i64| json!({"photo":{"id":id,"size":1000},"width":w,"height":h});
        let gif = json!({"@type":"animation","duration":6,"width":640,"height":480,"animation":{"id":61,"size":700_000},
            "thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":60,"size":1000}}});
        let picture = |id: i64, w: i64, h: i64, text: &str| {
            json!({"@type":"messagePhoto","photo":{"sizes":[photo(id, w, h), photo(id + 1, w / 2, h / 2)]},"caption":{"text":text}})
        };
        let plain = |text: &str| json!({"@type":"messageText","text":{"text":text}});
        let sticker = json!({"@type":"messageSticker","sticker":{"width":512,"height":512,"emoji":"🐱",
            "format":sticker_format(),"sticker":{"id":75,"size":1000}}});
        let note = json!({"@type":"messageVideoNote","video_note":{"duration":12,"length":384,"video":{"id":78,"size":9000},
            "thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":76,"size":1000}}}});
        let marked = json!({"@type":"messageText","text":{"text":"Жирный, курсив, код, ссылка t.me/komaru и скрытый текст",
            "entities":[
                {"offset":0,"length":6,"type":{"@type":"textEntityTypeBold"}},
                {"offset":8,"length":6,"type":{"@type":"textEntityTypeItalic"}},
                {"offset":16,"length":3,"type":{"@type":"textEntityTypeCode"}},
                {"offset":28,"length":11,"type":{"@type":"textEntityTypeUrl"}},
                {"offset":42,"length":13,"type":{"@type":"textEntityTypeSpoiler"}}]}});
        let like = json!({"view_count":0,"reactions":{"reactions":[
            {"type":{"@type":"reactionTypeEmoji","emoji":"👍"},"total_count":4,"is_chosen":true},
            {"type":{"@type":"reactionTypeEmoji","emoji":"🔥"},"total_count":2,"is_chosen":false}]}});
        let list = [
            (501, false, json!({"@type":"messagePinMessage"}), json!({})),
            (501, false, plain("Всем привет"), json!({})),
            (501, false, plain("Новая сборка готова, посмотрите, пожалуйста, когда будет время. Там переделан экран входа и окно прокси"), json!({"edit_date":5})),
            (502, false, plain("Смотрю"), json!({"reply_to":{"message_id":3,"chat_id":chat}})),
            (45, true, plain("Отлично"), json!({})),
            (45, true, plain("Завтра соберём следующую, туда войдёт переписка"), json!({"interaction_info":like})),
            (502, false, marked, json!({})),
            (501, false, json!({"@type":"messagePhoto","photo":{"sizes":[photo(62, 1280, 800), photo(63, 640, 400)]},"caption":{"text":"Вот так теперь выглядит"}}), json!({})),
            (501, false, json!({"@type":"messageAnimation","animation":gif}), json!({})),
            (45, true, json!({"@type":"messageAnimation","animation":gif}), json!({})),
            (502, false, json!({"@type":"messageDocument","document":{"file_name":"отчёт.pdf","document":{"id":70,"size":2_500_000}}}), json!({})),
            (45, true, json!({"@type":"messageVoiceNote","voice_note":{"duration":17,"waveform":"AAAHAAJQAsAjAHvAPwDwD/gHfA/4D/wH/gf8B/gP+AfwD+AHwA+AB4APAAcA","voice":{"id":71,"size":90_000}}}), json!({})),
            (502, false, plain("👍"), json!({})),
            (502, false, json!({"@type":"messageCall","is_video":false,"duration":65,"discard_reason":{"@type":"callDiscardReasonHungUp"}}), json!({})),
            (45, true, json!({"@type":"messageCall","is_video":true,"discard_reason":{"@type":"callDiscardReasonMissed"}}), json!({})),
            (501, false, plain("Переслал из канала"), json!({"forward_info":{"origin":{"@type":"messageOriginChannel","chat_id":101}}})),
            (45, true, plain("Спасибо!"), json!({})),
            (502, false, sticker.clone(), json!({"reply_to":{"message_id":3,"chat_id":chat}})),
            (45, true, sticker, json!({})),
            (501, false, note, json!({})),
            (501, false, picture(80, 1280, 800, "Фото с выходных"), json!({"media_album_id":"7"})),
            (501, false, picture(82, 800, 1200, ""), json!({"media_album_id":"7"})),
            (501, false, picture(84, 900, 900, ""), json!({"media_album_id":"7"})),
            (45, true, picture(86, 1280, 800, ""), json!({"media_album_id":"8"})),
            (45, true, picture(88, 1280, 720, ""), json!({"media_album_id":"8"})),
            (502, false, json!({"@type":"messageText","text":{"text":"Смотрите: example.com/a","entities":[
                {"offset":10,"length":13,"type":{"@type":"textEntityTypeUrl"}}]},"link_preview":{
                "url":"https://example.com/a","site_name":"Example","title":"Как мы переносим клиент на Rust",
                "description":{"text":"Рассказываем, что уже готово, что осталось и почему окно выглядит так же, как раньше, хотя внутри всё другое."},
                "type":{"@type":"linkPreviewTypeArticle","photo":{"sizes":[photo(90, 640, 480)]}}}}), json!({})),
            (45, true, json!({"@type":"messageText","text":{"text":"example.com/b","entities":[
                {"offset":0,"length":13,"type":{"@type":"textEntityTypeUrl"}}]},"link_preview":{
                "url":"https://example.com/b","site_name":"Example","title":"Большая картинка","show_large_media":true,
                "description":{"text":"Она стоит под текстом."},
                "type":{"@type":"linkPreviewTypePhoto","photo":{"sizes":[photo(92, 1280, 720)]}}}}), json!({})),
            (503, false, plain("Выберите, что собрать"), json!({"reply_markup":{"@type":"replyMarkupInlineKeyboard","rows":[
                [{"text":"Релиз","type":{"@type":"inlineKeyboardButtonTypeCallback","data":"AQ=="}},
                    {"text":"Отладка","type":{"@type":"inlineKeyboardButtonTypeCallback","data":"Ag=="}}],
                [{"text":"Открыть сайт","type":{"@type":"inlineKeyboardButtonTypeUrl","url":"https://example.com"}}]]}})),
        ];
        for (i, (from, out, content, more)) in list.into_iter().enumerate() {
            let id = i as i64 + 1;
            let mut message = json!({"id":id,"chat_id":chat,"date":now - 90_000 + id * 40 + if id > 4 { 89_000 } else { 0 },
                "is_outgoing":out,"sender_id":{"@type":"messageSenderUser","user_id":from},"content":content});
            for (key, value) in more.as_object().into_iter().flatten() {
                message[key] = value.clone();
            }
            self.session.apply(&json!({"@type":"updateNewMessage","message":message}));
        }
        self.session.history.end = true;
        self.session.history.loading = false;
        self.session.apply(&json!({"@type":"updateUser","user":{"id":104,"first_name":"Пётр",
            "status":{"@type":"userStatusOnline","expires":now + 900}}}));
        for (chat, from, out, content) in [
            (107, 502, false, json!({"@type":"messageAnimation","animation":gif})),
            (103, 501, false, plain("Проверьте 👍 последний коммит 🔥")),
            (104, 45, true, json!({"@type":"messagePhoto","photo":{"sizes":[photo(62, 1280, 800), photo(63, 640, 400)]}})),
        ] {
            self.session.apply(&json!({"@type":"updateChatLastMessage","chat_id":chat,"last_message":{
                "id":900,"date":now - chat * 9,"is_outgoing":out,"sender_id":{"user_id":from},"content":content},
                "positions":[{"list":{"@type":"chatListMain"},"order":(2000 - chat).to_string()}]}));
        }
        self.session.apply(&json!({"@type":"updateChatUnreadMentionCount","chat_id":103,"unread_mention_count":1}));
    }

    /// `--mine empty` has nothing and `--mine color` has its own colors.
    fn demo_profile(&mut self, cx: &mut Context<Self>) {
        let kind = std::env::args().skip_while(|arg| arg != "--mine").nth(1).unwrap_or_default();
        self.session.take_requests();
        if kind == "color" {
            self.session.apply(&json!({"@type":"updateProfileAccentColors","colors":[{"id":5,
                "light_theme_colors":{"background_colors":[0x54A3DB, 0x5CBFD6]},"dark_theme_colors":{"background_colors":[0x2E5A7D, 0x3E8FA8]}}]}));
            self.session.apply(&json!({"@type":"updateUser","user":{"id":45,"first_name":"Комару","phone_number":"79990000000",
                "profile_accent_color_id":5,"profile_background_custom_emoji_id":"77",
                "usernames":{"active_usernames":["komaru","komaru_cat","gemka"],"editable_username":"komaru"}}}));
        }
        self.session.open_mine();
        // An answer can lead to new requests.
        for _ in 0..3 {
            self.session.ask_custom();
            self.answer_profile(kind == "empty");
        }
        if kind == "gifts" {
            self.session.open_gifts();
            self.answer_profile(false);
            let mode = std::env::args().skip_while(|arg| arg != "--mine").nth(2);
            let id = match mode.as_deref() {
                Some("usual") => Some("g0"),
                Some("nft") => Some("g1"),
                Some("owner") => Some("g5"),
                _ => None,
            };
            self.mine.card = id.map(|id| my_profile::Card::Gift { id: id.into(), menu: false });
        }
        if kind == "story" {
            let art = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/art/ayu/default/app.png");
            let to = std::env::temp_dir().join("komarugram-story-preview.jpg");
            let ready = komaru_desktop::playback::story::photo(&art, &to).expect("a picture");
            self.show_story_card(to, false, ready, cx);
        }
        self.refresh(cx);
    }

    /// `--peer user`, `--peer group` or `--peer channel`, a part can go after it.
    fn demo_peer(&mut self, cx: &mut Context<Self>) {
        use komaru_desktop::telegram::{Part, Shared};
        let mut args = std::env::args().skip_while(|arg| arg != "--peer").skip(1);
        let kind = args.next().unwrap_or_default();
        let part = args.next().unwrap_or_default();
        self.session.take_requests();
        self.session.apply(&json!({"@type":"updateProfileAccentColors","colors":[{"id":5,
            "light_theme_colors":{"background_colors":[0x54A3DB]},"dark_theme_colors":{"background_colors":[0x2E5A7D]}}]}));
        self.session.apply(&json!({"@type":"updateSupergroup","supergroup":{"id":101,"is_channel":true,"member_count":8423,
            "status":{"@type":"chatMemberStatusMember"}}}));
        if matches!(kind.as_str(), "head" | "plain") {
            self.preferences.seconds = kind == "head";
            self.session.apply(&json!({"@type":"updateChatPhoto","chat_id":101,"photo":{"small":{"id":6202}}}));
            self.badges.developers.insert(104, komaru_desktop::badges::Face { color: None, alpha: 255 });
            self.badges.supporters.insert(104, komaru_desktop::badges::Face { color: None, alpha: 255 });
            self.session.apply(&json!({"@type":"updateUser","user":{"id":104,"first_name":"Пётр","is_premium":true,
                "emoji_status":self.session.custom.contains_key(&1).then(|| json!({"type":{"custom_emoji_id":"1"}})),
                "status":{"@type":"userStatusOffline","was_online":visuals::unix_now() - 71}}}));
        }
        self.profile_open = true;
        self.session.show_profile(match kind.as_str() { "group" => 103, "channel" => 101, _ => 104 });
        for _ in 0..4 {
            self.session.ask_custom();
            self.answer_profile(false);
        }
        let part = match part.as_str() {
            "photos" => Part::Shared(Shared::Photos),
            "videos" => Part::Shared(Shared::Videos),
            "files" => Part::Shared(Shared::Files),
            "music" => Part::Shared(Shared::Music),
            "links" => Part::Shared(Shared::Links),
            "voice" => Part::Shared(Shared::Voice),
            "polls" => Part::Shared(Shared::Polls),
            "groups" => Part::Groups,
            "members" => Part::Members,
            "stories" => Part::Stories,
            "gifts" => {
                self.session.open_gifts_of(Some(104));
                return self.answer_profile(false);
            }
            _ => return self.refresh(cx),
        };
        self.session.open_part(part);
        self.answer_profile(false);
        self.refresh(cx);
    }

    fn answer_found(request: &serde_json::Value, now: i64) -> serde_json::Value {
        let filter = request["filter"]["@type"].as_str().unwrap_or_default();
        let own = |i: i64| {
            let id = 9000 + i * 2;
            match filter {
                "searchMessagesFilterVideo" => json!({"@type":"messageVideo","video":{"duration":20 + i * 7,"width":640,"height":360,
                    "video":{"id":id,"size":9},"thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":id + 1,"size":9}}}}),
                "searchMessagesFilterDocument" => {
                    let names = ["отчёт за декабрь.pdf", "сборка.zip", "таблица.xlsx", "заметки.txt", "komaru.exe"];
                    json!({"@type":"messageDocument","document":{"file_name":names[i as usize % 5],"document":{"id":id,"size":70_000 * (i + 1)}}})
                }
                "searchMessagesFilterAudio" => json!({"@type":"messageAudio","audio":{"performer":"Комару","title":format!("Песня {i}"),
                    "album_cover_thumbnail":if i % 3 == 0 { json!(null) } else {
                        json!({"format":{"@type":"thumbnailFormatPng"},"file":{"id":id + 100 + i % 2}})
                    },"duration":100 + i,"audio":{"id":id,"size":4_000_000}}}),
                "searchMessagesFilterVoiceAndVideoNote" => json!({"@type":"messageVoiceNote","voice_note":{"duration":7 + i,"voice":{"id":id,"size":9000}}}),
                "searchMessagesFilterPoll" => json!({"@type":"messagePoll","poll":{"question":{"text":"Когда выпускаем?"}}}),
                "searchMessagesFilterUrl" => json!({"@type":"messageText","text":{"text":"Смотрите: example.com/a","entities":[
                    {"offset":10,"length":13,"type":{"@type":"textEntityTypeUrl"}}]},"link_preview":if i % 3 == 1 { json!(null) } else {
                    json!({"url":"https://example.com/a","site_name":"Example","title":"Как мы переносим клиент на Rust",
                        "description":{"text":if i % 3 == 0 { "Рассказываем, что уже готово, что осталось и почему окно выглядит так же, как раньше." } else { "" }}})}}),
                _ => json!({"@type":"messagePhoto","photo":{"sizes":[{"photo":{"id":id,"size":9},"width":800,"height":600}]}}),
            }
        };
        let list: Vec<_> = (0..14).map(|i| json!({"id":500 - i,"chat_id":request["chat_id"],"date":now - i * 400_000,
            "sender_id":{"user_id":501 + i % 3},"content":own(i)})).collect();
        json!({"@type":"foundChatMessages","total_count":14,"messages":list,"next_from_message_id":0})
    }

    fn demo_gifts(&mut self, now: i64) -> serde_json::Value {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Resources/emoji");
        let mut sheets = std::collections::HashMap::new();
        for emoji in GIFT_EMOJI {
            let n = emoji::number(emoji).unwrap();
            let path = gift_fixture(n);
            if !path.exists() {
                let sheet = sheets.entry(n / 512).or_insert_with(|| {
                    image::open(root.join(format!("emoji_{}.webp", n / 512 + 1))).unwrap()
                });
                sheet.crop_imm((n % 32 * 72) as u32, (n % 512 / 32 * 72) as u32, 72, 72).save(path).unwrap();
            }
        }
        self.session.apply(&json!({"@type":"updateUser","user":{"id":104,"first_name":"Пётр"}}));
        let rarity = |n| json!({"@type":"upgradedGiftAttributeRarityPerMille","per_mille":n});
        let list: Vec<_> = (0..15).filter(|i| match self.session.gifts.collection {
            1 => [1, 4, 6, 9].contains(i),
            2 => *i == 7,
            _ => true,
        }).map(|i| {
            let gift = if i % 4 == 1 {
                let (title, model) = match i {
                    1 => ("Звёздный шар", "Сияние"),
                    5 => ("Цилиндр", "Фокусник"),
                    9 => ("Алмаз", "Лёд"),
                    _ => ("Клевер", "Удача"),
                };
                json!({"@type":"sentGiftUpgraded","gift":{"title":title,"number":59018 + i,
                    "total_upgraded_count":75022,"max_upgraded_count":85204,
                    "owner_id":(i != 1).then(|| json!({"@type":"messageSenderUser","user_id":102})),
                    "host_id":(i == 1).then(|| json!({"@type":"messageSenderUser","user_id":104})),
                    "owner_address":if i == 1 { "example.ton" } else { "" },
                    "value_currency":"USD","value_amount":"1280",
                    "model":{"name":model,"sticker":gift_sticker(i % 11),"rarity":rarity(30)},
                    "symbol":{"name":"Звезда","sticker":gift_sticker(11),"rarity":rarity(24)},
                    "backdrop":{"name":"Морская волна","rarity":rarity(20),
                        "colors":{"center_color":0x4FA3C7,"edge_color":0x2B6F96,"symbol_color":0x174D6B,"text_color":0xCDEBFA}},
                    "original_details":(i == 1).then(|| json!({"sender_id":{"user_id":102},"receiver_id":{"user_id":104},
                        "date":1765110600,"text":{"text":"Пусть сбудется мечта!"}}))}})
            } else {
                json!({"@type":"sentGiftRegular","gift":{"sticker":gift_sticker(i % 11),"star_count":50 * (i + 1),
                    "overall_limits":(i > 0 && i % 3 == 0).then(|| json!({"total_count":15_000,"remaining_count":0}))}})
            };
            json!({"received_gift_id":format!("g{i}"),"sender_id":(i != 2).then(|| json!({"user_id":if i % 2 == 0 { 102 } else { 104 }})),
                "date":if i == 1 { 1765110600 } else { now - i * 90_000 },
                "is_saved":i != 4,"is_private":i == 4,"is_pinned":i == 1 || i == 5,"can_be_upgraded":i == 3,
                "text":{"text":if i == 0 { "С днём рождения! 🎉" } else { "" }},"gift":gift})
        }).collect();
        json!({"@type":"receivedGifts","total_count":list.len(),"gifts":list,"next_offset":""})
    }

    pub(super) fn answer_profile(&mut self, empty: bool) {
        let now = visuals::unix_now();
        let photo = |id: i64| json!({"sizes":[{"photo":{"id":id,"size":1000,"remote":{"id":"AgADBAADCQk"}},"width":160,"height":160},
            {"photo":{"id":id + 1,"size":1000},"width":640,"height":640}],"animation":{"length":640,"file":{"id":id + 60_000,"size":1000}}});
        let story = |id: i64| json!({"id":id,"date":now - 90_000,"caption":{"text":"Подпись к истории"},
            "content":if id % 3 == 0 {
                json!({"@type":"storyContentVideo","video":{"duration":17,"width":720,"height":1280,"video":{"id":7000 + id,"size":9000},
                    "thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":7100 + id,"size":1000}}}})
            } else {
                json!({"@type":"storyContentPhoto","photo":photo(7200 + id * 2)})
            }});
        let example = std::env::args().skip_while(|arg| arg != "--peer").nth(1);
        let head = matches!(example.as_deref(), Some("head" | "plain"));
        for request in self.session.take_requests() {
            let mut reply = match (request["@type"].as_str().unwrap_or_default(), empty) {
                ("getUserFullInfo", true) => json!({"@type":"userFullInfo"}),
                ("getUserFullInfo", _) => json!({"@type":"userFullInfo","photo":photo(6000),"gift_count":7,"group_in_common_count":3,"rating":{"level":12},
                    "bio":{"text":"Люблю котов и быстрые клиенты. Канал: @komaru","entities":[{"offset":38,"length":7,"type":{"@type":"textEntityTypeMention"}}]},
                    "birthdate":{"day":24,"month":12,"year":2000},
                    "personal_chat_id":if head { 101 } else { 0 },
                    "ton_wallet_card":head.then(|| json!({"@type":"tonWalletCard","balance":"1234570000000"})),
                    "first_profile_audio":{"@type":"audio","performer":"Комару","title":"Песня про очень быстрый клиент на Rust","duration":180,
                        "audio":{"id":6100,"size":9000}}}),
                ("getCustomEmojiStickers", _) => json!({"@type":"stickers","stickers":[{"@type":"sticker",
                    "format":{"@type":"stickerFormatWebp"},"sticker":{"id":6200,"size":9},
                    "full_type":{"@type":"stickerFullTypeCustomEmoji","custom_emoji_id":"77","needs_repainting":true}}]}),
                (_, true) => json!({"@type":"stories","total_count":0,"stories":[]}),
                ("getChatArchivedStories", _) => json!({"@type":"stories","total_count":5,"stories":(1..6).rev().map(story).collect::<Vec<_>>()}),
                ("getChatPostedToChatPageStories", _) => json!({"@type":"stories","total_count":14,"pinned_story_ids":[14],
                    "stories":(1..15).rev().map(story).collect::<Vec<_>>()}),
                ("getChatActiveStories", _) => json!({"@type":"chatActiveStories","max_read_story_id":12,
                    "stories":[{"story_id":12},{"story_id":13},{"story_id":14}]}),
                ("getChatStoryAlbums", _) => json!({"@type":"storyAlbums","albums":[{"id":1,"name":"Коты"},{"id":2,"name":"Поездки"}]}),
                ("getGiftCollections", _) => json!({"@type":"giftCollections","collections":[
                    {"id":1,"name":"Зима","icon":gift_sticker(6)},{"id":2,"name":"Коты","icon":gift_sticker(7)}]}),
                ("getReceivedGifts", _) => self.demo_gifts(now),
                ("getChatMessageCount", _) => {
                    let counts = [1234, 56, 21, 3, 402, 1, 77, 0];
                    let place = request["@extra"]["place"].as_i64().unwrap_or(0);
                    json!({"@type":"count","count":counts[place as usize % 8]})
                }
                ("getUser", _) => json!({"@type":"user","id":104,"first_name":"Пётр","phone_number":"79990001122",
                    "is_contact":true,"usernames":{"active_usernames":["petr"]},
                    "profile_accent_color_id":(example.as_deref() != Some("plain")).then_some(5)}),
                ("getChat", _) => {
                    let id = request["chat_id"].as_i64().unwrap_or(0);
                    json!({"@type":"chat","id":id,"type":{"@type":"chatTypeSupergroup","supergroup_id":id,"is_channel":id == 101}})
                }
                ("getSupergroup", _) => {
                    let id = request["supergroup_id"].as_i64().unwrap_or(0);
                    json!({"@type":"supergroup","id":id,"is_channel":id == 101,"member_count":12345,
                        "usernames":{"active_usernames":if id == 101 { json!(["komarugram"]) } else { json!([]) }},
                        "status":{"@type":"chatMemberStatusMember"}})
                }
                ("getSupergroupFullInfo", _) => json!({"@type":"supergroupFullInfo","description":"Сборки, новости и помощь. Пишите: @komaru",
                    "member_count":12345,"administrator_count":3,"can_get_members":true,"photo":photo(6000),
                    "invite_link":{"invite_link":"https://t.me/+AbCdEf"}}),
                ("getTextEntities", _) => json!({"@type":"textEntities","entities":[{"offset":33,"length":7,"type":{"@type":"textEntityTypeMention"}}]}),
                ("getSupergroupMembers", _) => {
                    let list: Vec<_> = [(501, "Creator", ""), (502, "Administrator", "сборщик"), (503, "Administrator", ""), (104, "Member", ""), (102, "Member", "")]
                        .iter().map(|(id, kind, title)| json!({"member_id":{"user_id":id},
                            "status":{"@type":format!("chatMemberStatus{kind}"),"custom_title":title}})).collect();
                    json!({"@type":"chatMembers","total_count":5,"members":list})
                }
                ("getGroupsInCommon", _) => json!({"@type":"chats","total_count":2,"chat_ids":[103, 107]}),
                ("searchChatMessages", _) => Self::answer_found(&request, now),
                ("canPostStory", _) => json!({"@type":"canPostStoryResultOk"}),
                ("getStory", _) => story(request["story_id"].as_i64().unwrap_or(1)),
                _ => continue,
            };
            reply["@extra"] = request["@extra"].clone();
            self.session.apply(&reply);
        }
    }

    fn demo_selector(&mut self) {
        let gifs: Vec<_> = (0..40)
            .map(|i| json!({"@type":"animation","duration":5,"width":([320, 240, 480, 200, 640][i % 5]),"height":([240, 320, 270, 200, 360][i % 5]),
                "animation":{"id":1000 + i},"thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":2000 + i,"size":1000}}}))
            .collect();
        for request in self.session.take_requests() {
            let kind = &request["@extra"];
            if kind["kind"] == "gifs" {
                self.session.apply(&json!({"@type":"animations","@extra":kind,"animations":gifs}));
            } else if kind["part"] == "recent" {
                let list: Vec<_> = (0..12)
                    .map(|i| json!({"@type":"sticker","width":512,"height":512,"emoji":"🐱",
                        "format":sticker_format(),"sticker":{"id":3000 + i,"size":1000}}))
                    .collect();
                self.session.apply(&json!({"@type":"stickers","@extra":kind,"stickers":list}));
            }
        }
    }

    pub(super) fn load_fixture_previews(&mut self, ids: impl Iterator<Item = i64>) {
        let gifs = self.viewer.moving_files();
        let stickers = moving_stickers();
        self.session
            .previews(&ids.filter(|id| *id > 0).collect::<Vec<_>>());
        for request in self.session.take_requests() {
            if request["@extra"]["kind"] == "preview" {
                let id = request["file_id"].as_u64().unwrap();
                let paths = &self.viewer.fixtures;
                let gift = id.checked_sub(GIFT_FILE as u64)
                    .and_then(|i| GIFT_EMOJI.get(i as usize))
                    .and_then(|emoji| emoji::number(emoji))
                    .filter(|_| self.session.gifts.open);
                self.session.apply(&json!({
                    "@type":"file","id":id,"@extra":request["@extra"],
                    "local":{"is_downloading_completed":true,"path":if !stickers.is_empty()
                        && ((12000..12030).contains(&id) || (3000..3036).contains(&id) || gifs.contains(&(id as i64, true))) {
                        stickers[id as usize % stickers.len()].to_string_lossy().into_owned()
                    } else if gifs.contains(&(id as i64, false)) {
                        std::env::var("KOMARU_VIDEO").unwrap_or_default()
                    } else if let Some(n) = gift {
                        gift_fixture(n).to_string_lossy().into_owned()
                    } else {
                        paths[id as usize % paths.len()].to_string_lossy().into_owned()
                    }}
                }));
            }
        }
    }

    /// How often the window is drawn while something moves in it all the time.
    pub fn measure_fps(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            widgets::TIMES.set(Some(Vec::new()));
            widgets::again();
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let own = widgets::TIMES.take().unwrap_or_default();
            let mut gaps: Vec<f64> =
                own.windows(2).map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1000.).collect();
            gaps.sort_by(f64::total_cmp);
            let sum: f64 = gaps.iter().sum();
            let at = |part: f64| gaps[((gaps.len() - 1) as f64 * part) as usize];
            let loops = view.read_with(cx, |v, _| v.viewer.loops_shown()).unwrap();
            let files = emoji::visible_files();
            println!("Visible TGS emoji: {files}");
            println!(
                "{:.0} frames in a second, usual {:.1} ms, 99% {:.1} ms, longest {:.1} ms, GIFs {loops}",
                gaps.len() as f64 * 1000. / sum, at(0.5), at(0.99), at(1.)
            );
            std::process::exit(0);
        })
        .detach();
        Self::preview(window, cx)
    }

    pub fn measure_gifs(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = Self::layout_check(window, cx, false, false);
        cx.spawn(Self::scroll_gifs).detach();
        view
    }

    async fn scroll_gifs(view: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp) {
        fn usage() -> String {
            komaru_desktop::playback::Memory::sample()
                .label(true)
                .replace('\n', " | ")
        }

        let dir = tempfile::tempdir().unwrap();
        let paths = (0..6)
            .map(|k| {
                let path = dir.path().join(format!("{k}.jpg"));
                image::RgbImage::from_fn(320, 180, |x, y| {
                    image::Rgb([(x * y) as u8, y as u8, k * 40])
                })
                .save(&path)
                .unwrap();
                path
            })
            .collect::<Vec<_>>();
        let animations = (0..300)
            .map(|id| {
                json!({
                    "@type":"animation","duration":5,"width":320,"height":180,
                    "animation":{"id":1000+id},
                    "thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":2000+id}}
                })
            })
            .collect::<Vec<_>>();
        cx.background_executor().timer(Duration::from_secs(2)).await;
        println!("base {}", usage());
        for pass in 1..=3 {
            view.update(cx, |v, cx| {
                v.selector.tab = selector::Tab::Gifs;
                v.selector.column = true;
                v.session.gifs(true);
                let request = v.session.take_requests().pop().unwrap();
                v.session.apply(&json!({
                    "@type":"animations","@extra":request["@extra"],"animations":animations
                }));
                v.viewer.fixtures = paths.clone();
                v.side_profile = true;
                v.build_selector(345.);
                v.refresh(cx);
                cx.notify();
            })
            .unwrap();
            let mut max_cached = 0;
            let mut last_id = 0;
            for row in 0..100 {
                let (cached, pending, id) = view
                    .update(cx, |v, cx| {
                        let Some(list) = &v.selector.list else {
                            eprintln!("GIF panel closed during measurement");
                            std::process::exit(2);
                        };
                        list.scroll_to(gpui::ListOffset {
                            item_ix: row * list.item_count() / 100,
                            offset_in_item: px(0.),
                        });
                        cx.notify();
                        v.preview_counts()
                    })
                    .unwrap();
                last_id = last_id.max(id);
                max_cached = max_cached.max(cached);
                if row % 20 == 0 {
                    println!(
                        "pass={pass} row={row} cached={cached} pending={pending} {}",
                        usage()
                    );
                }
                cx.background_executor()
                    .timer(Duration::from_millis(85))
                    .await;
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let (cached, _, id) = view.update(cx, |v, _| v.preview_counts()).unwrap();
            max_cached = max_cached.max(cached);
            last_id = last_id.max(id);
            view.update(cx, |v, cx| {
                v.selector.column = false;
                v.session.gifs(false);
                v.refresh(cx);
                cx.notify();
            })
            .unwrap();
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let counts = view.update(cx, |v, _| v.preview_counts()).unwrap();
            println!(
                "closed={pass} max_cached={max_cached} last_id={last_id} remaining={counts:?} {}",
                usage()
            );
            if max_cached == 0 || last_id < 2280 || counts != (0, 0, 0) {
                std::process::exit(2);
            }
        }
        let _ = view.update(cx, |_, cx| cx.quit());
    }
}

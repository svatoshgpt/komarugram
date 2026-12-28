use super::*;

fn state(s: &mut Session, name: &str) {
    s.apply(&json!({"@type":"updateAuthorizationState","authorization_state":{"@type":format!("authorizationState{name}")}}));
}

fn chat(s: &mut Session, id: i64, order: &str) {
    s.apply(
        &json!({"@type":"updateNewChat","chat":{"id":id,"title":"Test","unread_count":7,
        "positions":[{"list":{"@type":"chatListMain"},"order":order}]}}),
    );
}

fn message(chat: i64, id: i64, body: &str) -> Value {
    json!({"@type":"message","id":id,"chat_id":chat,"content":{"@type":"messageText","text":{"text":body}}})
}

fn ready() -> Session {
    let mut s = Session::default();
    state(&mut s, "Ready");
    chat(&mut s, 1, "12");
    chat(&mut s, -2, "13");
    assert_eq!(s.take_requests()[0]["@type"], "loadChats");
    s
}

fn history(s: &mut Session, id: i64) -> Value {
    s.select(id);
    let requests = s.take_requests();
    assert_eq!(requests.last().unwrap()["@type"], "getChatHistory");
    requests.last().unwrap()["@extra"].clone()
}

#[test]
fn phone_request_can_be_retried_after_timeout() {
    let mut s = Session::default();
    state(&mut s, "WaitPhoneNumber");
    assert!(!s.submit("+1-23abc"));
    assert!(s.take_requests().is_empty());
    assert!(s.submit("+1 (234) 567-89"));
    let first = s.take_requests().pop().unwrap();
    assert_eq!(first["phone_number"], "+123456789");
    let seq = first["@extra"]["seq"].as_u64().unwrap();
    assert!(s.expire_auth(seq));
    assert!(!s.busy && s.error.is_some());
    assert!(s.submit("123456789"));
    assert!(!s.expire_auth(seq));
    s.apply(&json!({"@type":"error","code":400,"@extra":first["@extra"]}));
    assert!(s.busy && s.error.is_none());
    state(&mut s, "WaitCode");
    s.back_to_phone();
    assert_eq!(s.stage, Stage::Phone);
    assert!(!s.busy);
}

#[test]
fn country_picker_skips_hidden_and_malformed_calling_codes() {
    let mut s = Session::default();
    state(&mut s, "WaitPhoneNumber");
    s.request_countries();
    let requests = s.take_requests();
    let request = &requests[0];
    assert_eq!(request["@type"], "getCountries");
    assert_eq!(requests[1]["@type"], "getCountryCode");
    s.apply(
        &json!({"@type":"countries","@extra":request["@extra"], "countries":[
            {"name":"B","calling_codes":["7","bad"]},
            {"name":"A","calling_codes":["1","2"]},
            {"name":"C","calling_codes":["3"],"is_hidden":true}
        ]}),
    );
    assert_eq!(s.countries.len(), 3);
    assert_eq!(s.countries[0].name, "A");
    assert_eq!(s.countries[2].code, "7");
    s.request_countries();
    assert!(s.take_requests().is_empty());
}

#[test]
fn badge_lookup_uses_the_peer_instead_of_the_chat_id() {
    let mut s = ready();
    s.apply(&json!({"@type":"updateNewChat", "chat":{"id":-111, "type":{"@type":"chatTypeSupergroup","supergroup_id":55}}}));
    assert_eq!(s.dialogs[&-111].peer_id, Some(55));
    assert_eq!(s.dialogs[&1].peer_id, None);
}

#[test]
fn login_steps_are_correlated_and_secrets_are_not_trimmed() {
    let mut s = Session::default();
    state(&mut s, "WaitPhoneNumber");
    assert!(s.submit("+123"));
    assert!(!s.submit("+123"));
    let phone = s.take_requests().pop().unwrap();
    assert_eq!(phone["@type"], "setAuthenticationPhoneNumber");
    state(&mut s, "WaitEmailAddress");
    assert!(s.submit("a@example.org"));
    s.apply(&json!({"@type":"error","code":400,"@extra":phone["@extra"]}));
    assert!(s.busy && s.error.is_none());
    state(&mut s, "WaitEmailCode");
    assert!(s.submit("321"));
    assert_eq!(s.take_requests()[1]["code"]["code"], "321");
    state(&mut s, "WaitCode");
    assert!(s.submit("4321"));
    let code = s.take_requests().pop().unwrap();
    s.apply(
        &json!({"@type":"error","code":400,"message":"PHONE_CODE_INVALID","@extra":code["@extra"]}),
    );
    assert!(!s.busy && s.error.is_some());
    state(&mut s, "WaitPassword");
    assert!(s.submit(" test "));
    assert_eq!(s.take_requests()[0]["password"], " test ");
    state(&mut s, "Ready");
    // The main list and the archive.
    assert_eq!(s.take_requests().len(), 2);
    state(&mut s, "Ready");
    assert!(s.take_requests().is_empty());
}

#[test]
fn list_order_uses_numeric_string_and_id_and_respects_archive() {
    let mut s = ready();
    chat(&mut s, 5, "9223372036854775806");
    chat(&mut s, 3, "13");
    chat(&mut s, 4, "9");
    s.take_requests();
    assert_eq!(s.order, [5, 3, -2, 1, 4]);
    s.apply(&json!({"@type":"updateChatLastMessage","chat_id":5,
        "last_message":message(5,2,"new"),"positions":[{"list":{"@type":"chatListArchive"},"order":"21"}]}));
    s.apply(&json!({"@type":"updateChatPosition","chat_id":3,"position":{"list":{"@type":"chatListMain"},"order":"0"}}));
    s.apply(&json!({"@type":"updateChatReadInbox","chat_id":5,"unread_count":0}));
    s.take_requests();
    assert_eq!(s.order, [-2, 1, 4]);
    s.switch_list();
    s.take_requests();
    assert_eq!(s.order, [5]);
    assert_eq!(s.dialogs[&5].preview, "new");
    assert_eq!(s.dialogs[&5].unread, 0);
}

#[test]
fn load_chats_stops_at_404_and_never_uses_private_error_text() {
    let mut s = Session::default();
    state(&mut s, "Ready");
    s.load_more();
    let requests = s.take_requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        s.apply(&json!({"@type":"error","code":404,"@extra":request["@extra"]}));
    }
    s.load_more();
    assert!(s.take_requests().is_empty() && s.error.is_none());
    let mut s = Session::default();
    state(&mut s, "Ready");
    let req: Vec<_> = s.take_requests().into_iter().skip(1).collect();
    assert_eq!(req[0]["chat_list"]["@type"], "chatListArchive");
    s.apply(&json!({"@type":"error","code":400,"message":"secret","@extra":req[0]["@extra"]}));
    assert!(!s.error.unwrap().contains("secret"));
}

#[test]
fn late_reply_cannot_repopulate_reopened_chat() {
    let mut s = ready();
    let stale = history(&mut s, 1);
    s.select(-2);
    let requests = s.take_requests();
    assert_eq!(requests[0]["@type"], "closeChat");
    assert_eq!(requests[1]["@type"], "openChat");
    let current = history(&mut s, 1);
    s.apply(&json!({"@type":"messages","@extra":stale,"messages":[message(1,2,"old")]}));
    assert!(s.history.rows.is_empty() && s.history.loading);
    s.apply(&json!({"@type":"messages","@extra":current,"messages":[message(1,3,"current"),message(-2,4,"other")]}));
    assert_eq!(s.history.rows.len(), 1);
    assert_eq!(s.history.rows[&3].body, "current");
}

#[test]
fn pending_page_respects_edits_deletes_and_live_duplicates() {
    let mut s = ready();
    let extra = history(&mut s, 1);
    s.apply(&json!({"@type":"updateMessageContent","chat_id":1,"message_id":1,"new_content":message(1,1,"edited")["content"]}));
    s.apply(
        &json!({"@type":"updateDeleteMessages","chat_id":1,"message_ids":[2],"from_cache":false}),
    );
    s.apply(&json!({"@type":"updateNewMessage","message":message(1,3,"live")}));
    s.apply(&json!({"@type":"messages","@extra":extra,"messages":[message(1,3,"stale"),message(1,2,"removed"),message(1,1,"original")]}));
    assert_eq!(s.history.rows.len(), 2);
    assert_eq!(s.history.rows[&1].body, "edited");
    assert_eq!(s.history.rows[&3].body, "live");
    let next = s.take_requests().pop().unwrap();
    assert_eq!(next["from_message_id"], 1);
    s.apply(&json!({"@type":"messages","@extra":next["@extra"],"messages":[message(1,1,"old")]}));
    assert!(s.history.end);
    s.apply(
        &json!({"@type":"updateDeleteMessages","chat_id":1,"message_ids":[3],"from_cache":true}),
    );
    assert_eq!(s.history.rows.len(), 2);
}

#[test]
fn send_replaces_temporary_id_and_signout_clears_session() {
    let mut s = ready();
    history(&mut s, 1);
    assert!(s.submit("привет"));
    let send = s.take_requests().pop().unwrap();
    assert_eq!(send["input_message_content"]["text"]["text"], "привет");
    let mut pending = message(1, 4, "привет");
    pending["@extra"] = send["@extra"].clone();
    s.apply(&pending);
    s.apply(&json!({"@type":"updateMessageSendSucceeded","old_message_id":4,"message":message(1,5,"привет")}));
    assert_eq!(s.history.rows.len(), 1);
    assert!(s.history.rows.contains_key(&5));
    s.logout();
    assert_eq!(s.take_requests()[0]["@type"], "logOut");
    state(&mut s, "Closing");
    assert!(s.history.rows.is_empty() && s.dialogs.is_empty() && s.order.is_empty());
    assert!(!s.submit("private"));
}

#[test]
fn history_is_bounded_even_when_messages_keep_arriving() {
    let mut s = ready();
    history(&mut s, 1);
    for id in 1..=1300 {
        s.apply(&json!({"@type":"updateNewMessage","message":message(1,id,"test")}));
    }
    assert!(s.history.full());
    assert_eq!(s.history.rows.len(), 1000);
    assert_eq!(s.history.rows.first_key_value().unwrap().0, &301);
}

#[test]
fn qr_refresh_replaces_the_token_and_clears_after_login() {
    let mut s = Session::default();
    state(&mut s, "WaitPhoneNumber");
    s.qr_login();
    assert_eq!(s.take_requests()[0]["@type"], "requestQrCodeAuthentication");
    for token in ["one", "two"] {
        let link = format!("tg://login?token={token}");
        s.apply(&json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateWaitOtherDeviceConfirmation","link":link}}));
        assert_eq!(s.qr_link.as_deref(), Some(link.as_str()));
        assert!(!s.submit("ignored"));
    }
    // The number is entered while Telegram still waits for the code.
    s.back_to_phone();
    assert_eq!(s.stage, Stage::Phone);
    s.take_requests();
    let refresh = json!({"@type":"updateAuthorizationState","authorization_state":{
        "@type":"authorizationStateWaitOtherDeviceConfirmation","link":"tg://login?token=three"}});
    s.apply(&refresh);
    assert_eq!(s.stage, Stage::Phone);
    s.qr_login();
    assert_eq!((s.stage, s.qr_link.as_deref()), (Stage::Qr, Some("tg://login?token=three")));
    assert!(s.take_requests().is_empty());
    s.back_to_phone();
    assert!(s.submit("+79000000000"));
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["@type"], "setAuthenticationPhoneNumber");
    state(&mut s, "WaitPassword");
    assert!(s.qr_link.is_none());
}

#[test]
fn older_history_can_slide_back_and_return_to_the_latest_messages() {
    let mut s = ready();
    let extra = history(&mut s, 1);
    for id in 51..=1050 {
        s.history.insert(&message(1, id, "live"));
    }
    s.apply(&json!({"@type":"messages","@extra":extra,"messages":[message(1,1050,"live")]}));
    s.older();
    let older = s.take_requests().pop().unwrap();
    assert_eq!(older["from_message_id"], 51);
    s.apply(&json!({"@type":"messages","@extra":older["@extra"],"messages":[message(1,51,"live"),message(1,50,"earlier")]}));
    assert!(s.history.has_newer);
    assert_eq!(s.history.rows.len(), 1000);
    assert!(!s.history.rows.contains_key(&1050));
    s.history.insert(&message(1, 1051, "arrived"));
    assert!(!s.history.rows.contains_key(&1051));
    s.newer();
    let newer = s.take_requests().pop().unwrap();
    assert_eq!(newer["from_message_id"], 1049);
    assert_eq!(newer["offset"], -49);
    s.apply(&json!({"@type":"messages","@extra":newer["@extra"],"messages":[message(1,1051,"arrived"),message(1,1050,"live")]}));
    assert!(s.history.rows.contains_key(&1051));
    assert_eq!(s.history.rows.len(), 1000);
    s.latest();
    let current = s.take_requests().pop().unwrap();
    assert_eq!(current["from_message_id"], 0);
    assert!(!s.history.has_newer);
}

#[test]
fn message_search_is_bound_to_query_and_chat() {
    let mut s = ready();
    s.select(-2);
    s.take_requests();
    s.search_messages("test");
    let old = s.take_requests().pop().unwrap();
    assert_eq!(old["@type"], "searchChatMessages");
    assert_eq!(old["chat_id"], -2);
    s.search_messages(" new ");
    let current = s.take_requests().pop().unwrap();
    assert_eq!(current["query"], "new");
    let reply = |request: &Value| {
        json!({"@type":"foundChatMessages","@extra":request["@extra"],
        "messages":[{"chat_id":1,"id":2},{"chat_id":-2,"id":33,"content":{"@type":"messageText","text":{"text":"new"}}}]})
    };
    s.apply(&reply(&old));
    assert!(s.searching && s.message_hits.is_empty());
    s.apply(&reply(&current));
    assert_eq!((s.message_hits.len(), s.message_hits[0].id, s.message_hits[0].body.as_str()), (1, 33, "new"));
    s.search_messages("late");
    let late = s.take_requests().pop().unwrap();
    s.search("");
    s.apply(&reply(&late));
    assert!(s.message_hits.is_empty() && !s.searching);
}

#[test]
fn search_ignores_outdated_results_and_keeps_server_order() {
    let mut s = ready();
    s.search("a");
    let old = s.take_requests().pop().unwrap();
    s.search("abc");
    let current = s.take_requests().pop().unwrap();
    s.apply(&json!({"@type":"chats","@extra":old["@extra"],"chat_ids":[-2]}));
    s.take_requests();
    assert!(s.order.is_empty() && s.searching);
    s.apply(&json!({"@type":"chats","@extra":current["@extra"],"chat_ids":[1,-2]}));
    s.take_requests();
    assert_eq!(s.order, [1, -2]);
    s.search("");
    s.take_requests();
    assert_eq!(s.order, [-2, 1]);
}

#[test]
fn visible_chat_photos_are_bounded_and_ignore_stale_results() {
    let mut s = ready();
    for id in 10..40 {
        chat(&mut s, id, &id.to_string());
        s.apply(&json!({"@type":"updateChatPhoto","chat_id":id,"photo":{"small":{"id":id+100}}}));
    }
    s.take_requests();
    s.select(10);
    let requests = s.visible_photos(0..20);
    assert_eq!(requests.len(), 6);
    assert_eq!(requests[0]["file_id"], 110);
    assert_eq!(requests[1]["file_id"], 139);
    let scrolled = s.visible_photos(8..12);
    assert_eq!(
        scrolled
            .iter()
            .filter(|r| r["@type"] == "cancelDownloadFile")
            .count(),
        5
    );
    assert_eq!(
        scrolled
            .iter()
            .filter(|r| r["@type"] == "downloadFile")
            .count(),
        4
    );
    assert!(s.visible_photos(8..12).is_empty());
    s.apply(&json!({"@type":"updateChatPhoto","chat_id":10,"photo":{"small":{"id":200}}}));
    let path = std::env::temp_dir().join("test-ava.jpg");
    let photo = json!({"@type":"file","id":110,"local":{"is_downloading_completed":true,"path":path},"@extra":requests[0]["@extra"]});
    s.apply(&photo);
    assert!(s.dialogs[&10].photo.is_none());
    let new_request = s.visible_photos(8..12);
    assert_eq!(new_request.len(), 1);
    assert_eq!(new_request[0]["file_id"], 200);
    s.apply(&json!({"@type":"file","id":200,"local":{"is_downloading_completed":true,"path":path},"@extra":new_request[0]["@extra"]}));
    assert_eq!(s.dialogs[&10].photo.as_deref(), Some(path.as_path()));
    let back = s.visible_photos(0..1);
    let recent = back
        .iter()
        .find(|r| r["@type"] == "downloadFile" && r["file_id"] == 139)
        .unwrap();
    s.apply(&download(&requests[1]));
    assert!(s.dialogs[&39].photo.is_none());
    s.apply(&download(recent));
    assert!(s.dialogs[&39].photo.is_some());
    s.apply(&json!({"@type":"updateChatPhoto","chat_id":10,"photo":null}));
    assert!(s.dialogs[&10].photo.is_none());
}

#[test]
fn cached_and_failed_avatars_do_not_start_download_loops() {
    let mut s = ready();
    let path = std::env::temp_dir().join("avatar.jpg");
    s.apply(
        &json!({"@type":"updateChatPhoto","chat_id":1,"photo":{"small":{"id":8,
        "local":{"is_downloading_completed":true,"path":path}}}}),
    );
    s.apply(&json!({"@type":"updateChatPhoto","chat_id":-2,"photo":{"small":{"id":9}}}));
    let requests = s.visible_photos(0..2);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["file_id"], 9);
    s.apply(&json!({"@type":"error","code":400,"@extra":requests[0]["@extra"]}));
    assert!(s.error.is_none());
    assert!(s.visible_photos(0..2).is_empty());
}

#[test]
fn chat_details_follow_tdlib_and_deselect_invalidates_pending_history() {
    let mut s = ready();
    s.apply(
        &json!({"@type":"updateNewChat","chat":{"id":10,"title":"Test",
        "type":{"@type":"chatTypePrivate","user_id":91},
        "last_message":{"id":42,"is_outgoing":true,"date":1700000000},
        "positions":[{"list":{"@type":"chatListMain"},"order":100,"is_pinned":true}]}}),
    );
    s.apply(
        &json!({"@type":"updateUserStatus","user_id":91,"status":{"@type":"userStatusOnline"}}),
    );
    let d = &s.dialogs[&10];
    assert!(s.presence(91).online(1));
    assert!(d.pinned(MAIN) && !d.pinned(ARCHIVE) && d.last_outgoing && !d.last_read());
    assert_eq!(d.last_date, 1700000000);
    s.apply(&json!({"@type":"updateChatReadOutbox","chat_id":10,"last_read_outbox_message_id":42}));
    s.apply(&json!({"@type":"updateChatNotificationSettings","chat_id":10,"notification_settings":{"mute_for":120}}));
    assert!(s.dialogs[&10].last_read() && s.dialogs[&10].muted);
    let extra = history(&mut s, 10);
    s.deselect();
    assert_eq!(s.take_requests()[0]["@type"], "closeChat");
    s.apply(&json!({"@type":"messages","@extra":extra,"messages":[message(10,42,"late")]}));
    assert_eq!(s.history.chat, 0);
    assert!(s.history.rows.is_empty());
}

fn saved_animation(id: i64) -> Value {
    json!({"@type":"animation","duration":8,"width":200,"height":120,
        "animation":{"id":id,"size":1500000},
        "thumbnail":{"format":{"@type":"thumbnailFormatJpeg"},"file":{"id":id+1,"size":2000}}})
}

fn download(request: &Value) -> Value {
    json!({"@type":"file","@extra":request["@extra"],"id":request["file_id"],
        "local":{"is_downloading_completed":true,"path":std::env::temp_dir().join("media.jpg")}})
}

#[test]
fn preview_window_bounds_and_cancels_downloads() {
    let mut s = ready();
    let ids = (1..=90).collect::<Vec<_>>();
    s.previews(&ids);
    let first = s.take_requests();
    assert_eq!(first.len(), 8);
    s.previews(&ids);
    assert!(s.take_requests().is_empty());
    s.apply(&download(&first[0]));
    assert!(s.attachments.previews[&1].is_some());
    s.previews(&ids);
    assert_eq!(s.take_requests()[0]["file_id"], 9);
    s.previews(&ids[60..]);
    let next = s.take_requests();
    assert_eq!(next.len(), 16);
    assert_eq!(
        next.iter()
            .filter(|v| v["@type"] == "cancelDownloadFile")
            .count(),
        8
    );
    assert!(s.attachments.previews.is_empty());
    s.previews(&[]);
    assert_eq!(s.take_requests().len(), 8);
    s.previews(&[2]);
    let recent = s.take_requests();
    s.apply(&download(&first[1]));
    assert!(s.attachments.previews.is_empty());
    s.apply(&download(&recent[0]));
    assert!(s.attachments.previews[&2].is_some());
    s.previews(&[]);
    assert!(s.attachments.previews.is_empty());
}

#[test]
fn saved_gif_send_requires_current_chat_and_selection() {
    let mut s = ready();
    history(&mut s, 1);
    s.gifs(true);
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["@type"], "getSavedAnimations");
    let list =
        json!({"@type":"animations","@extra":request["@extra"],"animations":[saved_animation(7)]});
    s.apply(&list);
    assert_eq!(s.attachments.gifs[0].thumb, Some(8));
    s.send_gif(8);
    assert!(s.take_requests().is_empty());
    s.send_gif(7);
    let send = s.take_requests().pop().unwrap();
    assert_eq!(send["chat_id"], 1);
    let content = &send["input_message_content"];
    assert_eq!(content["@type"], "inputMessageAnimation");
    assert_eq!(content["animation"]["@type"], "inputAnimation");
    assert_eq!(
        content["animation"]["animation"],
        json!({"@type":"inputFileId","id":7})
    );
    // The panel stays open, it is closed by the window.
    s.gifs(false);
    s.apply(&list);
    assert!(s.attachments.gifs.is_empty());
    s.send_gif(7);
    assert!(s.take_requests().iter().all(|request| request["@type"] != "sendMessage"));
}

#[test]
fn changing_chats_cancels_playback_and_ignores_old_replies() {
    let mut s = ready();
    history(&mut s, 1);
    s.gifs(true);
    let list = s.take_requests().pop().unwrap();
    s.open_media(Media::parse(&saved_animation(5)).unwrap());
    let first = s.take_requests().pop().unwrap();
    s.select(-2);
    assert!(
        s.take_requests()
            .iter()
            .any(|r| r["@type"] == "cancelDownloadFile" && r["file_id"] == 5)
    );
    s.apply(
        &json!({"@type":"animations","@extra":list["@extra"],"animations":[saved_animation(1)]}),
    );
    assert!(s.attachments.gifs.is_empty());
    s.open_media(Media::parse(&saved_animation(5)).unwrap());
    let next = s.take_requests().pop().unwrap();
    s.apply(&download(&first));
    assert!(s.attachments.ready.is_none());
    s.apply(&download(&next));
    assert!(s.attachments.ready.is_some());
    state(&mut s, "Closing");
    assert!(s.attachments.active.is_none() && s.attachments.ready.is_none());
}

#[test]
fn edited_attachments_replace_stale_history_and_hide_spoilers() {
    let mut s = ready();
    let extra = history(&mut s, 1);
    let mut content = json!({"@type":"messagePhoto","photo":{"sizes":[
        {"width":1280,"height":720,"photo":{"id":9}},{"width":300,"height":200,"photo":{"id":3}}]}});
    s.apply(
        &json!({"@type":"updateMessageContent","chat_id":1,"message_id":4,"new_content":content}),
    );
    s.apply(&json!({"@type":"messages","@extra":extra,"messages":[message(1,4,"old")]}));
    let photo = s.history.rows[&4].media.as_ref().unwrap();
    assert_eq!((photo.id, photo.thumb), (9, Some(3)));
    content["has_spoiler"] = json!(true);
    s.apply(
        &json!({"@type":"updateMessageContent","chat_id":1,"message_id":4,"new_content":content}),
    );
    assert!(s.history.rows[&4].media.as_ref().unwrap().spoiler);
    content["is_secret"] = json!(true);
    let secret = Media::parse(&content).unwrap();
    assert!(secret.secret && secret.spoiler);
    let mut gif = saved_animation(8);
    gif["thumbnail"]["format"]["@type"] = json!("thumbnailFormatMpeg4");
    assert!(Media::parse(&gif).unwrap().thumb.is_none());
    assert!(
        Media::parse(&json!({"@type":"messageAnimation","animation":gif,"is_secret":true}))
            .is_none()
    );
}

#[test]
fn incoming_call_is_declined_only_once_and_only_by_id() {
    let mut s = ready();
    let pending = json!({"@type":"updateCall","call":{"id":9,"is_outgoing":false,"is_video":true,
        "user_id":42,"state":{"@type":"callStatePending"}}});
    s.apply(&pending);
    assert_eq!(s.incoming.unwrap().user, 42);
    s.decline(8);
    assert!(s.take_requests().is_empty());
    s.decline(9);
    s.apply(&pending);
    s.decline(9);
    let batch = s.take_requests();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0]["@type"], "discardCall");
    assert_eq!(batch[0]["is_video"], true);
    s.apply(&json!({"@type":"error","@extra":batch[0]["@extra"]}));
    assert!(!s.incoming.unwrap().declining);
    s.apply(&json!({"@type":"updateCall","call":{"id":9,"state":{"@type":"callStateDiscarded"}}}));
    assert!(s.incoming.is_none());
    assert_eq!(
        history::preview(&json!({"@type":"messageCall","duration":72})),
        "Звонок · 1:12"
    );
}

#[test]
fn deleted_message_stops_download_and_discards_late_result() {
    let mut s = ready();
    history(&mut s, 1);
    let gif = saved_animation(71);
    s.apply(
        &json!({"@type":"updateNewMessage","message":{"id":100,"chat_id":1,
        "content":{"@type":"messageAnimation","animation":gif}}}),
    );
    s.open_row(100);
    let request = s.take_requests().pop().unwrap();
    s.apply(&json!({"@type":"updateDeleteMessages","chat_id":1,"message_ids":[102]}));
    assert!(s.attachments.active.is_some());
    s.apply(&json!({"@type":"updateDeleteMessages","chat_id":1,"message_ids":[100]}));
    assert_eq!(s.take_requests()[0]["@type"], "cancelDownloadFile");
    s.apply(&download(&request));
    assert!(s.attachments.active.is_none() && s.attachments.ready.is_none());
}

#[test]
fn call_log_paging_ignores_outdated_filters_and_closed_views() {
    let mut s = ready();
    s.call_log(true, false);
    let all = s.take_requests().pop().unwrap();
    assert_eq!(all["@type"], "searchCallMessages");
    s.call_log(true, true);
    let missed = s.take_requests().pop().unwrap();
    assert_eq!(missed["only_missed"], true);
    let mut result = json!({"@type":"foundMessages","@extra":all["@extra"],"next_offset":"abc",
        "messages":[{"chat_id":1,"content":{"@type":"messageCall","discard_reason":{"@type":"callDiscardReasonMissed"}}}]});
    s.apply(&result);
    assert!(s.calls.rows.is_empty() && s.calls.loading);
    result["@extra"] = missed["@extra"].clone();
    s.apply(&result);
    assert!(s.calls.rows[0].missed);
    s.more_calls();
    s.more_calls();
    let page = s.take_requests();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0]["offset"], "abc");
    s.call_log(false, false);
    result["@extra"] = page[0]["@extra"].clone();
    s.apply(&result);
    assert!(!s.calls.open && s.calls.rows.is_empty());
}

#[test]
fn voice_notes_and_movies_use_the_right_telegram_file() {
    for (field, source, kind) in [
        (
            "messageVoiceNote",
            json!({"voice_note":{"voice":{"id":45}}}),
            Kind::Audio,
        ),
        (
            "messageVideoNote",
            json!({"video_note":{"video":{"id":45}}}),
            Kind::Video,
        ),
        (
            "messageVideo",
            json!({"video":{"video":{"id":45}}}),
            Kind::Video,
        ),
        (
            "messageAudio",
            json!({"audio":{"audio":{"id":45}}}),
            Kind::Audio,
        ),
        (
            "messageDocument",
            json!({"document":{"document":{"id":45}}}),
            Kind::Document,
        ),
    ] {
        let mut content = source;
        content["@type"] = json!(field);
        let media = Media::parse(&content).unwrap();
        assert_eq!((media.id, media.kind), (45, kind));
    }
}

fn incoming_video(s: &mut Session, id: i64) {
    s.apply(
        &json!({"@type":"updateCall","call":{"id":id,"user_id":42,"is_video":true,
        "is_outgoing":false,"state":{"@type":"callStatePending"}}}),
    );
}

fn prepare_call(s: &mut Session) -> (u64, Value) {
    let ticket = s.active.as_ref().unwrap().state().ticket;
    s.notice(
        ticket,
        calls::Notice::Prepared(json!({"@type":"callProtocol","library_versions":["13.0.0"]})),
    );
    (ticket, s.take_requests().pop().unwrap())
}

#[test]
fn incoming_video_can_be_answered_without_camera() {
    use calls::{Command, Notice};
    let mut s = ready();
    incoming_video(&mut s, 4);
    s.answer(5, true);
    assert!(s.active.is_none());
    s.answer(4, false);
    let (ticket, answer) = prepare_call(&mut s);
    assert_eq!(answer["@type"], "acceptCall");
    assert_eq!(answer["call_id"], 4);
    s.apply(&json!({"@type":"updateNewCallSignalingData","call_id":4,"data":"AQI="}));
    s.apply(&json!({"@type":"updateNewCallSignalingData","call_id":9,"data":"AwQ="}));
    let event = json!({"@type":"updateCall","call":{"id":4,"user_id":42,"is_outgoing":false,"state":{
        "@type":"callStateReady","emojis":["🎧","📞","🌲","🐱"],"allow_p2p":false}}});
    s.apply(&event);
    s.apply(&event);
    let c = s.active.as_mut().unwrap();
    let commands = c.take_commands();
    assert!(
        matches!(commands.as_slice(),[Command::Connect{id:4,outgoing:false,video:false,state},Command::Signal(d)] if state["allow_p2p"]==false && d==&[1,2])
    );
    s.notice(ticket, Notice::Media(komaru_calls::MediaEvent::Connected));
    assert!(calls::status(s.active.as_ref().unwrap()).contains("🎧 📞 🌲 🐱"));
    s.toggle_mute(ticket);
    s.toggle_mute(ticket);
    s.toggle_camera(ticket);
    assert!(matches!(
        s.active.as_mut().unwrap().take_commands().as_slice(),
        [Command::Mute(true), Command::Camera(true)]
    ));
    s.notice(ticket, Notice::Media(komaru_calls::MediaEvent::Muted(true)));
    s.notice(
        ticket,
        Notice::Media(komaru_calls::MediaEvent::Camera(true)),
    );
    assert!(
        s.active
            .as_ref()
            .is_some_and(|c| c.state().camera && c.state().muted)
    );
    s.notice(ticket, Notice::Signal(vec![1, 2]));
    let signal = s.take_requests().pop().unwrap();
    assert_eq!(signal["@type"], "sendCallSignalingData");
    assert_eq!(signal["data"], "AQI=");
    s.hangup(ticket, None);
    assert!(s.active.is_none());
    let discard = s.take_requests().pop().unwrap();
    assert_eq!(discard["call_id"], 4);
    assert_eq!(discard["is_video"], true);
    assert_eq!(discard["is_disconnected"], false);
}

#[test]
fn canceled_outgoing_call_cannot_attach_to_next_call() {
    use calls::{Command, Notice};
    let mut s = ready();
    s.dial(42, false);
    let (ticket, first) = prepare_call(&mut s);
    assert_eq!(first["@type"], "createCall");
    assert_eq!(first["user_id"], 42);
    s.hangup(ticket, None);
    s.dial(42, true);
    let (next, second) = prepare_call(&mut s);
    for id in [5, 6] {
        s.apply(&json!({"@type":"updateCall","call":{"id":id,"is_outgoing":true,"user_id":42,"state":{"@type":"callStatePending"}}}));
    }
    s.apply(&json!({"@type":"callId","id":5,"@extra":first["@extra"]}));
    assert_eq!(s.take_requests()[0]["call_id"], 5);
    s.apply(&json!({"@type":"updateNewCallSignalingData","call_id":6,"data":"AA=="}));
    s.apply(&json!({"@type":"updateCall","call":{"id":6,"is_outgoing":true,"user_id":42,"state":{"@type":"callStateReady"}}}));
    s.apply(&json!({"@type":"callId","id":6,"@extra":second["@extra"]}));
    s.notice(ticket, Notice::Failed("stale"));
    s.apply(&json!({"@type":"updateCall","call":{"id":5,"state":{"@type":"callStateDiscarded"}}}));
    assert!(matches!(
        s.active.as_mut().unwrap().take_commands().as_slice(),
        [
            Command::Connect {
                id: 6,
                outgoing: true,
                video: true,
                ..
            },
            Command::Signal(_)
        ]
    ));
    s.notice(next, Notice::Failed("test"));
    let end = s.take_requests().pop().unwrap();
    assert_eq!(end["call_id"], 6);
    assert_eq!(end["is_disconnected"], true);
}

#[test]
fn calls_require_explicit_local_action_and_stop_on_logout() {
    let mut s = ready();
    s.apply(&json!({"@type":"updateOption","name":"my_id","value":{"value":"35"}}));
    s.apply(&json!({"@type":"updateUser","user":{"id":17,"type":{"@type":"userTypeBot"}}}));
    assert!(!s.can_dial(35) && !s.can_dial(17));
    incoming_video(&mut s, 15);
    s.apply(&json!({"@type":"updateCall","call":{"id":15,"is_outgoing":false,"user_id":42,"state":{"@type":"callStateReady"}}}));
    assert!(s.incoming.is_none() && s.active.is_none());
    incoming_video(&mut s, 16);
    s.answer(16, true);
    let (ticket, _) = prepare_call(&mut s);
    s.logout();
    let requests = s.take_requests();
    assert_eq!(requests[0]["@type"], "discardCall");
    assert_eq!(requests[1]["@type"], "logOut");
    s.notice(
        ticket,
        calls::Notice::Media(komaru_calls::MediaEvent::Connected),
    );
    assert!(s.active.is_none());
}

#[test]
fn drafts_sync_and_recover_without_overwriting_newer_text() {
    let mut s = ready();
    history(&mut s, 1);
    let incoming = json!({"@type":"updateChatDraftMessage","chat_id":1,
        "draft_message":{"@type":"draftMessage","content":{"@type":"draftMessageContentText",
        "text":{"text":"remote"}},"reply_to":{"@type":"inputMessageReplyToMessage","message_id":14}}});
    s.apply(&incoming);
    assert_eq!(s.draft().unwrap().reply, Some(14));
    let draft = Draft {
        custom: vec![],
        text: "первый\nвторой".into(),
        reply: Some(14),
    };
    assert!(s.change_draft(draft.clone()));
    s.save_draft(1);
    let save = s.take_requests().pop().unwrap();
    assert_eq!(save["@type"], "setChatDraftMessage");
    assert_eq!(save["draft_message"]["content"]["text"]["text"], draft.text);
    assert!(s.unsaved_drafts());
    s.apply(&incoming);
    assert_eq!(s.draft().unwrap().text, draft.text);
    s.apply(&json!({"@type":"ok","@extra":save["@extra"]}));
    assert!(!s.unsaved_drafts());
    assert!(s.submit(&draft.text));
    let send = s.take_requests().pop().unwrap();
    assert_eq!(send["reply_to"]["message_id"], 14);
    assert_eq!(send["input_message_content"]["clear_draft"], true);
    assert!(s.draft().unwrap().text.is_empty());
    history(&mut s, -2);
    s.apply(&json!({"@type":"error","@extra":send["@extra"],"code":400}));
    assert!(s.draft().unwrap().text.is_empty());
    assert_eq!(s.dialogs[&1].draft().text, draft.text);
    history(&mut s, 1);
    assert!(s.submit("again"));
    let send = s.take_requests().pop().unwrap();
    assert!(s.change_draft(Draft {
        custom: vec![],
        text: "new".into(),
        reply: None
    }));
    s.apply(&json!({"@type":"error","@extra":send["@extra"],"code":400}));
    assert_eq!(s.draft().unwrap().text, "new");
    s.change_draft(Draft::default());
    s.deselect();
    assert_eq!(s.take_requests()[0]["draft_message"], Value::Null);
}

#[test]
fn unsupported_drafts_survive_chat_switches() {
    let mut s = ready();
    history(&mut s, 1);
    s.apply(&json!({"@type":"updateChatDraftMessage","chat_id":1,
        "draft_message":{"content":{"@type":"draftMessageContentVideoNote"}}}));
    assert!(s.dialogs[&1].protected_draft());
    assert!(!s.change_draft(Draft::default()));
    s.deselect();
    assert!(
        s.take_requests()
            .iter()
            .all(|r| r["@type"] != "setChatDraftMessage")
    );
}

#[test]
fn pinned_jump_ignores_stale_chats_and_tracks_edits_and_deletes() {
    let mut s = ready();
    s.select(1);
    let req = s.take_requests();
    let extra = &req
        .iter()
        .find(|r| r["@type"] == "getChatPinnedMessage")
        .unwrap()["@extra"];
    let mut pinned = message(1, 77, "pin");
    pinned["@extra"] = extra.clone();
    s.apply(&pinned);
    assert_eq!(s.pinned.as_ref().unwrap().0, 77);
    s.jump_to(77);
    let req = s.take_requests().pop().unwrap();
    assert_eq!(req["from_message_id"], 77);
    assert!(req["offset"].as_i64().unwrap() < 0);
    s.apply(&json!({"@type":"updateNewMessage","message":message(1,900,"newer")}));
    assert!(s.history.rows.is_empty());
    let mut response = message(1, 78, "response");
    response["reply_to"] = json!({"@type":"messageReplyToMessage","chat_id":1,"message_id":77});
    s.apply(&json!({"@type":"messages","@extra":req["@extra"],"messages":[pinned,response]}));
    assert!(s.history.has_newer);
    assert_eq!(s.history.rows[&78].reply, Some(77));
    s.apply(&json!({"@type":"updateMessageContent","chat_id":1,"message_id":77,"new_content":message(1,77,"fixed")["content"]}));
    assert_eq!(s.pinned.as_ref().unwrap().1, "fixed");
    s.apply(&json!({"@type":"updateDeleteMessages","chat_id":1,"message_ids":[77]}));
    assert!(s.pinned.is_none());
    history(&mut s, -2);
    s.apply(&pinned);
    assert!(s.pinned.is_none());
}

#[test]
fn scrolling_away_stops_only_the_active_animation_and_rejects_late_downloads() {
    let mut s = ready();
    history(&mut s, 1);
    let gif = Media::parse(&saved_animation(7)).unwrap();
    s.open_media(gif.clone());
    let first = s.take_requests().pop().unwrap();
    assert!(s.attachments.playing_animation(7, None));
    assert!(!s.attachments.playing_animation(7, Some(7)));
    assert!(!s.stop_hidden_animation(true));
    assert!(s.stop_hidden_animation(false));
    assert_eq!(s.take_requests()[0]["@type"], "cancelDownloadFile");
    s.open_media(gif.clone());
    s.apply(&download(&first));
    assert!(s.attachments.ready.is_none());
    let request = s.take_requests().pop().unwrap();
    s.apply(&download(&request));
    assert!(s.attachments.ready.is_some());
    assert!(s.stop_hidden_animation(false));
    assert!(s.attachments.ready.is_none() && s.attachments.active.is_none());
    s.open_media(Media {
        kind: Kind::Audio,
        ..gif
    });
    assert!(!s.stop_hidden_animation(false));
    assert!(s.attachments.active.is_some());
}

#[test]
fn profile_track_follows_user_updates_and_hides_on_chat_change() {
    let mut s = ready();
    s.apply(&json!({"@type":"updateNewChat","chat":{"id":3,"type":{"@type":"chatTypePrivate","user_id":4}}}));
    history(&mut s, 3);
    s.profile(true);
    let req = s.take_requests().into_iter().find(|r| r["@type"] == "getUserFullInfo").unwrap();
    assert_eq!(req["user_id"], 4);
    let data = json!({"@type":"userFullInfo","@extra":req["@extra"],"bio":{"text":"Bio"},
        "first_profile_audio":{"@type":"audio","title":"Long track","performer":"Band","audio":{"id":84},"duration":123}});
    s.apply(&data);
    assert_eq!(s.profile.own.about.as_ref().unwrap().body, "Bio");
    assert_eq!(s.profile.own.audio.as_ref().unwrap().title, "Band — Long track");
    s.apply(&json!({"@type":"updateUserFullInfo","user_id":4,"user_full_info":{"bio":{"text":"Updated"}}}));
    s.apply(&data);
    assert_eq!(s.profile.own.about.as_ref().unwrap().body, "Updated");
    assert!(s.profile.own.audio.is_none());
    history(&mut s, 1);
    s.apply(&data);
    assert!(s.profile.own.audio.is_none() && s.profile.own.about.is_none());
}

#[test]
fn shared_country_codes_and_search() {
    let list = auth::countries(&json!([
        {"country_code":"KZ","name":"Kazakhstan","calling_codes":["7"]},
        {"country_code":"RU","name":"Russian Federation","calling_codes":["7"]},
        {"country_code":"CA","name":"Canada","calling_codes":["1"]},
        {"country_code":"US","name":"United States","calling_codes":["1"]},
        {"country_code":"BN","name":"Brunei","calling_codes":["673"]},
        {"country_code":"BS","name":"Bahamas","calling_codes":["1242"]}
    ]));
    for q in ["Россия", " рФ ", "RU", "russ"] {
        assert_eq!(
            Country::search(&list, q).next().unwrap().1.name,
            "Russian Federation"
        );
    }
    assert_eq!(Country::search(&list, "+7").count(), 2);
    assert!(Country::resolve(&list, "7", None).is_none());
    assert!(Country::resolve(&list, "1", None).is_none());
    assert_eq!(
        Country::resolve(&list, "79", None).unwrap().name,
        "Russian Federation"
    );
    assert_eq!(
        Country::resolve(&list, "77", None).unwrap().name,
        "Kazakhstan"
    );
    assert_eq!(
        Country::resolve(&list, "1242", None).unwrap().name,
        "Bahamas"
    );
    let manual = Country::search(&list, "RU").next().map(|(i, _)| i);
    assert_eq!(
        Country::resolve(&list, "7", manual).unwrap().name,
        "Russian Federation"
    );
    assert_eq!(Country::prefix(&list, "7"), Some("7"));
}

#[test]
fn desktop_shortcuts_follow_chat_order_and_preserve_drafts() {
    let mut s = ready();
    s.apply(&json!({"@type":"updateOption","name":"my_id","value":{"value":"35"}}));
    s.apply(
        &json!({"@type":"updateNewChat","chat":{"id":35,"title":"Saved",
        "type":{"@type":"chatTypePrivate","user_id":35},
        "positions":[{"list":{"@type":"chatListMain"},"order":"99","is_pinned":true}]}}),
    );
    s.take_requests();
    assert_eq!(s.shortcut_chat(ChatTarget::Saved), Some(35));
    assert_eq!(s.shortcut_chat(ChatTarget::Pinned(0)), Some(35));
    assert_eq!(s.shortcut_chat(ChatTarget::Pinned(1)), None);
    assert_eq!(s.shortcut_chat(ChatTarget::First), Some(35));
    assert_eq!(s.shortcut_chat(ChatTarget::Last), Some(1));
    s.select(35);
    s.change_draft(Draft {
        custom: vec![],
        text: "draft".into(),
        reply: None,
    });
    assert_eq!(s.shortcut_chat(ChatTarget::Previous), None);
    s.select(s.shortcut_chat(ChatTarget::Next).unwrap());
    assert_eq!(s.history.chat, -2);
    s.select(s.shortcut_chat(ChatTarget::Previous).unwrap());
    assert_eq!(s.draft().unwrap().text, "draft");
}

#[test]
fn message_menu_and_edit_ignore_stale_results_and_preserve_formatting() {
    let mut s = ready();
    let extra = history(&mut s, 1);
    let mut bold = message(1, 11, "bold");
    bold["content"]["text"]["entities"] =
        json!([{"offset":0,"length":4,"type":{"@type":"textEntityTypeBold"}}]);
    let mut link = message(1, 12, "https://example.com");
    link["content"]["text"]["entities"] =
        json!([{"offset":0,"length":19,"type":{"@type":"textEntityTypeUrl"}}]);
    link["content"]["link_preview_options"] =
        json!({"@type":"linkPreviewOptions","is_disabled":true});
    s.apply(&json!({"@type":"messages","@extra":extra,"messages":[link,bold]}));
    s.take_requests();
    let properties = |request: &Value| {
        json!({"@type":"messageProperties","@extra":request["@extra"],"can_be_edited":true,
        "can_be_saved":true,"can_be_deleted_only_for_self":true})
    };

    assert!(!s.open_message_menu(99));
    assert!(s.open_message_menu(11));
    let first = s.take_requests().pop().unwrap();
    assert_eq!(first["@type"], "getMessageProperties");
    assert!(s.open_message_menu(12));
    let second = s.take_requests().pop().unwrap();
    s.apply(&properties(&first));
    assert!(s.message_menu.as_ref().unwrap().loading);
    s.apply(&properties(&second));
    let menu = s.message_menu.as_ref().unwrap();
    assert!(menu.can_edit && menu.delete_for_self && !menu.delete_for_all);
    assert_eq!(s.begin_edit().as_deref(), Some("https://example.com"));
    s.save_edit("   ");
    assert!(s.take_requests().is_empty());
    s.save_edit("changed");
    s.save_edit("twice");
    let requests = s.take_requests();
    assert_eq!(requests.len(), 1);
    let edit = &requests[0];
    assert_eq!(edit["@type"], "editMessageText");
    assert_eq!(edit["message_id"], 12);
    let content = &edit["input_message_content"];
    assert_eq!(content["text"]["text"], "changed");
    assert_eq!(content["link_preview_options"]["is_disabled"], true);
    s.apply(&json!({"@type":"error","code":400,"@extra":edit["@extra"]}));
    assert!(s.error.is_some() && !s.editing.as_ref().unwrap().busy);
    s.save_edit("https://example.com");
    assert!(s.editing.is_none() && s.take_requests().is_empty());

    assert!(s.open_message_menu(11));
    let request = s.take_requests().pop().unwrap();
    s.apply(&properties(&request));
    assert!(s.begin_edit().is_none() && s.editing.is_none());

    assert!(s.open_message_menu(12));
    let request = s.take_requests().pop().unwrap();
    s.apply(&properties(&request));
    s.begin_edit().unwrap();
    history(&mut s, -2);
    assert!(s.editing.is_none());

    s.delete_message(1, 12, false);
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["@type"], "deleteMessages");
    assert_eq!(request["chat_id"], 1);
    assert_eq!(request["message_ids"], json!([12]));
    assert_eq!(request["revoke"], false);
}

#[test]
fn proxy_settings_ignore_stale_lists() {
    let mut s = Session::default();
    state(&mut s, "WaitPhoneNumber");
    s.take_requests();
    let secret = "8561944064fc730cbfa4473562d8ec59";
    let proxy = komaru_core::proxy::parse(&format!("127.0.0.1:666:{secret}")).unwrap();
    s.add_proxy(&proxy, Source::Own);
    let add = s.take_requests().pop().unwrap();
    assert_eq!(add["@type"], "addProxy");
    assert_eq!(add["enable"], true);
    assert_eq!(add["proxy"]["port"], 666);
    assert_eq!(add["proxy"]["type"]["secret"], secret);
    s.apply(&json!({"@type":"addedProxy","@extra":add["@extra"]}));
    let old = s.take_requests().pop().unwrap();
    s.load_proxies();
    let list = s.take_requests().pop().unwrap();
    let entry = json!([{"id":3,"is_enabled":true,"proxy":add["proxy"]}]);
    s.apply(&json!({"@type":"addedProxies","@extra":old["@extra"],"proxies":entry}));
    assert!(s.proxies.is_empty());
    s.apply(&json!({"@type":"addedProxies","@extra":list["@extra"],"proxies":entry}));
    assert_eq!((s.proxies[0].kind(), &*s.proxies[0].address()), ("MTPROTO", "127.0.0.1:666"));
    assert!(s.has_proxy(&proxy));
    let ping = s.take_requests().pop().unwrap();
    assert_eq!(ping["@type"], "pingProxy");
    s.apply(&json!({"@type":"seconds","seconds":0.0421,"@extra":ping["@extra"]}));
    assert_eq!(s.proxies[0].ping, Ping::Available(42));
    s.use_proxy(None);
    s.delete_proxy(3, true);
    let requests = s.take_requests();
    assert_eq!(requests[0]["@type"], "disableProxy");
    assert_eq!(requests[1]["proxy_id"], 3);
}

#[test]
fn secret_photos_tell_when_they_are_opened() {
    let mut s = ready();
    let extra = history(&mut s, 1);
    let mut own = message(1, 4, "");
    own["content"] = json!({"@type":"messagePhoto","is_secret":true,"photo":{"sizes":[{"width":640,"height":480,"photo":{"id":9}}]}});
    own["self_destruct_type"] = json!({"@type":"messageSelfDestructTypeTimer","self_destruct_time":30});
    s.apply(&json!({"@type":"messages","@extra":extra,"messages":[own]}));
    assert_eq!(s.history.rows[&4].once, Some(Once { seconds: 30, until: None }));
    s.take_requests();
    s.open_gallery(4);
    let asked = s.take_requests();
    assert!(asked.iter().all(|r| r["@type"] != "openMessageContent"));
    let file = asked.iter().find(|r| r["@type"] == "downloadFile").unwrap();
    s.apply(&download(file));
    let opened: Vec<_> = s.take_requests().into_iter().filter(|r| r["@type"] == "openMessageContent").collect();
    assert_eq!(opened.len(), 1);
    assert_eq!((&opened[0]["chat_id"], &opened[0]["message_id"]), (&json!(1), &json!(4)));
    s.apply(&json!({"@type":"updateMessageContentOpened","chat_id":1,"message_id":4}));
    assert!(s.history.rows[&4].once.unwrap().until.is_some());
    s.apply(&json!({"@type":"updateMessageContent","chat_id":1,"message_id":4,"new_content":{"@type":"messageExpiredPhoto"}}));
    assert!(s.history.rows[&4].media.is_none() && s.attachments.active.is_some());
    s.stop_media();
    assert!(s.attachments.active.is_none());
}

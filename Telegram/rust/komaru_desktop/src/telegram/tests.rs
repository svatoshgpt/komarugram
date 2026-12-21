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
    let request = s.take_requests().pop().unwrap();
    assert_eq!(request["@type"], "getCountries");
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
    state(&mut s, "WaitOtherDeviceConfirmation");
    s.back_to_phone();
    assert_eq!(s.take_requests()[0]["@type"], "restartQrLogin");
    state(&mut s, "WaitPhoneNumber");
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
    assert_eq!(s.take_requests().len(), 1);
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
    assert_eq!(requests.len(), 1);
    s.apply(&json!({"@type":"error","code":404,"@extra":requests[0]["@extra"]}));
    s.load_more();
    assert!(s.take_requests().is_empty() && s.error.is_none());
    s.switch_list();
    let req = s.take_requests();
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

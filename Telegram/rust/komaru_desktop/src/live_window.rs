mod actions;
mod agents;
mod album;
mod calculator;
mod blobs;
mod calls;
mod calendar;
mod calendar_math;
mod composer;
mod forms;
mod create;
mod manage;
mod conversation;
mod dialogs;
pub(crate) mod emoji;
mod extras;
mod folders;
mod forum;
mod input;
mod keyboard;
mod intro;
mod layout_check;
mod main_menu;
mod message;
mod my_gifts;
mod my_profile;
mod notifications;
mod once;
pub use notifications::only_notices;
mod phone;
mod balance;
mod contact;
mod place;
mod poll;
mod poll_math;
mod profile;
mod scrollbar;
pub mod original;
mod popups;
mod proxy;
mod search;
mod select_math;
mod selecting;
mod floating_date;
mod fireworks;
mod listen_bar;
mod listen_math;
mod share;
mod suggest;
mod selector;
mod settings;
mod settings_account;
mod settings_komaru;
mod spoiler;
mod spoiler_mess;
mod story_post;
mod themes;
mod title;
mod top_bar;
mod viewer;
mod voice_bar;
mod waveform;
mod visuals;
mod widgets;

use gpui::{
    Context, Div, FocusHandle, IntoElement, ListAlignment, ListState, Render, Window, div, list,
    prelude::*, rgb,
};
use input::Editor;
use original::px;
use komaru_desktop::telegram::{Connection, Country, Session, Stage};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub enum Restart {
    Update(komaru_desktop::update::Pending),
    Profile,
}

pub type Install = std::rc::Rc<std::cell::RefCell<Option<Restart>>>;

pub struct LiveWindow {
    install: Install,
    pending: Option<komaru_desktop::update::Pending>,
    update_progress: Option<komaru_desktop::update::Progress>,
    update_failed: bool,
    ringtone: Option<calls::Ringtone>,
    call: Option<calls::CallView>,
    connection: Option<Connection>,
    photos: gpui::Entity<visuals::Photos>,
    viewport_rows: usize,
    narrow: bool,
    side_profile: bool,
    third_width: f32,
    /// The width of the list of chats.
    list_width: f32,
    /// The column that is resized.
    resizing: Option<usize>,
    suggest: suggest::List,
    creating: Option<create::Form>,
    attach_at: Option<gpui::Point<gpui::Pixels>>,
    management: Option<manage::EditorBox>,
    share: Option<share::Picker>,
    forwarding: share::Forwarding,
    selector: selector::Selector,
    notifications: notifications::Stack,
    chat_menu: Option<top_bar::Menu>,
    /// Messages with spoilers that are shown.
    revealed: std::collections::HashSet<i64>,
    /// By messages with polls.
    polls: std::collections::HashMap<i64, poll::Choice>,
    menu: bool,
    menu_position: gpui::Point<gpui::Pixels>,
    settings: bool,
    section: settings::Section,
    settings_menu: bool,
    settings_scroll: gpui::ScrollHandle,
    mine_scroll: gpui::ScrollHandle,
    mine_width: std::cell::Cell<f32>,
    profile_scroll: gpui::ScrollHandle,
    /// Where the profile was before a part of it was opened.
    profile_places: Vec<gpui::Point<gpui::Pixels>>,
    mine: my_profile::Extra,
    settings_focus: FocusHandle,
    field: Option<popups::Field>,
    popup: Option<popups::Popup>,
    slides: popups::Slides,
    device_names: Option<[Vec<String>; 3]>,
    lists: komaru_desktop::preferences::Lists,
    filters: komaru_core::filter::Set,
    preferences: komaru_desktop::preferences::Preferences,
    viewer: viewer::Viewer,
    profile_open: bool,
    away_from_bottom: bool,
    search_revision: u64,
    session: Session,
    editor: Editor,
    draft_revision: u64,
    calculator: calculator::Calculator,
    search_mode: bool,
    in_chat_search: bool,
    focus: FocusHandle,
    chats: ListState,
    hovered_chat: Option<i64>,
    hovered_topic: Option<i64>,
    /// The group whose topics are in the list.
    open_forum: Option<i64>,
    accounts_open: bool,
    toast: Option<gpui::SharedString>,
    toast_revision: u64,
    recent_chats: Vec<i64>,
    switching: Option<(Vec<i64>, usize)>,
    messages: ListState,
    selecting: selecting::Selecting,
    voice: voice_bar::Voice,
    scroll_date: std::cell::RefCell<selecting::ScrollDate>,
    /// The message with the date that is drawn over the list.
    floating: std::cell::Cell<Option<usize>>,
    visible: Vec<Arc<komaru_desktop::telegram::Row>>,
    confirm_logout: bool,
    saved_phone: Option<Editor>,
    phone: intro::Phone,
    agents: agents::Agents,
    /// The window for pictures of it.
    handle: Option<isize>,
    /// The last message is going to be edited.
    quick_edit: bool,
    proxies: proxy::Proxies,
    selected_country: Option<usize>,
    badges: crate::peer_name::Badges,
}

impl Drop for LiveWindow {
    fn drop(&mut self) {
        self.call.take();
        if let Some(active) = &self.session.active {
            self.session.hangup(active.state().ticket, None);
        }
        self.session.save_draft(self.session.history.chat);
        if let Some(connection) = &self.connection {
            for request in self.session.take_requests() {
                if request["@type"] == "setChatDraftMessage" || request["@type"] == "discardCall" {
                    let _ = connection.send(request);
                }
            }
        }
    }
}

impl LiveWindow {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        install: Install,
        after_update: bool,
        update_failed: bool,
    ) -> Self {
        if komaru_desktop::update::current_build().is_some() && !update_failed {
            cx.spawn(async move |view, cx| {
                let mut delay = if after_update { 3600 } else { 15 };
                loop {
                    cx.background_executor()
                        .timer(Duration::from_secs(delay))
                        .await;
                    if view.upgrade().is_none() {
                        return;
                    }
                    let (tx, rx) = async_channel::bounded(1);
                    let task = cx.background_executor().spawn(async move {
                        komaru_desktop::update::check(|progress| {
                            let _ = tx.force_send(progress);
                        })
                    });
                    while let Ok(progress) = rx.recv().await {
                        if view
                            .update(cx, |v, cx| {
                                v.update_progress = Some(progress);
                                cx.notify();
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    let result = task.await;
                    let _ = view.update(cx, |v, cx| {
                        if v.update_progress.take().is_some() {
                            cx.notify();
                        }
                    });
                    match result {
                        Ok(Some(pending)) => {
                            let _ = view.update(cx, |view, cx| {
                                view.pending = Some(pending);
                                cx.notify();
                            });
                            break;
                        }
                        Ok(None) => delay = 3600,
                        Err(_) => delay = 900,
                    }
                }
            })
            .detach();
        }
        let preferences = komaru_desktop::preferences::Preferences::load();
        let connection = Connection::for_profile(preferences.second_profile);
        cx.spawn(async move |view, cx| {
            loop {
                for developers in [true, false] {
                    let result = cx
                        .background_executor()
                        .spawn(async move { komaru_desktop::badges::fetch(developers) })
                        .await;
                    if view
                        .update(cx, |shell, cx| {
                            if let Some(list) = result {
                                let slot = if developers {
                                    &mut shell.badges.developers
                                } else {
                                    &mut shell.badges.supporters
                                };
                                if *slot != list {
                                    *slot = list;
                                    cx.notify();
                                }
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                cx.background_executor()
                    .timer(Duration::from_secs(600))
                    .await;
                if view.upgrade().is_none() {
                    return;
                }
            }
        })
        .detach();
        // Texts about visits change by themselves.
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let shown = view.update(cx, |v, cx| {
                    if v.session.history.chat != 0 {
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
        let events = connection.events();
        cx.spawn(async move |view, cx| {
            while let Ok(first) = events.recv().await {
                cx.background_executor()
                    .timer(Duration::from_millis(12))
                    .await;
                let batch = std::iter::once(first)
                    .chain(std::iter::from_fn(|| events.try_recv().ok()))
                    .take(128);
                if view
                    .update(cx, |window, cx| window.apply_events(batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut view = Self::workspace(
            window,
            cx,
            Some(connection),
            install,
            update_failed,
            preferences,
        );
        view.lists = komaru_desktop::preferences::Lists::load();
        view.use_lists();
        view.badges.hidden = preferences.hide_badges;
        view.sync_agents(cx);
        view
    }

    fn workspace(
        window: &mut Window,
        cx: &mut Context<Self>,
        connection: Option<Connection>,
        install: Install,
        update_failed: bool,
        preferences: komaru_desktop::preferences::Preferences,
    ) -> Self {
        visuals::apply_theme(preferences);
        if preferences.streamer {
            main_menu::hide_from_capture(window, true);
        }
        widgets::start_ticks(cx);
        let focus = cx.focus_handle();
        focus.focus(window);
        let chats = ListState::new(0, ListAlignment::Top, px(120.0));
        let messages = ListState::new(0, ListAlignment::Bottom, px(240.0));
        let view = cx.weak_entity();
        chats.set_scroll_handler(move |event, _, cx| {
            let view = view.clone();
            let end = event.visible_range.end;
            cx.defer(move |cx| {
                let _ = view.update(cx, |v, cx| v.chats_scrolled(end, cx));
            });
        });
        let view = cx.weak_entity();
        messages.set_scroll_handler(move |event, _, cx| {
            let view = view.clone();
            let range = event.visible_range.clone();
            let count = event.count;
            let away = event.is_scrolled;
            cx.defer(move |cx| {
                let _ = view.update(cx, |v, cx| {
                    if count == v.visible.len() {
                        v.messages_scrolled(away, range.end, cx);
                    }
                });
            });
        });
        Self {
            install,
            photos: visuals::Photos::new(cx),
            viewport_rows: 0,
            narrow: false,
            side_profile: false,
            third_width: 0.,
            list_width: 0.,
            resizing: None,
            suggest: Default::default(),
            creating: None,
            attach_at: None,
            management: None,
            share: None,
            forwarding: Default::default(),
            selector: Default::default(),
            notifications: Default::default(),
            chat_menu: None,
            revealed: Default::default(),
            polls: Default::default(),
            menu: false,
            menu_position: Default::default(),
            settings: false,
            section: Default::default(),
            settings_menu: false,
            settings_scroll: Default::default(),
            mine_scroll: Default::default(),
            mine_width: Default::default(),
            profile_scroll: Default::default(),
            profile_places: Default::default(),
            mine: Default::default(),
            settings_focus: cx.focus_handle(),
            field: None,
            popup: None,
            slides: Default::default(),
            device_names: None,
            lists: Default::default(),
            filters: Default::default(),
            preferences,
            viewer: Default::default(),
            profile_open: false,
            away_from_bottom: false,
            search_revision: 0,
            pending: None,
            update_progress: None,
            update_failed,
            ringtone: None,
            call: None,
            connection,
            session: Session::default(),
            editor: Editor::default(),
            draft_revision: 0,
            calculator: Default::default(),
            search_mode: false,
            in_chat_search: false,
            focus,
            chats,
            hovered_chat: None,
            hovered_topic: None,
            open_forum: None,
            accounts_open: false,
            toast: None,
            toast_revision: 0,
            recent_chats: Vec::new(),
            switching: None,
            messages,
            selecting: Default::default(),
            voice: Default::default(),
            scroll_date: Default::default(),
            floating: Default::default(),
            visible: Vec::new(),
            confirm_logout: false,
            saved_phone: None,
            phone: Default::default(),
            agents: Default::default(),
            handle: main_menu::handle(window),
            quick_edit: false,
            proxies: Default::default(),
            selected_country: None,
            badges: Default::default(),
        }
    }

    fn apply_events(
        &mut self,
        events: impl Iterator<Item = Result<serde_json::Value, &'static str>>,
        cx: &mut Context<Self>,
    ) {
        let stage = self.session.stage;
        let editing = self.session.editing.is_some();
        let mut changed = false;
        for result in events {
            match result {
                Ok(event) => {
                    changed |= self.session.apply(&event);
                    if event["@type"] == "updateNewMessage" {
                        self.notify_message(&event["message"], cx);
                    }
                }
                Err(message) => {
                    self.session.stage = Stage::Unsupported;
                    self.session.error = Some(message.into());
                    changed = true;
                }
            }
        }
        if stage != self.session.stage {
            self.clear_notifications(cx);
            if self.session.stage == Stage::Ready {
                self.session.load_account("scopes");
            }
            self.recent_chats.clear();
            self.open_forum = None;
            self.switching = None;
            self.editor = Editor::default();
            self.confirm_logout = false;
            self.settings = false;
            self.session.close_mine();
            self.viewer.reset(cx);
            self.photos = visuals::Photos::new(cx);
            self.search_mode = false;
            self.in_chat_search = false;
            self.menu = false;
            self.profile_open = false;
            self.away_from_bottom = false;
            self.draft_revision += 1;
            self.calculator = Default::default();
            self.saved_phone = None;
            self.phone.reset();
            self.field = None;
            self.popup = None;
            self.selected_country = None;
            self.session.request_countries();
        }
        if editing && self.session.editing.is_none() {
            self.finish_edit(cx);
        }
        self.show_notice(cx);
        if stage != self.session.stage && stage == Stage::Starting {
            self.session.load_proxies();
            changed = true;
        }
        self.sync_proxies(cx);
        self.sync_intro(cx);
        self.sync_quick_edit(cx);
        self.sync_agent_answers(cx);
        self.sync_links(cx);
        if let Some(id) = self.session.take_day() {
            self.jump_to(id, cx);
        }
        self.sync_share(cx);
        self.sync_management(cx);
        self.sync_creation(cx);
        if changed {
            self.restore_draft();
            self.refresh(cx);
        }
    }

    fn flush_requests(&mut self, cx: &mut Context<Self>) {
        for request in self.session.take_requests() {
            if request["@extra"]["kind"] == "auth"
                && let Some(seq) = request["@extra"]["seq"].as_u64()
            {
                cx.spawn(async move |view, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(30))
                        .await;
                    let _ = view.update(cx, |view, cx| {
                        if view.session.expire_auth(seq) {
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            let extra = request["@extra"].clone();
            if let Some(connection) = &self.connection
                && let Err(message) = connection.send(request)
            {
                self.session
                    .apply(&serde_json::json!({"@type":"error","@extra":extra}));
                self.session.error = Some(message.into());
                self.session.busy = false;
                if extra["kind"] == "send" {
                    self.restore_draft();
                }
            }
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.settle_polls();
        let place = komaru_style::locationSize;
        self.session.ask_maps((place.width as i64, place.height as i64), original::ui_scale() * original::real_scale());
        self.session.ask_authors();
        self.session.ask_custom();
        self.session.ask_topics();
        self.flush_requests(cx);
        self.sync_call(cx);
        if self.session.stage == Stage::Ready {
            self.update_player(cx);
        }
        let count = self.session.order.len();
        let old = self.chats.item_count();
        if count != old {
            self.chats
                .splice(old.min(count)..old, count.saturating_sub(old));
        }
        self.request_photos();
        self.session.account.ghost = self.ghost();
        let rows: Vec<_> =
            self.session.history.rows.values().filter(|row| !self.filtered(row)).cloned().collect();
        let prefix = self
            .visible
            .iter()
            .zip(&rows)
            .take_while(|(a, b)| Arc::ptr_eq(a, b))
            .count();
        if prefix != rows.len() || prefix != self.visible.len() {
            let suffix = self
                .visible
                .iter()
                .rev()
                .zip(rows.iter().rev())
                .take(self.visible.len().min(rows.len()) - prefix)
                .take_while(|(a, b)| Arc::ptr_eq(a, b))
                .count();
            let top = self.messages.logical_scroll_top();
            let anchor = self.visible.get(top.item_ix).map(|row| row.id);
            self.messages.splice(
                prefix..self.visible.len() - suffix,
                rows.len() - prefix - suffix,
            );
            if let Some(id) = anchor
                && let Some(item_ix) = rows.iter().position(|row| row.id == id)
            {
                self.messages.scroll_to(gpui::ListOffset { item_ix, ..top });
            }
            self.visible = rows;
        }
        self.check_selection();
        self.check_voice(cx);
        if !self.session.history.loading
            && let Some(id) = self.session.history.jump.take()
            && let Some(item_ix) = self.visible.iter().position(|row| row.id == id)
        {
            let item_ix = self.album(item_ix).start;
            self.messages.scroll_to(gpui::ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
            self.away_from_bottom = true;
        }
        cx.notify();
    }

    fn restore_draft(&mut self) {
        if self.session.stage != Stage::Ready
            || self.search_mode
            || self.editor.composing()
            || self.session.editing.is_some()
            || self.borrowed()
        {
            return;
        }
        let text = self.session.draft().map_or("", |draft| draft.text.as_str());
        let custom = self.session.draft().map_or(&[][..], |draft| draft.custom.as_slice());
        if self.editor.value != text || self.editor.custom != custom {
            self.editor = Editor::from_text(text);
            self.editor.custom = custom.to_vec();
            self.calculator.awaiting = None;
            self.calculator.results = Default::default();
        }
    }

    fn set_reply(&mut self, reply: Option<i64>, cx: &mut Context<Self>) {
        self.cancel_forced_reply(reply, cx);
        if self.search_mode || self.session.history.chat == 0 {
            return;
        }
        self.cancel_edit(cx);
        if self.session.change_draft(komaru_desktop::telegram::Draft {
            custom: self.editor.custom.clone(),
            text: self.editor.value.clone(),
            reply,
        }) {
            self.session.save_draft(self.session.history.chat);
            self.refresh(cx);
        }
    }

    fn jump_to(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.session.history.rows.contains_key(&id) {
            self.messages.reset(0);
            self.visible.clear();
        }
        self.session.jump_to(id);
        self.refresh(cx);
    }

    fn draft_changed(&mut self, cx: &mut Context<Self>) {
        if self.session.stage != Stage::Ready
            || self.search_mode
            || self.editor.composing()
            || self.session.editing.is_some()
            || self.borrowed()
        {
            return;
        }
        let chat = self.session.history.chat;
        if !self.editor.value.is_empty() {
            self.session.typed();
        }
        if !self.session.change_draft(komaru_desktop::telegram::Draft {
            custom: self.editor.custom.clone(),
            text: self.editor.value.clone(),
            reply: self.session.draft().and_then(|d| d.reply),
        }) {
            return;
        }
        self.draft_revision += 1;
        let revision = self.draft_revision;
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                // By `kSaveCloudDraftIdleTimeout`, it is also saved when the chat is left.
                .timer(Duration::from_secs(14))
                .await;
            let _ = view.update(cx, |v, cx| {
                if v.draft_revision == revision && v.session.history.chat == chat {
                    v.session.save_draft(chat);
                    v.flush_requests(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn chats_scrolled(&mut self, end: usize, cx: &mut Context<Self>) {
        if !self.search_mode && self.session.more_available() && end + 5 >= self.session.order.len() {
            self.session.load_more();
            self.refresh(cx);
        } else {
            self.request_photos();
        }
    }

    fn messages_scrolled(&mut self, away: bool, end: usize, cx: &mut Context<Self>) {
        if self.visible.is_empty() {
            return;
        }
        let changed = self.away_from_bottom != away;
        self.away_from_bottom = away;
        let h = &self.session.history;
        if !h.loading && away && self.messages.logical_scroll_top().item_ix < 5 && !h.end {
            self.session.older();
            self.refresh(cx);
        } else if !h.loading && (!away || end + 5 >= self.visible.len()) && h.has_newer {
            self.session.newer();
            self.refresh(cx);
        } else if changed {
            cx.notify();
        }
    }

    fn toggle_search(&mut self, cx: &mut Context<Self>) {
        if !self.search_mode {
            self.cancel_edit(cx);
        }
        if self.search_mode {
            self.editor = Editor::from_text(self.session.draft().map_or("", |d| d.text.as_str()));
            self.editor.custom = self.session.draft().map(|d| d.custom.clone()).unwrap_or_default();
            self.session.search.tab = Default::default();
            self.session.search("");
        } else {
            self.session.save_draft(self.session.history.chat);
            self.editor = Editor::default();
        }
        self.profile_open = false;
        self.session.profile(false);
        self.search_mode = !self.search_mode;
        self.in_chat_search = false;
        self.calculate(false, cx);
        self.session.call_log(false, false);
        self.menu = false;
        self.search_revision = self.search_revision.wrapping_add(1);
        self.chats.reset(0);
        self.refresh(cx);
    }

    /// Opens a chat, topics are shown at first when it has them.
    fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        self.session.close_mine();
        if !self.session.is_forum(id) {
            return self.open_chat(id, 0, cx);
        }
        self.switching = None;
        if self.search_mode {
            self.toggle_search(cx);
        }
        self.menu = false;
        self.hovered_topic = None;
        self.open_forum = if self.open_forum == Some(id) { None } else { Some(id) };
        self.session.load_topics(id);
        self.chats.reset(0);
        self.refresh(cx);
    }

    fn open_chat(&mut self, id: i64, topic: i64, cx: &mut Context<Self>) {
        self.switching = None;
        if !self.session.dialogs.contains_key(&id) {
            return;
        }
        self.recent_chats.retain(|&old| old != id);
        self.recent_chats.insert(0, id);
        self.recent_chats.truncate(8);
        if self.search_mode {
            self.toggle_search(cx);
        }
        self.profile_open = false;
        self.session.profile(false);
        self.menu = false;
        if self.session.history.chat != id || self.session.history.topic != topic {
            self.close_chat_forms();
            self.revealed.clear();
            self.viewer.reveals = Default::default();
            self.polls.clear();
            self.away_from_bottom = false;
            self.editor = Editor::default();
            self.messages.reset(0);
            self.visible.clear();
            if topic == 0 {
                self.session.select(id);
            } else {
                self.session.select_topic(id, topic);
            }
            self.calculator.awaiting = None;
            self.calculator.results = Default::default();
            self.restore_draft();
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    fn switch_label(&self) -> &'static str {
        if self.preferences.second_profile {
            self.preferences
                .text("Открыть основной аккаунт", "Switch to primary account")
        } else {
            self.preferences
                .text("Открыть второй аккаунт", "Switch to second account")
        }
    }

    fn switch_profile(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.connection.is_none() || self.session.busy {
            return;
        }
        self.session.save_draft(self.session.history.chat);
        self.flush_requests(cx);
        let p = self.preferences;
        self.ask(
            p.text(
                "KomaruGram перезапустится. Текущий аккаунт останется авторизованным.",
                "KomaruGram will restart. You will stay signed in to the current account.",
            ),
            p.text("Переключить", "Switch"),
            |v, cx| {
                let p = v.preferences;
                let mut next = p;
                next.second_profile = !next.second_profile;
                let problem = if v.session.active.is_some() || v.session.incoming.is_some() {
                    p.text("Сначала завершите звонок", "End the call first")
                } else if v.session.busy || v.session.unsaved_drafts() || v.editor.composing() {
                    p.text(
                        "Дождитесь сохранения черновиков и завершения запросов",
                        "Wait for drafts to be saved and requests to finish",
                    )
                } else if next.save().is_err() {
                    p.text("Не удалось сохранить выбор аккаунта", "Could not save your account selection")
                } else {
                    v.install.replace(Some(Restart::Profile));
                    return cx.quit();
                };
                v.session.error = Some(problem.into());
                cx.notify();
            },
            cx,
        );
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        if self.session.active.is_some() {
            self.session.error = Some(
                self.preferences
                    .text(
                        "Завершите звонок перед обновлением",
                        "End the call before updating",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        if let Some(pending) = self.pending.take() {
            self.install.replace(Some(Restart::Update(pending)));
            cx.quit();
        }
    }

    fn request_restart(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let has_drafts = self.session.unsaved_drafts() || self.editor.composing();
        if !has_drafts {
            self.install_update(cx);
            return;
        }
        let p = self.preferences;
        self.ask(
            p.text(
                "Ещё не все черновики сохранены. При перезапуске последние изменения могут потеряться.",
                "Some drafts are still being saved. Restarting now may discard recent changes.",
            ),
            p.text("Перезапустить", "Restart"),
            |v, cx| v.install_update(cx),
            cx,
        );
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.field.is_some() {
            self.accept_popup(cx);
            return;
        }
        if self.saved_phone.is_some() {
            let results = {
                let mut matches =
                    Country::search(&self.session.countries, &self.editor.value).map(|(i, _)| i);
                (matches.next(), matches.next())
            };
            if let (Some(i), None) = results {
                self.choose_country(i, cx);
            }
            return;
        }
        if self.session.stage == Stage::Phone {
            return self.submit_phone(cx);
        }
        if self.search_mode {
            self.search_revision = self.search_revision.wrapping_add(1);
            if self.in_chat_search {
                self.session.search_messages(&self.editor.value);
            } else {
                self.session.search(&self.editor.value);
            }
            self.chats.reset(0);
        } else if self.session.editing.is_some() {
            self.session.save_edit_with_custom(&self.editor.value, &self.editor.custom);
            if self.session.editing.is_none() {
                self.finish_edit(cx);
            }
        } else if self.submit_composer() && self.session.stage == Stage::Ready {
            if self.preferences.read_after_send {
                self.session.read_history(true);
            }
            self.editor = Editor::default();
            self.calculator.awaiting = None;
            self.calculator.results = Default::default();
        }
        self.refresh(cx);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(phone) = self.saved_phone.take() {
            self.editor = phone;
        } else {
            self.session.back_to_phone();
            self.editor = Editor::default();
        }
        self.refresh(cx);
    }

    fn countries(&self, cx: &mut Context<Self>) -> Div {
        let search = self.input(cx);
        let rows = Country::search(&self.session.countries, &self.editor.value)
            .map(|(i, country)| {
                div()
                    .id(("country", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .h(px(36.))
                    .pl(px(22.))
                    .pr_4()
                    .gap_2()
                    .hover(|s| s.bg(rgb(visuals::colors::hover())))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(country.name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(rgb(visuals::colors::accent()))
                            .child(format!("+{}", country.code)),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.choose_country(i, cx);
                    }))
            })
            .collect::<Vec<_>>();
        let empty = rows.is_empty();
        div()
            .flex()
            .flex_col()
            .w(px(380.))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .rounded_xl()
            .bg(rgb(visuals::colors::panel()))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .child(
                        original::icon_button("country-back", komaru_style::infoTopBarBack)
                            .on_click(cx.listener(|v, _, _, cx| v.back(cx))),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(self.preferences.text("Выберите страну", "Choose a country")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .mx_4()
                    .mb_3()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .rounded_full()
                    .bg(rgb(visuals::colors::field()))
                    .child(original::glyph(komaru_style::topBarSearch.icon))
                    .child(search),
            )
            .child(
                div()
                    .id("country-list")
                    .overflow_y_scroll()
                    .min_h_0()
                    .h(px(324.))
                    .pb_2()
                    .when(empty, |s| {
                        s.child(
                            div()
                                .py_4()
                                .text_center()
                                .text_color(rgb(visuals::colors::muted()))
                                .child(
                                    self.preferences
                                        .text("Страна не найдена", "No country found"),
                                ),
                        )
                    })
                    .children(rows),
            )
    }

    fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = !self.menu;
        self.accounts_open = false;
        if self.menu {
            self.session.request_my_chat();
            self.flush_requests(cx);
        }
        self.session.call_log(false, false);
        self.settings = false;
        self.confirm_logout = false;
        self.request_photos();
        cx.notify();
    }

    fn toggle_profile(&mut self, cx: &mut Context<Self>) {
        self.profile_open = !self.profile_open;
        self.selector.column &= !self.profile_open;
        self.profile_scroll = Default::default();
        self.profile_places.clear();
        self.session.profile(self.profile_open);
        self.refresh(cx);
    }

    fn close_chat(&mut self, cx: &mut Context<Self>) {
        if self.search_mode {
            self.toggle_search(cx);
        }
        self.session.save_draft(self.session.history.chat);
        self.editor = Editor::default();
        self.close_chat_forms();
        self.session.deselect();
        self.profile_open = false;
        self.away_from_bottom = false;
        self.messages.reset(0);
        self.visible.clear();
        self.refresh(cx);
    }

    fn search_changed(&mut self, cx: &mut Context<Self>) {
        if self.field.is_some() {
            cx.notify();
            return;
        }
        if !self.search_mode {
            self.draft_changed(cx);
            return;
        }
        self.search_revision = self.search_revision.wrapping_add(1);
        let rev = self.search_revision;
        if !self.editor.value.trim().is_empty() {
            if self.in_chat_search {
                self.session.search_messages("");
            } else {
                self.session.local_search(&self.editor.value);
            }
            self.refresh(cx);
        }
        if self.editor.value.trim().is_empty() {
            self.submit(cx);
            return;
        }
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(280))
                .await;
            let _ = view.update(cx, |v, cx| {
                if v.search_mode && v.search_revision == rev {
                    v.submit(cx);
                }
            });
        })
        .detach();
    }

    fn request_photos(&mut self) {
        if self.menu || (self.narrow && self.session.history.chat != 0 && !self.search_mode) {
            self.send_photos(0..0);
        } else {
            let start = self.chats.logical_scroll_top().item_ix;
            self.send_photos(start..start.saturating_add(self.viewport_rows));
        }
    }

    fn send_photos(&mut self, range: std::ops::Range<usize>) {
        let Some(connection) = &self.connection else {
            return;
        };
        for request in self.session.visible_photos(range) {
            let extra = request["@extra"].clone();
            if connection.send(request).is_err() {
                self.session
                    .apply(&serde_json::json!({"@type":"error","@extra":extra}));
            }
        }
    }
}

impl Render for LiveWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(px(16.));
        original::set_scale(window.scale_factor());
        widgets::next_frame(self.preferences.no_animations, cx);
        self.presence(window, cx);
        self.sync_suggest(cx);
        let body = self.body(window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(|v, event: &gpui::KeyDownEvent, window, cx| {
                if v.window_shortcut(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(title::title(window))
            .child(div().relative().flex_1().min_h_0().child(body))
    }
}

impl LiveWindow {
    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(
                cx.listener(|v, event: &gpui::ModifiersChangedEvent, _, cx| {
                    if !event.modifiers.control && v.switching.is_some() {
                        v.finish_switch(true, cx);
                    }
                }),
            )
            .bg(rgb(visuals::colors::back()))
            .text_color(rgb(visuals::colors::text()));
        if let Some(pending) = &self.pending {
            root = root.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .bg(rgb(visuals::colors::field()))
                    .px_4()
                    .py_2()
                    .gap_3()
                    .child(div().truncate().child(if self.preferences.english {
                        format!("Update {} is ready", pending.build())
                    } else {
                        format!("Обновление {} готово", pending.build())
                    }))
                    .child(
                        button(
                            "update",
                            self.preferences
                                .text("Обновить и перезапустить", "Update and restart"),
                        )
                        .on_click(
                            cx.listener(|view, _, window, cx| view.request_restart(window, cx)),
                        ),
                    ),
            );
        } else if let Some(progress) = self.update_progress {
            use komaru_desktop::update::Progress;
            let label = match progress {
                Progress::Download { updater, percent } => format!(
                    "{} {} · {percent} %",
                    self.preferences.text("Скачивание", "Downloading"),
                    if updater { "Updater" } else { "KomaruGram" }
                ),
                Progress::Verifying => self
                    .preferences
                    .text("Проверка обновления…", "Verifying update…")
                    .to_owned(),
            };
            root = root.child(
                div()
                    .flex_shrink_0()
                    .bg(rgb(visuals::colors::panel()))
                    .px_4()
                    .py_2()
                    .text_color(rgb(visuals::colors::accent()))
                    .child(label),
            );
        } else if self.update_failed {
            root = root.child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_2()
                    .child(self.preferences.text(
                        "Не удалось обновить KomaruGram. Запущена предыдущая версия.",
                        "KomaruGram could not update. The previous version is running.",
                    ))
                    .child(
                        button("dismiss-update", self.preferences.text("Закрыть", "Close"))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.update_failed = false;
                                cx.notify();
                            })),
                    ),
            );
        }
        if self.settings && self.field.is_none() && !self.settings_focus.is_focused(window) {
            self.settings_focus.focus(window);
        } else if (!self.settings || self.field.is_some()) && self.settings_focus.is_focused(window) {
            self.focus.focus(window);
        }
        if self.session.stage != Stage::Ready {
            return root
                .relative()
                .font_family(original::FAMILY)
                .text_color(original::color(komaru_style::windowFg))
                .child(self.intro(window, cx).min_h_0().flex_1())
                .children(self.connection_state(cx))
                .children(self.settings_layer(window, cx))
                .children(self.proxy_layer(window, cx))
                .children(self.popup_alone(window, cx))
                .children(self.toast());
        }
        self.viewer.quiet = !window.is_window_active() && self.connection.is_some();
        self.observe_tiles(cx);
        self.poll_timer(cx);
        self.tick_voice(cx);
        self.watch_stories(cx);
        self.watch_profile(cx);
        self.show_custom();
        original::set_scale(window.scale_factor());
        emoji::set_space(message::space_width(window));
        let strip = self.strip_width();
        let width = original::unscaled(window.viewport_size().width) - strip;
        let narrow = width < komaru_style::columnMinimalWidthLeft + komaru_style::columnMinimalWidthMain;
        let count = ((original::unscaled(window.viewport_size().height)
            - title::title_height(window)
            - visuals::HEADER
            - if self.search_mode || self.session.list() > 0 { 0. } else { visuals::ROW })
            / visuals::ROW)
            .ceil()
            .clamp(1., 64.) as usize
            + 1;
        if count != self.viewport_rows || narrow != self.narrow {
            self.viewport_rows = count;
            self.narrow = narrow;
            self.request_photos();
        }
        let show_list = !narrow || self.session.history.chat == 0 || self.search_mode;
        let sidebar = if narrow { width } else { self.list_width(width) };
        self.list_width = sidebar;
        let left = width - sidebar;
        let least = komaru_style::columnMinimalWidthMain + komaru_style::columnMinimalWidthThird;
        self.side_profile = !narrow && left >= least;
        self.third_width = match self.preferences.columns[1] {
            0 => komaru_style::emojiPanWidth,
            own => f32::from(own),
        }
        .clamp(komaru_style::columnMinimalWidthThird, komaru_style::columnMaximalWidthThird)
        .min(left - komaru_style::columnMinimalWidthMain);
        if self.selector.popup && self.side_profile && !self.profile_open {
            self.selector.popup = false;
            self.selector.column = true;
        }
        if self.selector.column && !self.side_profile {
            // There is no place for the column any more.
            self.selector.column = false;
            self.selector.popup = true;
        }
        let selector = if self.selector.column {
            self.third_width - komaru_style::lineWidth
        } else {
            komaru_style::emojiPanWidth.min(left.max(width.min(left + sidebar)) - 8.)
        };
        self.build_selector(selector);
        root = root
            .image_cache(self.photos.clone())
            .text_size(px(14.))
            .line_height(px(20.))
            .font_family(original::FAMILY)
            .bg(rgb(visuals::colors::back()))
            .text_color(rgb(visuals::colors::text()));
        if self.session.active.is_some() {
            root = root.child(self.active_call(cx));
        } else if self.session.incoming.is_some() {
            root = root.child(self.incoming(cx));
        }
        if let Some(error) = &self.session.error {
            root = root.child(
                div()
                    .px_4()
                    .py_1()
                    .bg(rgb(visuals::colors::panel()))
                    .text_color(rgb(0xffad98))
                    .child(error.clone()),
            );
        }
        let mut workspace = div().flex().flex_1().min_h_0().overflow_hidden();
        if show_list {
            workspace = workspace.children(self.folder_strip(cx));
            workspace =
                workspace.child(div()
                    .relative()
                    .w(px(sidebar))
                    .flex_shrink_0()
                    .child(self.dialogs(cx))
                    .when(!narrow, |s| s.child(self.column_edge(0, cx))));
        }
        if !narrow || !show_list {
            workspace = workspace.child(self.history(
                if narrow { width } else { width - sidebar },
                narrow,
                window,
                cx,
            ));
        }
        root.child(workspace)
            .when_some(self.switching.as_ref(), |s, (ids, index)| {
                s.child(self.switch_panel(ids, *index, cx))
            })
            .children(self.message_menu(cx))
            .children(self.profile_layer(window, cx))
            .children(self.chat_menu_layer(cx))
            .children(self.my_profile_layer(window, cx))
            .children(self.media_layer(cx))
            .children(self.main_menu(cx))
            .when(!narrow || show_list, |s| s.children(self.connection_state(cx)))
            .children(self.settings_layer(window, cx))
            .children(self.proxy_layer(window, cx))
            .children(self.attach_layer(cx))
            .children(self.creation_layer(window, cx))
            .children(self.management_layer(window, cx))
            .children(self.popup_alone(window, cx))
            .children(self.share_layer(window, cx))
            .children(self.toast())
    }

    /// The width of the list of chats, by `computeDialogsWidth`.
    fn list_width(&self, width: f32) -> f32 {
        const RATIO: f32 = 5. / 14.;
        let own = match self.preferences.columns[0] {
            0 => (width * RATIO).round(),
            own => f32::from(own),
        };
        let most = (width - komaru_style::columnMinimalWidthMain).min(komaru_style::columnMaximalWidthLeft);
        own.clamp(komaru_style::columnMinimalWidthLeft, most.max(komaru_style::columnMinimalWidthLeft))
    }

    /// The edge of a column that can be moved.
    fn column_edge(&self, column: usize, cx: &mut Context<Self>) -> Div {
        let view = cx.entity();
        let width = px(komaru_style::historyResizeWidth);
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(width)
            .map(|s| if column == 0 { s.right_0() } else { s.left_0() })
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, _, _, _| v.resizing = Some(column)),
            )
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            let full = window.viewport_size().width;
                            view.update(cx, |v, cx| {
                                if v.resizing != Some(column) {
                                    return;
                                }
                                if !event.dragging() {
                                    v.resizing = None;
                                    return v.save_preferences(cx);
                                }
                                let strip = v.strip_width();
                                let x = original::unscaled(event.position.x) - strip;
                                let full = original::unscaled(full) - strip;
                                let own = if column == 0 { x } else { full - x };
                                v.preferences.columns[column] = own.clamp(1., 4000.) as u16;
                                if column == 0 {
                                    v.preferences.columns[0] = v.list_width(full) as u16;
                                }
                                cx.notify();
                            });
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    /// A box when there is nothing else over the window.
    fn popup_alone(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.settings || self.proxies.open {
            return None;
        }
        let height = original::unscaled(window.viewport_size().height) - title::title_height(window);
        self.popup_layer(height, cx)
    }
}

fn auth_link(id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .justify_center()
        .text_color(rgb(visuals::colors::accent()))
        .cursor_pointer()
        .child(underlined(label))
}

/// Text with a line under it when the pointer is over. The style of a hovered
/// element takes the place of its whole text style, so it is a separate one.
fn underlined(text: impl Into<gpui::SharedString>) -> gpui::Stateful<Div> {
    div().id("text").hover(|s| s.underline()).child(text.into())
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .px_3()
        .py_2()
        .rounded_md()
        .flex_shrink_0()
        .bg(rgb(visuals::colors::button()))
        .hover(|s| s.bg(rgb(visuals::colors::button_over())))
        .child(label)
}

fn local_date(timestamp: i64) -> String {
    if timestamp <= 0 {
        return String::new();
    }
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = (timestamp.clamp(0, i32::MAX as i64) as u64 + 11644473600) * 10000000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    if unsafe {
        FileTimeToSystemTime(&ft, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    } {
        format!(
            "{:02}.{:02}.{}  {:02}:{:02}",
            local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute
        )
    } else {
        String::new()
    }
}

fn qr_code(link: Option<&str>, preferences: komaru_desktop::preferences::Preferences) -> Div {
    use gpui::{Bounds, canvas, fill, point, size};
    let Some(qr) = link.and_then(|link| qrcode::QrCode::new(link).ok()) else {
        return div()
            .child(preferences.text("Не удалось получить QR-код", "Could not load QR code"));
    };
    let width = qr.width();
    let module = px((232.0 / (width + 8) as f32).floor().max(1.0));
    let side = module * (width + 8) as f32;
    div().flex().justify_center().child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.paint_quad(fill(bounds, rgb(0xffffff)));
                for y in 0..width {
                    for x in 0..width {
                        if qr[(x, y)] == qrcode::Color::Dark {
                            let origin = bounds.origin
                                + point(module * (x + 4) as f32, module * (y + 4) as f32);
                            window.paint_quad(fill(
                                Bounds::new(origin, size(module, module)),
                                rgb(0x000000),
                            ));
                        }
                    }
                }
            },
        )
        .w(side)
        .h(side),
    )
}

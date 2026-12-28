use super::input::{FieldEvent, ShortField};
use super::original::{color, elided, glyph, icon_button, line, unscaled};
use super::popups::{box_button, box_card, box_title, check_mark};
use super::*;
use komaru_style as st;

use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Forwarding {
    drafts: HashMap<(i64, i64), Draft>,
    sending: Option<(i64, i64)>,
    saved: bool,
}

struct Draft {
    from: i64,
    ids: Vec<i64>,
    authors: String,
    preview: String,
    captions: bool,
    copy: bool,
    remove: bool,
}

pub(super) struct Picker {
    forum: Option<i64>,
    context: Option<(i64,gpui::Point<gpui::Pixels>)>,
    from: i64,
    ids: Vec<i64>,
    field: gpui::Entity<ShortField>,
    comment: gpui::Entity<ShortField>,
    chosen: Vec<i64>,
    copy: bool,
    remove: bool,
    captions: bool,
    focus: bool,
    revision: usize,
}

impl LiveWindow {
    pub(super) fn open_share(&mut self, from: i64, messages: Vec<i64>, cx: &mut Context<Self>) {
        if self.share.is_some() || self.session.share.sending || messages.is_empty() || self.session.stage != Stage::Ready {
            return;
        }
        self.close_message_menu(cx);
        self.session.reset_share();
        self.session.request_my_chat();
        let hint = self.preferences.text("Поиск", "Search");
        let field = cx.new(|cx| ShortField::new(hint, Some(self.focus.clone()), cx));
        cx.subscribe(&field, |v, field, event, cx| {
            let Some(picker) = &mut v.share else { return };
            if picker.field != field {
                return;
            }
            match event {
                FieldEvent::Changed(query) => {
                    picker.revision += 1;
                    v.session.search_share(query);
                    v.flush_requests(cx);
                }
                FieldEvent::Escape => v.close_share(cx),
                FieldEvent::Submit(_) => (),
            }
            cx.notify();
        }).detach();
        let captions = messages.iter().any(|id| self.session.history.rows.get(id)
            .is_some_and(|row| row.media.is_some() && !row.body.is_empty()));
        let hint=self.preferences.text("Комментарий","Comment");
        let comment=cx.new(|cx|ShortField::new(hint,Some(self.focus.clone()),cx));
        cx.subscribe(&comment,|v,_,event,cx|match event {
            FieldEvent::Escape=>v.close_share(cx),
            FieldEvent::Submit(_)=>v.submit_recipients(cx),
            _=>()
        }).detach();
        self.share = Some(Picker {
            comment,
            from, ids: messages, field, forum: None, context: None, chosen: Vec::new(), copy: false, remove: false,
            captions, focus: true, revision: 0,
        });
        self.flush_requests(cx);
        cx.notify();
    }

    fn submit_recipients(&mut self,cx:&mut Context<Self>) {
        if let Some(b)=&self.share && self.connection.is_some() && !b.chosen.is_empty() {
            self.session.forward_commented(b.from,b.ids.clone(),&b.chosen,b.copy,b.remove,b.comment.read(cx).value());
            self.flush_requests(cx);
            cx.notify();
        }
    }

    fn close_share(&mut self, cx: &mut Context<Self>) {
        if self.session.share.sending && !self.session.share_finished() { return; }
        self.share = None;
        self.session.reset_share();
        cx.notify();
    }

    fn share_chips(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let picker = self.share.as_ref().filter(|b| !b.chosen.is_empty())?;
        let style = st::defaultMultiSelect;
        let item = style.item;
        let mine = self.session.my_chat();
        Some(div().id("selected-recipients").flex().flex_shrink_0().overflow_x_scroll()
            .px(px(style.padding.left)).gap(px(style.itemSkip))
            .children(picker.chosen.iter().copied().filter_map(|id| {
                let d = self.session.dialogs.get(&id)?;
                let name = if mine == Some(id) {
                    self.preferences.text("Избранное", "Saved Messages").to_owned()
                } else {
                    d.title.clone()
                };
                Some(div().id(("chosen", id as u64)).flex().items_center().flex_shrink_0()
                    .gap(px(item.padding.left)).max_w(px(item.maxWidth)).h(px(item.height))
                    .pr(px(item.padding.right)).rounded_full().bg(color(item.textBg))
                    .text_color(color(item.textFg)).cursor_pointer()
                    .hover(|s| s.bg(color(item.textActiveBg)).text_color(color(item.textActiveFg)))
                    .child(if mine == Some(id) {
                        dialogs::special_userpic(dialogs::saved_icon(item.height), item.height)
                    } else {
                        visuals::avatar(id, d, item.height)
                    })
                    .child(line(item.style.font).flex().min_w_0().child(elided(name)))
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_recipient(id, cx))))
            })))
    }

    fn toggle_recipient(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.share && !self.session.share.sending && self.session.share.error.is_none() {
            if let Some(i) = picker.chosen.iter().position(|&chat| chat == id) {
                picker.chosen.remove(i);
            } else {
                picker.chosen.push(id);
            }
            cx.notify();
        }
    }

    pub(super) fn sync_share(&mut self, cx: &mut Context<Self>) {
        if self.session.stage != Stage::Ready {
            self.forwarding = Default::default();
            self.share = None;
            self.session.reset_share();
        } else if self.session.share_finished() {
            if let Some(key) = self.forwarding.sending.take() {
                self.forwarding.drafts.remove(&key);
            }
            if std::mem::take(&mut self.forwarding.saved) {
                self.show_toast(self.preferences.text("Переслано в Избранное", "Forwarded to Saved Messages"), cx);
            }
            self.close_share(cx);
            self.clear_selection(cx);
        } else if let Some(error) = self.session.share.error.clone() && self.share.is_none() {
            self.forwarding.sending = None;
            self.forwarding.saved = false;
            self.session.reset_share();
            self.show_toast(error, cx);
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_forward(&mut self) {
        self.forwarding.drafts.insert(self.forward_key(),Draft {
            from:101,ids:vec![1,2,8],authors:"Анна и Максим".into(),preview:String::new(),
            captions:true,copy:false,remove:false,
        });
    }

    fn forward_key(&self) -> (i64, i64) {
        (self.session.history.chat, self.session.history.topic)
    }

    pub(super) fn has_forward(&self) -> bool {
        !self.search_mode && self.session.editing.is_none()
            && self.forwarding.drafts.contains_key(&self.forward_key())
    }

    pub(super) fn submit_composer(&mut self) -> bool {
        let key = self.forward_key();
        let Some(d) = self.forwarding.drafts.get(&key) else {
            return self.session.submit(&self.editor.value);
        };
        if self.connection.is_none() {return false;}
        if self.session.submit_forward(d.from, d.ids.clone(), d.copy, d.remove, &self.editor.value) {
            self.forwarding.sending = Some(key);
            return true;
        }
        false
    }

    fn choose_recipient(&mut self, id: i64, topic: i64, multi: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.share.as_mut() else { return };
        if self.session.share.sending || self.session.share.error.is_some() { return; }
        b.context = None;
        let forum = self.session.group(id).is_some_and(|g| g.forum);
        if multi || !b.chosen.is_empty() {
            if !forum || b.chosen.is_empty() {
                self.toggle_recipient(id, cx);
            }
            return;
        }
        if forum && topic == 0 {
            b.forum = Some(id);
            self.session.load_topics(id);
            self.flush_requests(cx);
            cx.notify();
            return;
        }
        let b = self.share.take().unwrap();
        self.focus.focus(window);
        self.session.reset_share();
        if self.session.my_chat() == Some(id) && b.from != id {
            if self.connection.is_none() {
                self.show_toast(self.preferences.text("Режим предпросмотра","Preview mode"),cx);
                return;
            }
            self.forwarding.saved = true;
            self.session.forward(b.from, b.ids, &[id], b.copy, b.remove);
            self.flush_requests(cx);
            self.sync_share(cx);
            cx.notify();
            return;
        }
        let mut names = Vec::new();
        for row in b.ids.iter().filter_map(|id| self.session.history.rows.get(id)) {
            let name = row.forward.as_ref().map(|f| self.forward_name(f))
                .or_else(|| message::sender(row).map(|who| self.session.peer_name(who).to_owned())).unwrap_or_default();
            if !name.is_empty() && !names.contains(&name) { names.push(name); }
        }
        let authors = match names.as_slice() {
            [] => self.session.dialogs[&b.from].title.clone(),
            [a] => a.clone(),
            [a,b] => format!("{a} {} {b}", self.preferences.text("и", "and")),
            [a,..] => format!("{a} {} {}", self.preferences.text("и ещё", "and"), names.len()-1),
        };
        let preview = self.message_preview(b.ids[0]).replace('\n', " ");
        self.forwarding.drafts.insert((id,topic), Draft {
            from:b.from, ids:b.ids, authors, preview, captions:b.captions, copy:b.copy, remove:b.remove,
        });
        self.open_chat(id, topic, cx);
        self.set_reply(None, cx);
        cx.notify();
    }

    pub(super) fn forward_bar(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let key = self.forward_key();
        let d = &self.forwarding.drafts[&key];
        let p = self.preferences;
        let name = if d.copy { p.text("Имя отправителя скрыто", "Sender name hidden").to_owned() } else { d.authors.clone() };
        let count = d.ids.len();
        let preview = if count > 1 {
            let unit = if p.english { "messages" } else if (11..=14).contains(&(count%100)) { "сообщений" }
                else { match count%10 { 1 => "сообщение", 2..=4 => "сообщения", _ => "сообщений" } };
            format!("{count} {unit}")
        } else if d.remove { p.text("Медиа", "Media").into() } else { d.preview.clone() };
        let style = st::defaultMessageBar;
        let place = st::historyReplyIconPosition;
        div().id("forward-bar").relative().flex().flex_shrink_0().items_center()
            .h(px(st::historyReplyHeight)).pl(px(st::historyReplySkip)).bg(color(st::historyComposeAreaBg))
            .cursor_pointer()
            .child(div().absolute().left(px(place.x)).top(px(place.y)).child(glyph(st::historyForwardIcon)))
            .child(div().flex().flex_col().flex_1().min_w_0()
                .child(line(style.title.font).flex().text_color(color(st::historyReplyNameFg)).child(elided(name)))
                .child(line(style.text.font).flex().text_color(color(if count>1 {st::historyReplyNameFg} else {style.textFg})).child(elided(preview))))
            .child(icon_button("cancel-forward", st::historyReplyCancel).on_click(cx.listener(move |v, _, _, cx| {
                cx.stop_propagation();
                if v.forwarding.sending != Some(key) { v.forwarding.drafts.remove(&key); cx.notify(); }
            })))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |v,_,_,cx| {
                if let Some(d) = v.forwarding.drafts.get_mut(&key) && v.forwarding.sending != Some(key) {
                    d.remove = d.copy && !d.remove && d.captions;
                    d.copy = !d.copy || d.remove;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |v,_,_,cx| {
                let Some(d) = v.forwarding.drafts.get(&key) else {return};
                if v.forwarding.sending == Some(key) {return}
                let mut options = vec![p.text("Показать имя отправителя","Show sender name").into(),
                    p.text("Скрыть имя отправителя","Hide sender name").into()];
                if d.captions { options.push(p.text("Скрыть подпись","Hide caption").into()); }
                v.choose(p.text("Пересылка","Forward options"), options, Some(d.copy as usize+d.remove as usize), move |v,i,cx| {
                    if let Some(d) = v.forwarding.drafts.get_mut(&key) {
                        d.copy = i > 0;
                        d.remove = i == 2;
                        cx.notify();
                    }
                },cx);
            })).into_any_element()
    }

    fn share_row(&self, id: i64, chosen: bool, view: gpui::WeakEntity<Self>) -> gpui::Stateful<Div> {
        let d = &self.session.dialogs[&id];
        let mine = d.private && d.peer_id == Some(self.session.my_user());
        let item = st::peerListBox.item;
        let name = if mine {
            self.preferences.text("Избранное", "Saved Messages").to_owned()
        } else {
            d.title.clone()
        };
        let (status, active) = if mine {
            (self.preferences.text("Переслать себе", "Forward here").to_owned(), false)
        } else {
            self.chat_status(id, d)
        };
        let pic = if mine {
            dialogs::special_userpic(dialogs::saved_icon(item.photoSize), item.photoSize)
        } else {
            visuals::avatar(id, d, item.photoSize)
        };
        div().id(("recipient", id as u64)).relative().flex_shrink_0().h(px(item.height))
            .cursor_pointer().hover(|s| s.bg(color(st::contactsBgOver)))
            .child(div().absolute().left(px(item.photoPosition.x)).top(px(item.photoPosition.y)).child(pic))
            .child(line(item.nameStyle.font).absolute().flex().left(px(item.namePosition.x))
                .right(px(item.namePosition.x)).top(px(item.namePosition.y))
                .text_color(color(if chosen { item.nameFgChecked } else { item.nameFg })).child(elided(name)))
            .child(line(st::normalFont).absolute().flex().left(px(item.statusPosition.x))
                .right(px(item.namePosition.x)).top(px(item.statusPosition.y))
                .text_color(color(if active { item.statusFgActive } else { item.statusFg })).child(elided(status)))
            .when(chosen, |s| s.child(div().absolute().right(px(item.photoPosition.x)).h_full()
                .flex().items_center().child(check_mark(true))))
            .on_mouse_down(gpui::MouseButton::Right, {
                let view = view.clone();
                move |e:&gpui::MouseDownEvent,_,cx| { let _ = view.update(cx, |v,cx| {
                    if let Some(b) = &mut v.share && !chosen && !v.session.group(id).is_some_and(|g| g.forum) {
                        b.context = Some((id,e.position));
                        cx.notify();
                    }
                }); }
            })
            .on_click(move |_, window, cx| {
                let m = window.modifiers();
                let _ = view.update(cx, |v, cx| v.choose_recipient(id, 0, m.control || m.shift, window, cx));
            })
    }

    pub(super) fn share_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.session.stage == Stage::Ready { self.sync_share(cx); }
        let picker = self.share.as_mut()?;
        if std::mem::take(&mut picker.focus) {
            picker.field.read(cx).focus(window);
        }
        let picker = self.share.as_ref()?;
        let p = self.preferences;
        let height = unscaled(window.viewport_size().height) - title::title_height(window);
        let item = st::peerListBox.item;
        let buttons = st::defaultBox.buttonPadding;
        let ids = self.session.share_chats();
        if let Some(chat) = picker.forum {
            let topics = self.session.forums.get(&chat)?.topics.iter().filter(|t| !t.closed);
            let card = box_card("share-topic", st::boxWideWidth, height)
                .child(box_title(self.session.dialogs[&chat].title.clone()))
                .child(div().id("share-topics").min_h_0().overflow_y_scroll().children(topics.map(|t| {
                    let id = t.id;
                    div().id(("topic",id as u64)).h(px(item.height)).flex().items_center().pl(px(st::boxTitlePosition.x))
                        .cursor_pointer().hover(|s| s.bg(color(st::contactsBgOver))).child(t.dialog.title.clone())
                        .on_click(cx.listener(move |v,_,w,cx| {cx.stop_propagation(); v.choose_recipient(chat,id,false,w,cx)}))
                })));
            return Some(div().absolute().inset_0().child(div().id("topic-fade").occlude().size_full()
                .flex().items_center().justify_center().bg(color(st::layerBg)).child(card)
                .on_click(cx.listener(|v,_,_,cx| {if let Some(b)=&mut v.share {b.forum=None;} cx.notify();}))));
        }
        let locked = self.session.share.sending || self.session.share.error.is_some();
        let view = cx.weak_entity();
        let mut card = box_card("share", st::boxWideWidth, height)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(box_title(p.text("Переслать", "Forward to")))
            .children(self.share_chips(cx))
            .child(div().flex().flex_shrink_0().items_center().h(px(st::defaultMultiSelectSearchCancel.height))
                .px(px(st::boxTitlePosition.x)).bg(color(st::boxSearchBg)).child(picker.field.clone()))
            .child(div().flex().flex_col().min_h_0().max_h(px(st::boxMaxListHeight))
                .pt(px(st::peerListBox.padding.top)).pb(px(st::peerListBox.padding.bottom))
                .when(ids.is_empty(), |s| s.child(div().flex().justify_center().items_center()
                    .h(px(item.height)).text_color(color(item.statusFg))
                    .child(p.text("Чаты не найдены", "No chats found"))))
                .when(!ids.is_empty(), |s| {
                    let count = ids.len();
                    s.child(gpui::uniform_list(("recipients", picker.revision), count, move |range, _, cx| {
                        view.read_with(cx, |v, _| {
                            range.map(|index| {
                                let id = ids[index];
                                let chosen = v.share.as_ref().is_some_and(|b| b.chosen.contains(&id));
                                v.share_row(id, chosen, view.clone())
                            }).collect()
                        }).unwrap_or_default()
                    }).w_full().h(px(count as f32 * item.height)).min_h_0())
                }));
        let context=picker.context.map(|(id,at)| {
            let item=super::popups::menu_item("select-peer",st::menuIconSelect,p.text("Выбрать","Select"),false)
                .on_click(cx.listener(move |v,_,w,cx|v.choose_recipient(id,0,true,w,cx)));
            let menu=super::popups::menu_box("select-menu").child(item);
            gpui::deferred(gpui::anchored().position(at).snap_to_window().child(menu))
        });
        if let Some(error) = &self.session.share.error {
            card = card.child(div().px(px(st::boxTitlePosition.x)).text_color(color(st::attentionBoxButton.textFg))
                .child(format!("{} {}", p.text("Ошибка пересылки.", "Forwarding failed."), error)));
        } else if !picker.chosen.is_empty() {
            card=card.child(div().flex().flex_shrink_0().items_center().h(px(st::defaultMultiSelectSearchCancel.height))
                .px(px(st::boxTitlePosition.x)).child(picker.comment.clone()));
            for (caption, label, on) in [
                (false, p.text("Скрыть имя отправителя", "Hide sender name"), picker.copy),
                (true, p.text("Скрыть подпись", "Hide caption"), picker.remove),
            ] {
                if caption && !picker.captions { continue; }
                card = card.child(div().id(("share-option", caption as usize)).flex().items_center()
                    .flex_shrink_0().h(px(st::defaultBoxButton.height)).px(px(st::boxTitlePosition.x))
                    .gap(px(item.photoPosition.x)).cursor_pointer().child(check_mark(on)).child(label)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(b) = &mut v.share && !locked {
                            if caption {
                                b.remove = !b.remove;
                                b.copy |= b.remove;
                            } else {
                                b.copy = !b.copy;
                                b.remove &= b.copy;
                            }
                            cx.notify();
                        }
                    })));
            }
        }
        let footer = div().flex().flex_shrink_0().justify_end().gap(px(buttons.left))
            .px(px(buttons.right)).pt(px(buttons.top)).pb(px(buttons.bottom))
            .child(box_button("share-close", p.text("Отмена", "Cancel").into(), st::defaultBoxButton)
                .on_click(cx.listener(|v, _, window, cx| {
                    v.focus.focus(window);
                    v.close_share(cx);
                })))
            .when(!picker.chosen.is_empty() && self.session.share.error.is_none(), |s| {
                let text = if locked { "…" } else { p.text("Отправить", "Send") };
                s.child(box_button("share-send", text.into(), st::defaultBoxButton)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.submit_recipients(cx);
                    })))
            });
        Some(div().absolute().inset_0().child(div().id("share-fade").occlude().size_full()
            .flex().items_center().justify_center().bg(color(st::layerBg))
            .on_click(cx.listener(|v, _, window, cx| {
                v.focus.focus(window);
                v.close_share(cx);
            })).child(card.child(footer))).children(context))
    }
}

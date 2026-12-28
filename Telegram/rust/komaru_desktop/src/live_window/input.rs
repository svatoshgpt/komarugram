use super::*;
use gpui::{
    Bounds, ElementInputHandler, EntityInputHandler, KeyDownEvent, Pixels, Point, UTF16Selection,
    canvas,
};
use std::ops::Range;

type Custom = Vec<(Range<usize>, i64)>;
type Snapshot = (String, usize, Custom);

#[derive(Default)]
pub(super) struct Editor {
    pub(super) custom: Custom,
    pub value: String,
    pub(super) caret: usize,
    anchor: Option<usize>,
    dragging: bool,
    scroll: gpui::ScrollHandle,
    track: std::cell::Cell<Option<(usize, usize)>>,
    marked: Option<Range<usize>>,
    /// Texts with places of the caret, before and after the current one.
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where the last letter was typed.
    typed: Option<usize>,
}

/// The letter of the same key in the English layout.
pub(super) fn latin(key: &str) -> &str {
    const KEYS: [(&str, &str); 33] = [
        ("й", "q"), ("ц", "w"), ("у", "e"), ("к", "r"), ("е", "t"), ("н", "y"), ("г", "u"),
        ("ш", "i"), ("щ", "o"), ("з", "p"), ("х", "["), ("ъ", "]"), ("ф", "a"), ("ы", "s"),
        ("в", "d"), ("а", "f"), ("п", "g"), ("р", "h"), ("о", "j"), ("л", "k"), ("д", "l"),
        ("ж", ";"), ("э", "'"), ("я", "z"), ("ч", "x"), ("с", "c"), ("м", "v"), ("и", "b"),
        ("т", "n"), ("ь", "m"), ("б", ","), ("ю", "."), ("ё", "`"),
    ];
    KEYS.iter().find(|(own, _)| *own == key).map_or(key, |(_, latin)| latin)
}

impl Editor {
    fn remember(&mut self, typing: bool) {
        const LIMIT: usize = 100;
        if !(typing && self.typed == Some(self.caret)) {
            self.undo.push((self.value.clone(), self.caret, self.custom.clone()));
            if self.undo.len() > LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// One change back, or forward again.
    fn step(&mut self, back: bool) {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some((value, caret, custom)) = from.pop() {
            to.push((std::mem::replace(&mut self.value, value), self.caret, std::mem::replace(&mut self.custom, custom)));
            self.caret = caret;
            self.typed = None;
            self.clear_selection();
        }
    }

    pub(super) fn check_selection() {
        let mut editor = Self::default();
        for letter in ["a", "b", " ", "c"] {
            editor.replace(None, letter, false);
        }
        editor.step(true);
        assert_eq!(editor.value, "ab ");
        editor.step(true);
        editor.step(true);
        assert_eq!((&*editor.value, editor.caret), ("", 0));
        editor.step(false);
        assert_eq!((&*editor.value, editor.caret), ("ab", 2));
        editor.replace(None, "!", false);
        editor.step(false);
        assert_eq!(editor.value, "ab!");
        assert_eq!((latin("й"), latin("q"), latin("enter")), ("q", "q", "enter"));
        let mut editor = Self::from_text("а");
        editor.insert_custom("❤️", 77);
        editor.move_to(0, false);
        editor.replace(None, "b", false);
        assert_eq!(editor.custom, [(3..9, 77)]);
        editor.move_to(9, false);
        editor.erase(false, false);
        assert_eq!(editor.value, "bа");
        assert!(editor.custom.is_empty());
        editor.step(true);
        assert_eq!(editor.custom, [(3..9, 77)]);

        let mut editor = Self::from_text("один 🐈 два");
        editor.horizontal(false, true, true);
        assert_eq!(&editor.value[editor.selection()], "два");
        editor.replace(None, "три", false);
        assert_eq!(editor.value, "один 🐈 три");
        editor.erase(false, true);
        assert_eq!(editor.value, "один 🐈 ");
        editor.move_to("один ".len(), false);
        editor.horizontal(true, true, false);
        assert_eq!(&editor.value[editor.selection()], "🐈");
        let range = editor.selection();
        assert_eq!(editor.units(range.end) - editor.units(range.start), 2);
        editor.erase(true, false);
        assert_eq!(editor.value, "один  ");
        editor.move_to(0, false);
        editor.erase(true, true);
        assert!(editor.value.is_empty());
        let mut editor = Self::from_text("один кот\nдва");
        editor.click("один к".len(), 2, false, false);
        assert_eq!(&editor.value[editor.selection()], "кот");
        editor.click("один к".len(), 3, false, false);
        assert_eq!(&editor.value[editor.selection()], "один кот");
        editor.click(0, 1, false, false);
        assert!(editor.dragging);
        editor.move_to("один".len(), true);
        assert_eq!(&editor.value[editor.selection()], "один");
        assert_eq!(editor.point_index(1, false, true), 0);
        assert_eq!(editor.point_index('•'.len_utf8(), true, false), "о".len());
    }

    pub(super) fn composing(&self) -> bool {
        self.marked.is_some()
    }

    pub(super) fn from_text(value: &str) -> Self {
        Self {
            value: value.to_owned(),
            caret: value.len(),
            ..Default::default()
        }
    }
    fn offset(&self, n: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.value.char_indices() {
            units += c.len_utf16();
            if units > n {
                return i;
            }
        }
        self.value.len()
    }
    fn units(&self, n: usize) -> usize {
        self.value[..n].encode_utf16().count()
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        self.offset(r.start)..self.offset(r.end.max(r.start))
    }
    pub(super) fn clear_selection(&mut self) {
        self.anchor = None;
        self.dragging = false;
    }

    pub(super) fn drop_selection(&mut self) {
        self.anchor = None;
    }

    pub(super) fn selection(&self) -> Range<usize> {
        let start = self.anchor.unwrap_or(self.caret);
        start.min(self.caret)..start.max(self.caret)
    }

    pub(super) fn at_start(&self) -> bool {
        self.caret == 0 && self.selection().is_empty()
    }

    /// The same digits with other spaces, the caret stays after its digit.
    pub(super) fn reformat(&mut self, text: &str) {
        let digits = |text: &str| text.chars().filter(char::is_ascii_digit).count();
        let before = digits(&self.value[..self.caret]);
        let selected = !self.selection().is_empty();
        if selected || self.value == text {
            return;
        }
        self.value = text.to_owned();
        self.caret = (0..=text.len())
            .find(|&i| text.is_char_boundary(i) && digits(&text[..i]) == before)
            .unwrap_or(text.len());
    }

    fn move_to(&mut self, pos: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.clear_selection();
        }
        self.caret = pos;
    }

    fn word(&self, forward: bool) -> usize {
        if forward {
            let tail = &self.value[self.caret..];
            let after = tail
                .trim_start_matches(|c: char| !c.is_whitespace())
                .trim_start();
            self.value.len() - after.len()
        } else {
            self.value[..self.caret]
                .trim_end()
                .trim_end_matches(|c: char| !c.is_whitespace())
                .len()
        }
    }

    fn point_index(&self, index: usize, secret: bool, prefix: bool) -> usize {
        if secret {
            self.value
                .char_indices()
                .nth(index / '•'.len_utf8())
                .map_or(self.value.len(), |(i, _)| i)
        } else {
            self.value.floor_char_boundary(
                index
                    .saturating_sub(usize::from(prefix))
                    .min(self.value.len()),
            )
        }
    }

    fn click(&mut self, pos: usize, count: usize, shift: bool, secret: bool) {
        self.dragging = false;
        if count < 2 || shift || self.value.is_empty() {
            self.move_to(pos, shift);
            self.dragging = count == 1;
            return;
        }
        if secret {
            self.anchor = Some(0);
            self.caret = self.value.len();
            return;
        }
        let at = if pos == self.value.len() {
            self.value[..pos].char_indices().next_back().unwrap().0
        } else {
            pos
        };
        let same = |c: char| {
            if count > 2 {
                c != '\n'
            } else {
                c.is_whitespace() == self.value[at..].starts_with(char::is_whitespace)
            }
        };
        self.anchor = Some(self.value[..at].trim_end_matches(same).len());
        self.caret = self.value.len() - self.value[at..].trim_start_matches(same).len();
    }

    fn horizontal(&mut self, forward: bool, shift: bool, control: bool) {
        let range = self.selection();
        let pos = if !shift && !control && !range.is_empty() {
            if forward { range.end } else { range.start }
        } else if control {
            self.word(forward)
        } else if forward {
            self.next()
        } else {
            self.previous()
        };
        self.move_to(pos, shift);
    }

    fn erase(&mut self, forward: bool, word: bool) {
        if self.selection().is_empty() {
            self.horizontal(forward, true, word);
        }
        self.replace(None, "", false);
    }

    fn previous(&self) -> usize {
        if let Some((span, _)) = self.custom.iter().find(|(span, _)| span.end == self.caret) {
            return span.start;
        }
        self.value[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self) -> usize {
        if let Some((span, _)) = self.custom.iter().find(|(span, _)| span.start == self.caret) {
            return span.end;
        }
        self.caret
            + self.value[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }
    pub(super) fn insert_custom(&mut self, emoji: &str, id: i64) {
        let start = self.selection().start;
        if emoji.is_empty() || self.value.len() - self.selection().len() + emoji.len() > 16384 {
            return;
        }
        self.typed = None;
        self.replace(None, emoji, false);
        if self.value.get(start..self.caret) == Some(emoji) {
            self.custom.push((start..self.caret, id));
            self.custom.sort_by_key(|(range, _)| range.start);
        }
        self.typed = None;
    }

    pub(super) fn replace(&mut self, range: Option<Range<usize>>, s: &str, mark: bool) {
        let range = range
            .map(|r| self.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection());
        let s: String = s
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .take(4097)
            .collect();
        if self.value.len() - range.len() + s.len() > 16384 {
            return;
        }
        let typing = range.is_empty() && s.chars().count() == 1 && !s.trim().is_empty();
        self.remember(typing);
        self.clear_selection();
        self.custom.retain_mut(|(span, _)| {
            if span.start >= range.end {
                *span = span.start - range.len() + s.len()..span.end - range.len() + s.len();
                true
            } else {
                span.end <= range.start
            }
        });
        self.value.replace_range(range.clone(), &s);
        self.caret = range.start + s.len();
        self.typed = typing.then_some(self.caret);
        self.marked = (mark && !s.is_empty()).then_some(range.start..self.caret);
    }
}

impl LiveWindow {
    pub(super) fn input(&self, cx: &mut Context<Self>) -> Div {
        let focus = self.focus.clone();
        let entity = cx.entity();
        let editor = &self.editor;
        let secret = self.secret();
        let empty = editor.value.is_empty();
        let prefix = self.code_field();
        let intro = self.session.stage != Stage::Ready
            && self.saved_phone.is_none()
            && !self.borrowed();
        let composing = self.message_field();
        let (display, caret) = if prefix {
            (format!("+{}", editor.value), editor.caret + 1)
        } else if empty {
            if let Some(field) = &self.field {
                (field.hint.to_string(), 0)
            } else if self.saved_phone.is_some() {
                (
                    self.preferences
                        .text("Поиск по стране или коду", "Search by country or code")
                        .to_owned(),
                    0,
                )
            } else if self.in_chat_search {
                (
                    self.preferences
                        .text("Поиск в чате", "Search in chat")
                        .to_owned(),
                    0,
                )
            } else if self.search_mode {
                (self.preferences.text("Поиск", "Search").to_owned(), 0)
            } else if composing && let Some(hint) = self.keyboard_hint() {
                (hint.to_owned(), 0)
            } else if composing {
                (
                    if self.preferences.ctrl_enter {
                        self.preferences
                            .text("Сообщение… (Ctrl+Enter)", "Message… (Ctrl+Enter)")
                    } else {
                        self.preferences
                            .text("Сообщение…", "Message…")
                    }
                    .to_owned(),
                    0,
                )
            } else {
                (" ".to_owned(), 0)
            }
        } else if secret {
            (
                "•".repeat(editor.value.chars().count()),
                editor.value[..editor.caret].chars().count() * '•'.len_utf8(),
            )
        } else {
            (editor.value.clone(), editor.caret)
        };
        let shown = (composing && !editor.custom.is_empty()).then(|| {
            std::rc::Rc::new(emoji::Shown::composer(&display, &editor.custom))
        });
        let caret = shown.as_ref().map_or(caret, |shown| shown.position(caret));
        let display = shown.as_ref().map_or(display, |shown| shown.text.clone());
        let visible_index = |index: usize| {
            if secret {
                editor.value[..index].chars().count() * '•'.len_utf8()
            } else {
                shown.as_ref().map_or(index + usize::from(prefix), |shown| shown.position(index))
            }
        };
        let selection = editor.selection();
        let mut text = gpui::StyledText::new(display);
        if !selection.is_empty() {
            text = text.with_highlights([(
                visible_index(selection.start)..visible_index(selection.end),
                gpui::HighlightStyle {
                    background_color: Some(rgb(super::visuals::colors::selection()).into()),
                    ..Default::default()
                },
            )]);
        }
        let layout = text.layout().clone();
        let hit = layout.clone();
        let drag_hit = layout.clone();
        let overlay = shown.as_ref().and_then(|shown| shown.overlay(layout.clone(), &[]));
        let index_at = move |index| shown.as_ref().map_or(index, |shown| shown.source_index(index));
        let drag_index = index_at.clone();
        let scroll = editor.scroll.clone();
        let editable = self.editable();
        let track = editor
            .track
            .replace(Some((editor.caret, editor.value.len())))
            != Some((editor.caret, editor.value.len()));
        let field = div()
            .id("editor-content")
            .cursor_text()
            .relative()
            .min_w_0()
            .w_full()
            .pr(px(2.))
            .track_scroll(&scroll)
            .when(composing, |s| s.max_h(px(komaru_style::historyComposeFieldMaxHeight)).overflow_y_scroll())
            .when(!composing, |s| s.whitespace_nowrap().overflow_x_scroll())
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, event: &gpui::MouseDownEvent, window, cx| {
                    if !v.editable() || v.editor.marked.is_some() {
                        return;
                    }
                    v.focus.focus(window);
                    let index = hit.index_for_position(event.position).unwrap_or_else(|i| i);
                    let pos = v.editor.point_index(index_at(index), secret, prefix);
                    v.editor
                        .click(pos, event.click_count, event.modifiers.shift, secret);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |v, event: &gpui::MouseMoveEvent, _, cx| {
                if !event.dragging() {
                    v.editor.dragging = false;
                } else if v.editor.dragging && v.editable() && !v.editor.composing() {
                    let index = drag_hit
                        .index_for_position(event.position)
                        .unwrap_or_else(|i| i);
                    let pos = v.editor.point_index(drag_index(index), secret, prefix);
                    if pos != v.editor.caret {
                        v.editor.move_to(pos, true);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|v, _, _, _| v.editor.dragging = false),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(|v, _, _, _| v.editor.dragging = false),
            )
            .child(text)
            .children(overlay)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if !editable {
                            return;
                        }
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                        if !focus.is_focused(window) {
                            return;
                        }
                        if let Some(point) = layout.position_for_index(caret) {
                            let line = layout.line_height();
                            if track {
                                let viewport = scroll.bounds();
                                let mut offset = scroll.offset();
                                if composing {
                                    offset.y += (viewport.top() - point.y).max(px(0.))
                                        + (viewport.bottom() - point.y - line).min(px(0.));
                                } else {
                                    offset.x += (viewport.left() - point.x).max(px(0.))
                                        + (viewport.right() - point.x - px(2.)).min(px(0.));
                                }
                                if offset != scroll.offset() {
                                    scroll.set_offset(offset);
                                    window.on_next_frame(|window, _| window.refresh());
                                }
                            }
                            window.paint_quad(gpui::fill(
                                Bounds::new(point, gpui::size(px(1.4), line)),
                                rgb(visuals::colors::accent()),
                            ));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        div()
            .flex_1()
            .min_w_0()
            .when(!intro && !composing, |s| s.py_2())
            .when(self.search_mode, |s| {
                s.h(px(komaru_style::dialogsFilter.heightMin))
            })
            .when(
                empty && (self.session.stage == Stage::Ready || self.borrowed()),
                |s| s.text_color(rgb(visuals::colors::muted())),
            )
            .child(field)
    }

    /// Takes the text without showing it.
    pub(super) fn input_only(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        let entity = cx.entity();
        let editable = self.editable();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                if editable {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                }
            },
        )
        .absolute()
        .inset_0()
    }
    fn secret(&self) -> bool {
        match &self.field {
            Some(field) => field.secret,
            None => self.session.stage.secret() && !self.session.details.recovering,
        }
    }

    pub(super) fn message_field(&self) -> bool {
        !self.borrowed() && self.session.stage == Stage::Ready && !self.search_mode
    }

    pub(super) fn editable(&self) -> bool {
        if self.borrowed() {
            return true;
        }
        if self.form_open() || self.proxies.open || self.share.is_some() {
            return false;
        }
        self.switching.is_none()
            && !self.session.busy
            && !self.menu
            && !self.session.mine.open
            && self.chat_menu.is_none()
            && self.session.message_menu.is_none()
            && self.session.editing.as_ref().is_none_or(|e| !e.busy)
            && (!self.profile_open || self.side_profile || self.search_mode)
            && match self.session.stage {
                Stage::Ready => {
                    self.search_mode
                        || self
                            .session
                            .dialogs
                            .get(&self.session.history.chat)
                            .is_some_and(|d| !d.protected_draft())
                }
                Stage::Phone | Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password => {
                    true
                }
                _ => false,
            }
    }

    pub(super) fn insert_field_text(&mut self, range: Option<Range<usize>>, text: &str) {
        if self.phone_field() {
            return self.insert_phone(range, text);
        }
        self.editor.replace(range, text, false);
    }

    fn intro_changed(&mut self, cx: &mut Context<Self>) {
        self.phone_changed(cx);
        self.code_changed(cx);
    }

    pub(super) fn finish_switch(&mut self, accept: bool, cx: &mut Context<Self>) {
        if let Some((ids, index)) = self.switching.take()
            && accept
        {
            self.select_and_reveal(ids[index], cx);
        }
        cx.notify();
    }

    /// Works everywhere in the window, by `core/shortcuts.cpp`.
    pub(super) fn window_shortcut(
        &mut self,
        key: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = &key.modifiers;
        // The key of Windows can stay pressed for the window after a screenshot.
        if !m.control || m.alt || m.shift {
            return false;
        }
        match latin(&key.key) {
            // There is only one window, the client is closed with it. It is hidden
            // at once, the profile is saved a little longer.
            "q" | "w" | "f4" => {
                main_menu::hide(self.handle);
                window.remove_window();
            }
            "m" => window.minimize_window(),
            "l" if self.session.stage == Stage::Ready => self.missing(cx),
            _ => return false,
        }
        true
    }

    /// Keys of an open chat, by `HistoryWidget::keyPressEvent`.
    fn chat_shortcut(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &key.modifiers;
        if !self.message_field() || self.session.history.chat == 0 || m.alt || m.shift || m.platform {
            return false;
        }
        let rows = &self.session.history.rows;
        match (m.control, key.key.as_str()) {
            (false, "up") => {
                let free = self.editor.value.is_empty()
                    && self.session.editing.is_none()
                    && self.session.draft().and_then(|draft| draft.reply).is_none();
                let editable = |row: &&Arc<komaru_desktop::telegram::Row>| {
                    row.outgoing && matches!(row.edit, komaru_desktop::telegram::Edit::Plain(_))
                };
                let last = rows.values().rev().find(editable).map(|row| row.id);
                match last.filter(|_| free) {
                    Some(id) if self.session.open_message_menu(id) => {
                        self.quick_edit = true;
                        self.refresh(cx);
                        true
                    }
                    _ => false,
                }
            }
            (true, "up" | "down") => {
                let now = self.session.draft().and_then(|draft| draft.reply);
                let sent = |row: &&Arc<komaru_desktop::telegram::Row>| row.status.is_empty();
                let next = match (key.key == "up", now) {
                    (true, None) => rows.values().rev().find(sent),
                    (true, Some(id)) => rows.range(..id).map(|(_, row)| row).rev().find(sent),
                    (false, None) => return true,
                    (false, Some(id)) => rows.range(id + 1..).map(|(_, row)| row).find(sent),
                };
                let next = next.map(|row| row.id);
                if next.is_some() || key.key == "down" {
                    self.set_reply(next, cx);
                }
                true
            }
            _ => false,
        }
    }

    /// Starts editing when it is known that the message can be edited.
    pub(super) fn sync_quick_edit(&mut self, cx: &mut Context<Self>) {
        if self.quick_edit && self.session.message_menu.as_ref().is_none_or(|menu| !menu.loading) {
            self.quick_edit = false;
            if self.session.message_menu.as_ref().is_some_and(|menu| menu.can_edit) {
                self.begin_edit(cx);
            } else {
                self.close_message_menu(cx);
            }
        }
    }

    fn select_and_reveal(&mut self, id: i64, cx: &mut Context<Self>) {
        self.select(id, cx);
        if let Some(index) = self.session.order.iter().position(|&chat| chat == id) {
            self.chats.scroll_to_reveal_item(index);
        }
    }

    fn cycle_chats(&mut self, back: bool, cx: &mut Context<Self>) {
        if self.switching.is_none() {
            let mut ids = Vec::new();
            for id in std::iter::once(self.session.history.chat)
                .chain(self.recent_chats.iter().chain(&self.session.order).copied())
            {
                if self.session.dialogs.contains_key(&id) && !ids.contains(&id) {
                    ids.push(id);
                    if ids.len() == 8 {
                        break;
                    }
                }
            }
            if ids.is_empty() {
                return;
            }
            let start = if self.session.history.chat == 0 && !back {
                ids.len() - 1
            } else {
                0
            };
            self.switching = Some((ids, start));
        }
        if let Some((ids, index)) = &mut self.switching {
            *index = (*index + if back { ids.len() - 1 } else { 1 }) % ids.len();
        }
        cx.notify();
    }

    pub(super) fn desktop_shortcut(
        &mut self,
        key: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        use komaru_desktop::telegram::ChatTarget;
        let m = &key.modifiers;
        if m.function || self.menu || self.session.attachments.active.is_some() {
            return false;
        }
        let chord = (m.control, m.alt, m.shift, latin(&key.key));
        if self.switching.is_some() {
            match key.key.as_str() {
                "escape" => self.finish_switch(false, cx),
                "enter" => self.finish_switch(true, cx),
                "up" | "left" => self.cycle_chats(true, cx),
                "down" | "right" => self.cycle_chats(false, cx),
                "tab" => self.cycle_chats(m.shift, cx),
                _ => {}
            }
            return true;
        }
        let target = match chord {
            (true, false, shift, "tab") => {
                self.cycle_chats(shift, cx);
                return true;
            }
            (true, false, shift, "f") => {
                let in_chat = shift && self.session.history.chat != 0;
                if self.search_mode && self.in_chat_search != in_chat {
                    self.in_chat_search = in_chat;
                    self.submit(cx);
                    return true;
                }
                if !self.search_mode {
                    self.toggle_search(cx);
                    self.in_chat_search = in_chat;
                }
                return true;
            }
            (true, false, false, ",") => {
                self.open_settings(cx);
                return true;
            }
            (true, false, false, "r") => {
                self.session.read_history(true);
                self.refresh(cx);
                return true;
            }
            (true, false, false, "j" | "o" | "\\") | (true, false, true, "up" | "down") => {
                self.missing(cx);
                return true;
            }
            (true, false, false, "9") => {
                self.switch_chats(cx);
                return true;
            }
            (false, true, false, "down") | (true, false, false, "pagedown") => ChatTarget::Next,
            (false, true, false, "up") | (true, false, false, "pageup") => ChatTarget::Previous,
            (true, true, false, "home") => ChatTarget::First,
            (true, true, false, "end") => ChatTarget::Last,
            (true, false, false, "0") => ChatTarget::Saved,
            (true, true, false, "down") if self.folder_shortcut(Err(1), cx) => return true,
            (true, true, false, "up") if self.folder_shortcut(Err(-1), cx) => return true,
            (true, false, false, n @ ("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8"))
                if self.folder_shortcut(
                    Ok(match n {
                        "8" => self.session.folders().len() - 1,
                        n => usize::from(n.as_bytes()[0] - b'1'),
                    }),
                    cx,
                ) =>
            {
                return true;
            }
            (true, false, false, n @ ("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8")) => {
                ChatTarget::Pinned((n.as_bytes()[0] - b'1') as usize)
            }
            _ => return false,
        };
        if let Some(id) = self.session.shortcut_chat(target) {
            self.select_and_reveal(id, cx);
        }
        true
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.field.is_some() {
            if self.editor.marked.is_none() {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        self.settings_back(cx);
                        cx.stop_propagation();
                        return;
                    }
                    "tab" => {
                        self.next_field(event.keystroke.modifiers.shift, cx);
                        cx.stop_propagation();
                        return;
                    }
                    _ => {}
                }
            }
        } else if self.proxies.open || self.popup.is_some() {
            if event.keystroke.key == "escape" {
                self.layer_back(cx);
            }
            cx.stop_propagation();
            return;
        } else if self.form_open() {
            if event.keystroke.key == "escape" {
                self.form_back(cx);
            }
            cx.stop_propagation();
            return;
        } else if self.session.stage == Stage::Ready && self.editor.marked.is_none() {
            let key = &event.keystroke;
            if self.session.message_menu.is_some() {
                if key.key == "escape" {
                    self.close_message_menu(cx);
                }
                cx.stop_propagation();
                return;
            }
            if self.media_key(key, cx) {
                cx.stop_propagation();
                return;
            }
            if self.voice_key(key, cx) {
                cx.stop_propagation();
                return;
            }
            let covered = self.session.mine.open || self.menu || self.search_mode || self.share.is_some() || self.session.attachments.active.is_some();
            if !covered && self.selection_key(key, cx) {
                cx.stop_propagation();
                return;
            }
            if self.session.mine.open && self.popup.is_none() {
                if key.key == "escape" {
                    self.my_profile_back(cx);
                }
                cx.stop_propagation();
                return;
            }
            if self.suggest_key(key, cx) || self.desktop_shortcut(key, cx) || self.chat_shortcut(key, cx) {
                cx.stop_propagation();
                return;
            }
            if key.key == "escape" && self.menu && self.session.calls.open {
                self.session.call_log(false, false);
                cx.notify();
                return;
            }
            if key.key == "escape"
                && !self.menu
                && !self.search_mode
                && (!self.profile_open || self.side_profile)
            {
                if self.session.attachments.active.is_some() {
                    self.close_media(cx);
                    return;
                }
                if self.session.editing.is_some() {
                    self.cancel_edit(cx);
                    return;
                }
                if self.reply_target().is_some() {
                    self.set_reply(None, cx);
                    return;
                }
                if self.selector.popup {
                    self.close_selector(cx);
                    return;
                }
            }
            if key.key == "escape" && self.menu {
                self.toggle_menu(cx);
                return;
            }
            if key.key == "escape" && self.profile_open {
                self.profile_back(cx);
                return;
            }
            if key.key == "escape" && !self.search_mode && self.session.history.chat != 0 {
                self.close_chat(cx);
                return;
            }
            if key.key == "escape" && !self.search_mode && self.open_forum.is_some() {
                self.close_forum(cx);
                return;
            }
        }
        if event.keystroke.key == "escape"
            && !self.session.busy
            && self.editor.marked.is_none()
            && (self.saved_phone.is_some()
                || matches!(
                    self.session.stage,
                    Stage::Qr | Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password
                ))
        {
            self.back(cx);
            return;
        }
        if !self.editable() || self.editor.marked.is_some() {
            return;
        }
        let key = &event.keystroke;
        if key.key == "tab" && self.accept_calculation(cx) {
            cx.stop_propagation();
            return;
        }
        let message = self.message_field();
        let secret = self.secret();
        let at_code = key.key == "backspace" && self.erase_to_code(cx);
        let e = &mut self.editor;
        let ctrl = key.modifiers.control && !key.modifiers.alt;
        let shift = key.modifiers.shift;
        let command = match (key.key.as_str(), ctrl, shift) {
            ("insert", true, false) => "c",
            ("insert", false, true) => "v",
            ("delete", false, true) => "x",
            (other, ..) => if ctrl { latin(other) } else { other },
        };
        let ctrl = ctrl || (shift && matches!(key.key.as_str(), "insert" | "delete"));
        match command {
            "enter"
                if message
                    && (key.modifiers.shift
                        || (self.preferences.ctrl_enter && !key.modifiers.control)) =>
            {
                e.replace(None, "\n", false);
            }
            "enter" => self.submit(cx),
            "backspace" if at_code => {}
            "backspace" => e.erase(false, ctrl),
            "delete" => e.erase(true, ctrl),
            "left" => e.horizontal(false, shift, ctrl),
            "right" => e.horizontal(true, shift, ctrl),
            "home" => e.move_to(0, shift),
            "end" => e.move_to(e.value.len(), shift),
            "z" if ctrl => e.step(!shift),
            "y" if ctrl => e.step(false),
            "a" if ctrl => {
                e.anchor = Some(0);
                e.caret = e.value.len();
            }
            "c" | "x" if ctrl => {
                let selected = e.selection();
                if selected.is_empty() || secret {
                    cx.stop_propagation();
                    return;
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    e.value[selected].to_owned(),
                ));
                if command == "x" {
                    e.replace(None, "", false);
                }
            }
            "escape" if self.search_mode => self.toggle_search(cx),
            "escape" => *e = Editor::default(),
            "v" if ctrl => {
                if message
                    && self.session.stage == Stage::Ready
                    && self.session.editing.is_none()
                    && self.paste_files(cx)
                {
                    cx.stop_propagation();
                    return;
                }
                if let Some(s) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let s = if message { s } else { s.replace('\n', "") };
                    self.insert_field_text(None, &s);
                }
            }
            _ => return,
        }
        if matches!(command, "backspace" | "delete" | "v" | "x" | "y" | "z" | "enter") {
            self.calculate(matches!(command, "enter" | "v"), cx);
        }
        if key.key == "enter" && !self.search_mode {
            self.draft_changed(cx);
        }
        if matches!(command, "backspace" | "delete" | "v" | "x" | "y" | "z") {
            self.intro_changed(cx);
            self.search_changed(cx);
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for LiveWindow {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        if self.secret() {
            return None;
        }
        let r = self.editor.bytes(r);
        *actual = Some(self.editor.units(r.start)..self.editor.units(r.end));
        Some(self.editor.value[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.editor.selection();
        Some(UTF16Selection {
            range: self.editor.units(range.start)..self.editor.units(range.end),
            reversed: self.editor.caret < range.end,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let r = self.editor.marked.as_ref()?;
        Some(self.editor.units(r.start)..self.editor.units(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.marked = None;
        self.search_changed(cx);
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editable() {
            if self.message_field() {
                self.editor.replace(r, s, false);
            } else {
                self.insert_field_text(r, &s.replace('\n', ""));
            }
            self.intro_changed(cx);
            self.calculate(s.ends_with(char::is_whitespace) || s.contains('\n'), cx);
            self.search_changed(cx);
            cx.notify();
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editable() {
            self.editor.replace(r, s, true);
            cx.notify();
        }
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

pub(super) enum FieldEvent {
    Changed(String),
    Submit(String),
    Escape,
}

pub(super) struct ShortField {
    editor: Editor,
    focus: FocusHandle,
    hint: &'static str,
    restore: Option<FocusHandle>,
}

impl gpui::EventEmitter<FieldEvent> for ShortField {}

impl ShortField {
    pub(super) fn new(hint: &'static str, restore: Option<FocusHandle>, cx: &mut Context<Self>) -> Self {
        Self { editor: Editor::default(), focus: cx.focus_handle(), hint, restore }
    }

    pub(super) fn set_text(&mut self, value: &str, cx: &mut Context<Self>) {
        self.editor = Editor::from_text(value);
        cx.notify();
    }

    pub(super) fn value(&self) -> &str {
        &self.editor.value
    }

    pub(super) fn focus(&self, window: &mut Window) {
        self.focus.focus(window);
    }

    fn changed(&self, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Changed(self.editor.value.clone()));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let key = &event.keystroke;
        let e = &mut self.editor;
        if e.composing() {
            return;
        }
        let ctrl = key.modifiers.control;
        let shift = key.modifiers.shift;
        match latin(&key.key) {
            "escape" => {
                if let Some(restore) = &self.restore {
                    restore.focus(window);
                }
                cx.emit(FieldEvent::Escape);
                return;
            }
            "enter" => cx.emit(FieldEvent::Submit(e.value.clone())),
            "backspace" => e.erase(false, ctrl),
            "delete" => e.erase(true, ctrl),
            "left" => e.horizontal(false, shift, ctrl),
            "right" => e.horizontal(true, shift, ctrl),
            "home" => e.move_to(0, shift),
            "end" => e.move_to(e.value.len(), shift),
            "a" if ctrl => {
                e.anchor = Some(0);
                e.caret = e.value.len();
            }
            "c" | "x" if ctrl => {
                let selected = e.selection();
                if selected.is_empty() {
                    return;
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(e.value[selected].to_owned()));
                if latin(&key.key) == "x" {
                    e.replace(None, "", false);
                }
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    e.replace(None, &text.replace('\n', " "), false);
                }
            }
            "z" if ctrl => e.step(!shift),
            _ => return,
        }
        self.changed(cx);
    }
}

impl Render for ShortField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use komaru_style as st;
        let entity = cx.entity();
        let focus = self.focus.clone();
        let e = &self.editor;
        let empty = e.value.is_empty();
        let caret = e.caret;
        let mut text = gpui::StyledText::new(if empty { self.hint.into() } else { e.value.clone() });
        if !e.selection().is_empty() {
            text = text.with_highlights([(e.selection(), gpui::HighlightStyle {
                background_color: Some(rgb(visuals::colors::selection()).into()),
                ..Default::default()
            })]);
        }
        let layout = text.layout().clone();
        let hit = layout.clone();
        let scroll = e.scroll.clone();
        let active = focus.is_focused(window);
        original::line(st::normalFont)
            .id("short-field").track_focus(&focus).relative().w_full().cursor_text()
            .track_scroll(&scroll).overflow_x_scroll()
            .text_color(original::color(if empty { st::placeholderFg } else { st::windowFg }))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |v, event: &gpui::MouseDownEvent, window, cx| {
                v.focus(window);
                let at = hit.index_for_position(event.position).unwrap_or_else(|i| i);
                v.editor.move_to(at.min(v.editor.value.len()), event.modifiers.shift);
                cx.notify();
            }))
            .child(text)
            .child(canvas(|_,_,_| (), move |bounds, _, window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                if active && let Some(point) = layout.position_for_index(caret) {
                    let viewport = scroll.bounds();
                    let mut offset = scroll.offset();
                    offset.x += (viewport.left() - point.x).max(px(0.))
                        + (viewport.right() - point.x - px(st::lineWidth)).min(px(0.));
                    if scroll.offset() != offset {
                        scroll.set_offset(offset);
                        window.on_next_frame(|window, _| window.refresh());
                    }
                    window.paint_quad(gpui::fill(Bounds::new(point, gpui::size(px(st::lineWidth), layout.line_height())),
                        original::color(st::windowFg)));
                }
            }).absolute().inset_0())
    }
}

impl EntityInputHandler for ShortField {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.editor.bytes(r);
        *actual = Some(self.editor.units(r.start)..self.editor.units(r.end));
        Some(self.editor.value[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.editor.selection();
        Some(UTF16Selection {
            range: self.editor.units(range.start)..self.editor.units(range.end),
            reversed: self.editor.caret < range.end,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let r = self.editor.marked.as_ref()?;
        Some(self.editor.units(r.start)..self.editor.units(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.marked = None;
        self.changed(cx);
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.replace(r, &s.replace('\n', ""), false);
        self.changed(cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.replace(r, s, true);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

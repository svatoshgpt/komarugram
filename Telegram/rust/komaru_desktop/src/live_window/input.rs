use super::*;
use gpui::{
    Bounds, ElementInputHandler, EntityInputHandler, KeyDownEvent, Pixels, Point, UTF16Selection,
    canvas,
};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Editor {
    pub value: String,
    caret: usize,
    marked: Option<Range<usize>>,
}

impl Editor {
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
    fn previous(&self) -> usize {
        self.value[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self) -> usize {
        self.caret
            + self.value[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }
    pub(super) fn replace(&mut self, range: Option<Range<usize>>, s: &str, mark: bool) {
        let range = range
            .map(|r| self.bytes(r))
            .or(self.marked.take())
            .unwrap_or(self.caret..self.caret);
        let s: String = s.chars().filter(|c| !c.is_control()).take(4097).collect();
        if self.value.len() - range.len() + s.len() > 16384 {
            return;
        }
        self.value.replace_range(range.clone(), &s);
        self.caret = range.start + s.len();
        self.marked = (mark && !s.is_empty()).then_some(range.start..self.caret);
    }
}

impl LiveWindow {
    pub(super) fn input(&self, cx: &mut Context<Self>) -> Div {
        let focus = self.focus.clone();
        let entity = cx.entity();
        let editor = &self.editor;
        let display = if self.session.stage.secret() {
            format!(
                "{}│{}",
                "•".repeat(editor.value[..editor.caret].chars().count()),
                "•".repeat(editor.value[editor.caret..].chars().count())
            )
        } else if editor.value.is_empty() && self.session.stage == Stage::Phone {
            "+│".to_owned()
        } else if editor.value.is_empty() && self.session.stage == Stage::Ready {
            if self.search_mode {
                "│ Название или @имя".to_owned()
            } else {
                "│ Сообщение".to_owned()
            }
        } else {
            format!(
                "{}│{}",
                &editor.value[..editor.caret],
                &editor.value[editor.caret..]
            )
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .py_2()
            .when(self.session.stage == Stage::Ready, |s| {
                s.bg(rgb(0x121923)).rounded_md().px_3()
            })
            .when(self.session.stage != Stage::Ready, |s| {
                s.border_b_2().border_color(rgb(0x6ab3f3))
            })
            .child(display)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
    fn editable(&self) -> bool {
        !self.session.busy
            && !self.choosing_country
            && match self.session.stage {
                Stage::Ready => self.search_mode || self.session.history.chat != 0,
                Stage::Phone | Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password => {
                    true
                }
                _ => false,
            }
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape"
            && !self.session.busy
            && self.editor.marked.is_none()
            && (self.choosing_country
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
        let e = &mut self.editor;
        match key.key.as_str() {
            "enter" => self.submit(cx),
            "backspace" => {
                let i = e.previous();
                e.value.replace_range(i..e.caret, "");
                e.caret = i;
            }
            "delete" => e.value.replace_range(e.caret..e.next(), ""),
            "left" => e.caret = e.previous(),
            "right" => e.caret = e.next(),
            "home" => e.caret = 0,
            "end" => e.caret = e.value.len(),
            "escape" if self.search_mode => self.toggle_search(cx),
            "escape" => *e = Editor::default(),
            "v" if key.modifiers.control => {
                if let Some(s) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    e.replace(None, &s, false);
                }
            }
            _ => return,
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
        if self.session.stage.secret() {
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
        let at = self.editor.units(self.editor.caret);
        Some(UTF16Selection {
            range: at..at,
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let r = self.editor.marked.as_ref()?;
        Some(self.editor.units(r.start)..self.editor.units(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.editor.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editable() {
            self.editor.replace(r, s, false);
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

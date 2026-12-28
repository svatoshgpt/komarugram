use super::input::{FieldEvent, ShortField};
use super::original::*;
use super::popups::{box_button, box_card, box_title, check_mark};
use super::*;
use gpui::{Entity, Stateful};
use komaru_style as st;

pub(super) type Field = Entity<ShortField>;

impl LiveWindow {
    pub(super) fn form_open(&self) -> bool {
        self.management.is_some() || self.creating.is_some() || self.attach_at.is_some()
    }

    pub(super) fn form_changed(&mut self, cx: &mut Context<Self>) {
        self.grow_options(cx);
    }

    pub(super) fn close_chat_forms(&mut self) {
        self.creating = None;
        self.management = None;
        self.attach_at = None;
    }

    pub(super) fn form_save(&mut self, cx: &mut Context<Self>) {
        if self.creating.is_some() { self.send_creation(cx) } else { self.save_management(cx) }
    }

    pub(super) fn form_back(&mut self, cx: &mut Context<Self>) {
        if self.attach_at.take().is_some() {
            cx.notify();
        } else if self.creating.is_some() {
            if !self.session.creation.busy {
                self.creating = None;
                self.session.reset_creation();
                cx.notify();
            }
        } else {
            self.manage_back(cx)
        }
    }

    pub(super) fn new_field(&self, hint: &'static str, initial: &str, cx: &mut Context<Self>) -> Field {
        let field = cx.new(|cx| ShortField::new(hint, Some(self.focus.clone()), cx));
        field.update(cx, |v, cx| v.set_text(initial, cx));
        cx.subscribe(&field, |v, _, event, cx| {
            match event {
                FieldEvent::Escape => v.form_back(cx),
                FieldEvent::Changed(_) => v.form_changed(cx),
                FieldEvent::Submit(_) => (),
            }
            cx.notify();
        })
        .detach();
        field
    }

    pub(super) fn form_shell(
        &self,
        title: &'static str,
        body: Div,
        ok: Option<&'static str>,
        error: Option<&str>,
        busy: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.preferences;
        let h = unscaled(window.viewport_size().height) - title::title_height(window);
        let b = st::defaultBox.buttonPadding;
        let mut footer = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_end()
            .px(px(b.right))
            .pt(px(b.top))
            .pb(px(b.bottom))
            .gap(px(b.left))
            .child(box_button("form-back", p.text("Отмена", "Cancel").into(), st::defaultBoxButton).on_click(
                cx.listener(|v, _, w, cx| {
                    v.focus.focus(w);
                    v.form_back(cx)
                }),
            ));
        if let Some(ok) = ok {
            footer = footer.child(
                box_button("form-ok", if busy { "…" } else { ok }.into(), st::defaultBoxButton).when(!busy, |s| {
                    s.on_click(cx.listener(|v, _, w, cx| {
                        v.focus.focus(w);
                        v.form_save(cx)
                    }))
                }),
            );
        }
        let card = box_card("form-box", st::boxWideWidth, h)
            .overflow_hidden()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(box_title(title))
            .child(div().id(title).min_h_0().overflow_y_scroll().child(body))
            .when_some(error, |s, e| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .px(px(st::boxTitlePosition.x))
                        .text_color(color(st::attentionBoxButton.textFg))
                        .child(e.to_owned()),
                )
            })
            .child(footer);
        div().absolute().inset_0().child(
            div()
                .id("form-layer")
                .occlude()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(st::layerBg))
                .on_click(cx.listener(|v, _, w, cx| {
                    v.focus.focus(w);
                    v.form_back(cx)
                }))
                .child(card),
        )
    }
}

pub(super) fn column() -> Div {
    div().flex().flex_col().w_full().flex_shrink_0()
}

pub(super) fn field_line(field: &Field, enabled: bool, cx: &gpui::App) -> Div {
    let m = st::editPeerDescriptionMargins;
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .mx(px(m.left))
        .mt(px(m.top))
        .mb(px(m.bottom))
        .min_h(px(st::editPeerDescription.heightMin))
        .border_b(px(st::lineWidth as f32))
        .border_color(color(st::shadowFg))
        .when(enabled, |s| s.child(field.clone()))
        .when(!enabled, |s| {
            s.text_color(color(st::windowSubTextFg)).child(elided(field.read(cx).value().to_owned()))
        })
}

pub(super) fn heading(text: impl Into<gpui::SharedString>) -> Div {
    let m = st::createPollFieldTitlePadding;
    div()
        .pt(px(m.top))
        .pb(px(m.bottom))
        .px(px(m.left))
        .flex_shrink_0()
        .child(line(st::semiboldFont).text_color(color(st::windowActiveTextFg)).child(text.into()))
}

pub(super) fn note(text: impl Into<gpui::SharedString>) -> Div {
    let m = st::createPollLimitPadding;
    div()
        .px(px(m.left))
        .pt(px(m.top))
        .pb(px(m.bottom))
        .flex_shrink_0()
        .text_color(color(st::windowSubTextFg))
        .child(text.into())
}

pub(super) fn toggle(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    on: bool,
    enabled: bool,
) -> Stateful<Div> {
    let m = st::createPollCheckboxMargin;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .flex_shrink_0()
        .py(px(m.top))
        .px(px(m.left))
        .gap(px(st::peerListBox.item.photoPosition.x))
        .child(check_mark(on))
        .child(line(st::normalFont).flex().min_w_0().child(elided(label)))
        .when(enabled, |s| s.cursor_pointer().hover(|s| s.bg(color(st::windowBgOver))))
        .when(!enabled, |s| s.opacity(0.45))
}

pub(super) fn separator() -> Div {
    div()
        .flex_shrink_0()
        .my(px(st::editPeerTopButtonsLayoutSkip))
        .h(px(st::lineWidth as f32))
        .bg(color(st::shadowFg))
}

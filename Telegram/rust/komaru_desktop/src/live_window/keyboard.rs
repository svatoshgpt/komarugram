use super::original::*;
use super::*;
use komaru_desktop::telegram::keyboard::{Color, Keyboard};
use komaru_style as st;

impl LiveWindow {
    fn active_keyboard(&self) -> Option<&Keyboard> {
        self.session.keyboard().filter(|_| self.message_field() && self.session.editing.is_none()
            && !self.session.draft_locked())
    }

    pub(super) fn keyboard_hint(&self) -> Option<&str> {
        let k = self.active_keyboard()?;
        (k.shown && !k.placeholder.is_empty()).then_some(&k.placeholder)
    }

    pub(super) fn reply_target(&self) -> Option<i64> {
        self.session.draft().and_then(|d| d.reply).or_else(|| self.session.forced_reply())
    }

    pub(super) fn cancel_forced_reply(&mut self, reply: Option<i64>, cx: &mut Context<Self>) {
        if reply.is_none() && self.session.forced_reply().is_some() && self.session.draft().is_none_or(|d| d.reply.is_none()) {
            self.session.show_keyboard(false);
            cx.notify();
        }
    }

    pub(super) fn keyboard_toggle(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<Div>> {
        let k = self.active_keyboard().filter(|k| !k.force)?;
        let show = !k.shown;
        let icon = if show { st::historyBotKeyboardShow } else { st::historyBotKeyboardHide };
        Some(icon_button("bot-keyboard-toggle", icon).on_click(cx.listener(move |v, _, window, cx| {
            v.session.show_keyboard(show);
            v.focus.focus(window);
            cx.notify();
        })))
    }

    pub(super) fn bot_keyboard(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let k = self.active_keyboard().filter(|k| !k.force && k.shown)?;
        let id = k.id;
        let scroll = st::botKbScroll;
        let normal = st::botKbButton;
        let font = st::botKbStyle.font;
        let narrow = k.rows.iter().any(|row| {
            let available = (width - scroll.width) / row.len() as f32 - normal.margin - 2. * normal.padding;
            row.iter().any(|b| message::natural_width(window, &b.label, &Default::default(), real_size(font.size)) > available)
        });
        let style = if narrow { st::botKbTinyButton } else { normal };
        let count = k.rows.len() as f32;
        let max = st::historyComposeFieldMaxHeight - st::historyAttach.height;
        let gaps = scroll.deltat + scroll.deltab + (count - 1.) * style.margin;
        let height = if k.resize { style.height } else { ((max - gaps) / count).max(style.height) };
        let mut list = div().id(("bot-keyboard", id as u64)).flex().flex_col().min_h_0()
            .bg(color(st::historyComposeAreaBg)).max_h(px(max)).overflow_y_scroll()
            .pl(px(style.margin)).pr(px(scroll.width)).pt(px(scroll.deltat)).pb(px(scroll.deltab))
            .gap(px(style.margin));
        for (i, row) in k.rows.iter().enumerate() {
            let mut line = div().id(("bot-row", i)).flex().flex_shrink_0().gap(px(style.margin)).h(px(height));
            for (j, b) in row.iter().enumerate() {
                let bg = match b.color {
                    Color::Normal => st::botKbBg,
                    Color::Primary => st::botKbPrimaryBg,
                    Color::Danger => st::botKbDangerBg,
                    Color::Success => st::botKbSuccessBg,
                };
                let fg = if b.color == Color::Normal { st::botKbColor } else { st::storiesComposeWhiteText };
                let key = (i, j);
                let button = div().id(("bot-key", j)).relative().flex().flex_1().min_w_0().items_center()
                    .justify_center().rounded(px(st::roundRadiusSmall)).bg(color(bg))
                    .text_color(color(fg)).px(px(style.padding))
                    .child(original::line(font).flex().min_w_0().child(elided(b.label.clone())))
                    .when(!b.enabled, |s| s.opacity(0.5).cursor_default())
                    .when(b.enabled, |s| s.cursor_pointer()
                        .child(widgets::ripple(("keyboard", id, key), st::roundRadiusSmall, style.ripple.color))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.session.press_key(id, i, j);
                            v.refresh(cx);
                        })));
                line = line.child(button);
            }
            list = list.child(line);
        }
        Some(div().flex().flex_col().min_h_0().child(list))
    }

    pub(super) fn demo_keyboard(&mut self) {
        use serde_json::json;
        let chat = self.session.history.chat;
        self.session.apply(&json!({"@type":"updateChatReplyMarkup","chat_id":chat,"reply_markup_message_id":2}));
        let key = |name: &str, action: &str, color: &str| json!({"text":name,
            "type":{"@type":format!("keyboardButtonType{action}")},"style":{"@type":format!("buttonStyle{color}")}});
        for req in self.session.take_requests() {
            if req["@extra"]["kind"] == "keyboard" {
                self.session.apply(&json!({"@type":"message","chat_id":chat,"id":2,"@extra":req["@extra"],
                    "reply_markup":{"@type":"replyMarkupShowKeyboard","resize_keyboard":true,"one_time":true,
                        "input_field_placeholder":"Выберите действие","rows":[
                            [key("Начать","Text","Primary"),key("Справка","Text","Default")],
                            [key("Да","Text","Success"),key("Нет","Text","Danger")],
                            [key("Отправить номер","RequestPhoneNumber","Default"),key("Геопозиция","RequestLocation","Default")],
                            [key("Чат","RequestChat","Default"),key("Web App","WebApp","Default")]]}}));
            }
        }
    }
}

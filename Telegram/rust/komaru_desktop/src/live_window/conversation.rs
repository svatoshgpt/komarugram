use super::original::*;
use super::visuals::*;
use super::*;
use komaru_style as st;

impl LiveWindow {
    /// The chat with its third column.
    pub(super) fn history(
        &self,
        width: f32,
        narrow: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let h = &self.session.history;
        let panel = div().relative().flex().flex_col().flex_1().min_w_0().min_h_0().bg(rgb(
            if self.preferences.dark_background { 0 } else { colors::back() },
        ));
        let Some(chat) = self.session.dialogs.get(&h.chat) else {
            return panel.items_center().justify_center().child(Self::service_pill(
                self.preferences.text("Выберите чат, чтобы начать общение", "Select a chat to start messaging"),
            ));
        };
        let third = if self.side_profile && (self.profile_open || self.selector.column) {
            self.third_width
        } else {
            0.
        };
        let chat_width = width - third;
        let view = cx.weak_entity();
        let messages = list(self.messages.clone(), move |index, window, cx| {
            view.read_with(cx, |shell, _| {
                let Some(chat) = shell.session.dialogs.get(&shell.session.history.chat) else {
                    return div();
                };
                shell.message(index, chat, chat_width, view.clone(), window)
            })
            .unwrap_or_else(|_| div())
            .into_any_element()
        });
        let mut conversation = panel
            .child(self.chat_bar(h.chat, chat, narrow, cx))
            .children(self.player_bar(chat_width, cx))
            .children(self.pinned_bar(cx))
            .children(self.bot_bar(h.chat, chat, cx));
        if self.visible.is_empty() {
            conversation = conversation.child(
                div().flex().flex_1().items_center().justify_center().child(Self::service_pill(if h.loading {
                    self.preferences.text("Загрузка…", "Loading…")
                } else {
                    self.preferences.text("Здесь пока нет сообщений", "No messages here yet")
                })),
            );
        } else {
            let mut scroll = div()
                .relative()
                .flex()
                .min_h_0()
                .flex_1()
                .pb(px(st::historyPaddingBottom))
                .child(self.selection_area(cx))
                .child(messages.size_full())
                .child({
                    let view = cx.weak_entity();
                    let own = scrollbar::Scrolled::Rows(self.messages.clone());
                    scrollbar::scrollbar_with("messages", st::historyScroll, own.clone(), 0., move |cx| {
                        let (view, left) = (view.clone(), own.below());
                        cx.defer(move |cx| {
                            let _ = view.update(cx, |v, cx| {
                                let end = v.visible.len().saturating_sub(left as usize);
                                v.messages_scrolled(left > 0.01, end, cx);
                            });
                        });
                    })
                });
            if h.has_newer || self.away_from_bottom {
                let button = st::historyToDown;
                let place = st::historyToDownPosition;
                scroll = scroll.child(
                    div()
                        .id("jump")
                        .absolute()
                        .right(px(place.x))
                        .bottom(px(place.y))
                        .cursor_pointer()
                        .child(glyph(button.iconBelow))
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(glyph(button.iconAbove)),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.away_from_bottom = false;
                            if v.session.history.has_newer {
                                v.session.latest();
                                v.visible.clear();
                                v.messages.reset(0);
                                v.refresh(cx);
                            } else {
                                v.messages.reset(v.visible.len());
                                cx.notify();
                            }
                        })),
                );
            }
            scroll = scroll.children(self.scroll_date(chat_width, cx));
            conversation = conversation.child(scroll);
        }
        conversation = conversation.child(self.composer(chat, cx)).children(self.bot_keyboard(chat_width, window, cx));
        if self.selector.popup {
            let full = unscaled(window.viewport_size().height);
            let height = (full * st::emojiPanHeightRatio as f32).clamp(st::emojiPanMinHeight, st::emojiPanMaxHeight);
            conversation = conversation.child(
                div()
                    .absolute()
                    .right(px(4.))
                    .bottom(px(st::historyAttach.height + 4.))
                    .w(px(st::emojiPanWidth.min(chat_width - 8.)))
                    .h(px(height.min(full - 160.)))
                    .occlude()
                    .rounded(px(st::emojiPanRadius))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(self.selector_panel(cx)),
            );
        }
        conversation = conversation.children(self.drop_area(cx));
        div().flex().flex_1().min_w_0().min_h_0().child(conversation).when(third > 0., |s| {
            s.child(
                div()
                    .relative()
                    .w(px(third))
                    .flex_shrink_0()
                    .border_l(px(st::lineWidth))
                    .border_color(color(st::shadowFg))
                    .child(if self.selector.column { self.selector_panel(cx) } else { self.profile_side(third, window, cx) })
                    .child(self.column_edge(1, cx)),
            )
        })
    }
}

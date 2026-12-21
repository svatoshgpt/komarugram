use gpui::{
    Context, Div, IntoElement, ListAlignment, ListState, PathPromptOptions, Render, Window, div,
    list, prelude::*, px, rgb,
};
use komaru_desktop::archive::{self, Archive, Message};
use std::path::PathBuf;
use std::sync::Arc;

enum ArchiveState {
    Empty,
    Loading,
    Loaded(Arc<Archive>),
    Failed(String),
}

pub struct ChatWindow {
    archive: ArchiveState,
    selected: usize,
    chats: ListState,
    messages: ListState,
}

impl ChatWindow {
    pub fn new(path: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let mut window = Self {
            archive: ArchiveState::Empty,
            selected: 0,
            chats: ListState::new(0, ListAlignment::Top, px(120.0)),
            messages: ListState::new(0, ListAlignment::Bottom, px(240.0)),
        };
        if let Some(path) = path {
            window.load(path, cx);
        }
        window
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let ArchiveState::Loaded(archive) = &self.archive else {
            return;
        };
        if index != self.selected
            && let Some(chat) = archive.conversations.get(index)
        {
            self.selected = index;
            self.messages = ListState::new(chat.messages.len(), ListAlignment::Bottom, px(240.0));
            cx.notify();
        }
    }

    fn choose_export(&mut self, cx: &mut Context<Self>) {
        if matches!(&self.archive, ArchiveState::Loading) {
            return;
        }
        let selected = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Выберите result.json".into()),
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(paths))) = selected.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = view.update(cx, |window, cx| window.load(path, cx));
            }
        })
        .detach();
    }

    fn load(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.archive = ArchiveState::Loading;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { archive::open(&path) })
                .await;
            let _ = view.update(cx, |window, cx| {
                window.archive = match result {
                    Ok(archive) => {
                        window.selected = 0;
                        window.chats = ListState::new(
                            archive.conversations.len(),
                            ListAlignment::Top,
                            px(120.0),
                        );
                        let count = archive
                            .conversations
                            .first()
                            .map_or(0, |chat| chat.messages.len());
                        window.messages = ListState::new(count, ListAlignment::Bottom, px(240.0));
                        ArchiveState::Loaded(Arc::new(archive))
                    }
                    Err(error) => {
                        ArchiveState::Failed(format!("Не удалось открыть экспорт. {error}"))
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn conversation_panes(&self, archive: &Arc<Archive>, cx: &mut Context<Self>) -> Div {
        let Some(chat) = archive.conversations.get(self.selected) else {
            return notice("В экспорте нет чатов");
        };
        let view = cx.weak_entity();
        let selected = self.selected;
        let dialogs = Arc::clone(archive);
        let chat_list = list(self.chats.clone(), move |index, _, _| {
            let view = view.clone();
            let chat = &dialogs.conversations[index];
            div()
                .id(("conversation", index))
                .cursor_pointer()
                .mx_2()
                .px_3()
                .py_2()
                .rounded_md()
                .overflow_hidden()
                .bg(rgb(if selected == index {
                    0x30456a
                } else {
                    0x1a202a
                }))
                .hover(|style| style.bg(rgb(0x273650)))
                .child(crate::peer_name::label(
                    ("archive-title", index),
                    &chat.title,
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0xafbdd0))
                        .child(chat.messages.len().to_string()),
                )
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |shell, cx| shell.select(index, cx));
                })
                .into_any_element()
        });
        let history = if chat.messages.is_empty() {
            notice("В этом чате нет сообщений")
        } else {
            let archive = Arc::clone(archive);
            div().size_full().child(
                list(self.messages.clone(), move |index, _, _| {
                    message_row(&archive.conversations[selected].messages[index], index)
                        .into_any_element()
                })
                .size_full(),
            )
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .w(px(250.0))
                    .h_full()
                    .flex_shrink_0()
                    .bg(rgb(0x1a202a))
                    .child(chat_list.size_full()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .px_4()
                            .py_3()
                            .text_lg()
                            .bg(rgb(0x202938))
                            .child(crate::peer_name::label("archive-header", &chat.title)),
                    )
                    .child(div().flex().flex_1().min_h_0().child(history)),
            )
    }
}

impl Render for ChatWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.archive {
            ArchiveState::Empty => notice("Откройте JSON-экспорт истории Telegram"),
            ArchiveState::Loading => notice("Загружаем историю…"),
            ArchiveState::Loaded(archive) => self.conversation_panes(archive, cx),
            ArchiveState::Failed(error) => notice(error.clone()),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x171b23))
            .text_color(rgb(0xe5ebf5))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child("История чатов")
                    .child(
                        div()
                            .id("open-export")
                            .cursor_pointer()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x30456a))
                            .hover(|style| style.bg(rgb(0x3e5988)))
                            .child("Открыть экспорт")
                            .on_click(cx.listener(|shell, _, _, cx| shell.choose_export(cx))),
                    ),
            )
            .child(body)
    }
}

fn notice(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .text_color(rgb(0xafbdd0))
        .child(text.into())
}

fn message_row(message: &Message, index: usize) -> Div {
    let mut bubble = div()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_md()
        .bg(rgb(0x273141));
    if let Some(sender) = &message.sender {
        bubble = bubble.child(
            crate::peer_name::label(("archive-sender", index), sender)
                .text_sm()
                .text_color(rgb(0xa6c8ff)),
        );
    }
    if !message.text.is_empty() {
        bubble = bubble.child(message.text.clone());
    }
    if let Some(action) = &message.action {
        bubble = bubble.child(
            div()
                .text_sm()
                .text_color(rgb(0xafbdd0))
                .child(action.clone()),
        );
    }
    if let Some(attachment) = &message.attachment {
        bubble = bubble.child(
            div()
                .text_sm()
                .text_color(rgb(0xa6c8ff))
                .child(attachment.clone()),
        );
    }
    if let Some(date) = &message.date {
        bubble = bubble.child(
            div()
                .text_xs()
                .text_color(rgb(0xafbdd0))
                .child(date.replace('T', " ")),
        );
    }
    div().px_4().py_1().child(bubble)
}

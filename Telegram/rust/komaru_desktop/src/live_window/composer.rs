//! The field of a message with its buttons, by
//! `HistoryWidget::moveFieldControls`.

use super::original::*;
use super::popups::{Body, Popup};
use super::*;
use gpui::AnyElement;
use komaru_desktop::clipboard::Pasted;
use komaru_desktop::telegram::{Dialog, Writing};
use komaru_style as st;
use std::path::PathBuf;
use std::rc::Rc;

/// `historyEmojiCircle`.
const EMOJI_RING: f32 = 20.;

impl LiveWindow {
    /// A line about the message that is answered or changed.
    fn target_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.preferences;
        if self.has_forward() {
            return Some(self.forward_bar(cx));
        }
        let (id, icon, title) = if let Some(editing) = &self.session.editing {
            let title = if editing.busy {
                p.text("Сохранение…", "Saving…").to_owned()
            } else {
                p.text("Редактирование", "Edit message").to_owned()
            };
            (editing.id, st::menuIconEdit, title)
        } else {
            let id = self.reply_target().filter(|_| !self.search_mode)?;
            let row = self.session.history.rows.get(&id);
            let who = row.and_then(|row| {
                let peer = row.user.map(komaru_desktop::telegram::Peer::User);
                peer.or(row.sender_chat.map(komaru_desktop::telegram::Peer::Chat))
            });
            let name = who.map(|who| self.session.peer_name(who)).filter(|name| !name.is_empty());
            let title = match name {
                Some(name) if p.english => format!("Reply to {name}"),
                Some(name) => format!("В ответ {name}"),
                None => p.text("Ответ", "Reply").to_owned(),
            };
            (id, st::historyReplyIcon, title)
        };
        let label = self.session.history.rows.get(&id).is_some_and(|row| row.label);
        let style = st::defaultMessageBar;
        let place = st::historyReplyIconPosition;
        Some(
            div()
                .id("target")
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .h(px(st::historyReplyHeight))
                .pl(px(st::historyReplySkip))
                .bg(color(st::historyComposeAreaBg))
                .cursor_pointer()
                .child(div().absolute().left(px(place.x)).top(px(place.y)).child(glyph(icon)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            line(style.title.font).flex().text_color(color(st::historyReplyNameFg)).child(elided(title)),
                        )
                        .child(
                            line(style.text.font)
                                .flex()
                                .text_color(color(if label { st::historyReplyNameFg } else { style.textFg }))
                                .child(elided(self.message_preview(id).replace('\n', " "))),
                        ),
                )
                .child(icon_button("cancel-target", st::historyReplyCancel).on_click(cx.listener(|v, _, _, cx| {
                    cx.stop_propagation();
                    if v.session.editing.is_some() {
                        v.cancel_edit(cx);
                    } else {
                        v.set_reply(None, cx);
                    }
                })))
                .on_click(cx.listener(move |v, _, _, cx| v.jump_to(id, cx)))
                .into_any_element(),
        )
    }

    pub(super) fn message_preview(&self, id: i64) -> String {
        let row = self.session.history.rows.get(&id);
        row.map(|row| row.body.chars().take(110).collect())
            .unwrap_or_else(|| self.preferences.text("Перейти к сообщению", "Go to message").into())
    }

    /// A button in place of the field, by `updateControlsVisibility`.
    fn instead(&self, chat: &Dialog, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.preferences;
        let id = self.session.history.chat;
        let writing = self.session.writing(id);
        let text = match writing {
            Writing::Allowed => return None,
            Writing::Listening if chat.muted => p.text("ВКЛ. УВЕДОМЛЕНИЯ", "UNMUTE"),
            Writing::Listening => p.text("ОТКЛ. УВЕДОМЛЕНИЯ", "MUTE"),
            Writing::Join if chat.channel => p.text("ПОДПИСАТЬСЯ", "JOIN CHANNEL"),
            Writing::Join => p.text("ВСТУПИТЬ В ГРУППУ", "JOIN GROUP"),
            Writing::Forbidden => {
                p.text("В этой группе нельзя писать сообщения.", "Sending messages is not allowed in this group.")
            }
        };
        let style = st::historyComposeButton;
        let base = div()
            .flex_shrink_0()
            .border_t(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .bg(color(style.bgColor));
        if writing == Writing::Forbidden {
            return Some(
                base.child(
                    line(st::normalFont)
                        .flex()
                        .justify_center()
                        .h(px(style.height))
                        .pt(px(style.textTop))
                        .text_color(color(st::historyComposeAreaFg))
                        .child(text),
                ),
            );
        }
        let muted = chat.muted;
        Some(
            base.child(
                line(style.font)
                    .id("compose-button")
                    .relative()
                    .flex()
                    .justify_center()
                    .h(px(style.height))
                    .pt(px(style.textTop))
                    .cursor_pointer()
                    .text_color(color(style.color))
                    .hover(|s| s.bg(color(style.overBgColor)))
                    .child(widgets::ripple("compose-button", 0., style.ripple.color))
                    .child(text)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if writing == Writing::Join {
                            v.session.join(id);
                        } else {
                            v.session.mute_chat(id, !muted);
                        }
                        v.refresh(cx);
                    })),
            ),
        )
    }

    pub(super) fn composer(&self, chat: &Dialog, cx: &mut Context<Self>) -> Div {
        if let Some(button) = self.instead(chat, cx) {
            return button;
        }
        let p = self.preferences;
        let field = st::historyComposeField;
        let button = st::historyAttach;
        let hint = p.text("Сообщение…", "Message…");
        let muted = |text: &'static str| div().text_color(color(field.placeholderFg)).child(text);
        let content = if self.search_mode {
            div()
                .id("resume")
                .flex_1()
                .min_w_0()
                .cursor_text()
                .child(muted(hint))
                .on_click(cx.listener(|v, _, _, cx| v.toggle_search(cx)))
                .into_any_element()
        } else if self.session.draft_locked() {
            muted(p.text(
                "Сложный черновик. Завершите его в Telegram Desktop.",
                "Finish editing this draft in Telegram Desktop.",
            ))
            .flex_1()
            .into_any_element()
        } else {
            self.covered_input(hint).unwrap_or_else(|| self.input(cx)).into_any_element()
        };
        let editing = self.session.editing.is_some();
        let empty = (!self.has_forward() && self.editor.value.trim().is_empty()) || self.borrowed() || self.search_mode;
        let send = if editing {
            st::historyEditSaveIcon
        } else {
            st::historySendIcon
        };
        let top = (button.height - height(st::historyTextStyle.font)) / 2.;
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .bg(color(st::historyComposeAreaBg))
            .border_t(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .children(self.suggestion_list(cx))
            .children(self.target_bar(cx))
            .when(!self.search_mode, |s| {
                s.children(self.calculation_label().map(|label| {
                    div()
                        .id("insert-calculation")
                        .px(px(st::historyReplySkip))
                        .py_1()
                        .cursor_pointer()
                        .truncate()
                        .text_color(color(st::windowActiveTextFg))
                        .child(label)
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.accept_calculation(cx);
                        }))
                }))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .items_end()
                    .px(px(st::historySendRight))
                    .min_h(px(button.height))
                    .child(self.voice_mouse(cx))
                    .child(icon_button("attach", button).on_click(cx.listener(|v, event: &gpui::ClickEvent, _, cx| {
                        v.attach_at = Some(event.position());
                        cx.notify();
                    })))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .py(px(top))
                            .pl(px(field.placeholderMargins.left))
                            .text_size(px(real_size(field.style.font.size)))
                            .line_height(px(height(field.style.font)))
                            .text_color(color(field.textFg))
                            .child(content),
                    )
                    .children(self.keyboard_toggle(cx))
                    .child(
                        icon_button("emoji", st::historyAttachEmoji.inner)
                            .child(
                                div()
                                    .absolute()
                                    .left(px((st::historyAttachEmoji.inner.width - EMOJI_RING) / 2.))
                                    .top(px((st::historyAttachEmoji.inner.height - EMOJI_RING) / 2.))
                                    .size(px(EMOJI_RING))
                                    .rounded_full()
                                    .border(px(st::historyEmojiCircleLine as f32))
                                    .border_color(color(st::historyEmojiCircleFg)),
                            )
                            .on_click(cx.listener(|v, _, _, cx| v.toggle_selector(cx))),
                    )
                    .child(
                        div()
                            .id("send-message")
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .w(px(st::historySendSize.width))
                            .h(px(st::historySendSize.height))
                            .cursor_pointer()
                            .child(if empty && !editing {
                                glyph(voice_bar::RECORD)
                            } else {
                                glyph(send)
                            })
                            .when(empty && !editing, |s| {
                                s.on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(|v, _, _, cx| v.press_voice(cx)),
                                )
                            })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if !empty || editing {
                                    v.submit(cx);
                                }
                            })),
                    )
                    .children(self.voice_layer(cx)),
            )
    }

    pub(super) fn choose_files(&mut self, documents: bool, cx: &mut Context<Self>) {
        if self.session.history.chat == 0 || self.connection.is_none() {
            return;
        }
        let files = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let chat = self.session.history.chat;
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(files))) = files.await {
                let _ = view.update(cx, |v, cx| {
                    if v.session.history.chat == chat {
                        v.confirm_files(files, cx);
                        if let Some(f)=v.file_selection(){f.documents=documents;}
                    }
                });
            }
        })
        .detach();
    }

    /// Where files can be dropped, by `drag_area.cpp`.
    pub(super) fn drop_area(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cx.has_active_drag()
            || self.session.writing(self.session.history.chat) != Writing::Allowed
            || self.search_mode || self.session.editing.is_some() {
            return None;
        }
        let p = self.preferences;
        let (margin, padding) = (st::dragMargin, st::dragPadding);
        let words = |font: st::Font, text: &'static str| {
            line(font).flex().justify_center().text_color(color(st::dragColor)).child(text)
        };
        Some(
            div()
                .id("drop-files")
                .absolute()
                .left(px(padding.left))
                .right(px(padding.right))
                .top(px(visuals::HEADER + margin.top + padding.top))
                .bottom(px(st::historyAttach.height + margin.bottom + padding.bottom))
                .flex()
                .flex_col()
                .justify_center()
                .rounded(px(st::boxRadius))
                .shadow_lg()
                .bg(color(st::windowBg))
                .drag_over::<gpui::ExternalPaths>(|s, _, _, _| s.bg(color(st::windowBgOver)))
                .child(words(st::dragFont, p.text("Перетащите сюда файлы", "Drop files here")))
                .child(words(st::dragSubfont, p.text("для отправки", "to send them")))
                .on_drop(cx.listener(|v, files: &gpui::ExternalPaths, _, cx| {
                    let files: Vec<_> = files.paths().iter().filter(|path| path.is_file()).cloned().collect();
                    v.confirm_files(files, cx);
                }))
                .into_any_element(),
        )
    }

    /// Files or a picture from the clipboard.
    pub(super) fn paste_files(&mut self, cx: &mut Context<Self>) -> bool {
        let files = match komaru_desktop::clipboard::read() {
            None => return false,
            Some(Pasted::Files(files)) => files.into_iter().filter(|file| file.is_file()).collect(),
            Some(Pasted::Picture(bytes)) => {
                let name = format!("komarugram-{}.png", visuals::local_stamp());
                let file = std::env::temp_dir().join(name);
                if std::fs::write(&file, &bytes).is_err() {
                    return false;
                }
                vec![file]
            }
        };
        self.confirm_files(files, cx);
        true
    }

    /// By `boxes/send_files_box.cpp`, nothing is sent without it.
    pub(super) fn confirm_files(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let chat = self.session.history.chat;
        if self.session.writing(chat) != Writing::Allowed {
            return;
        }
        if files.is_empty() || files.len() > 10 || chat == 0 {
            let text = self.preferences.text("Можно отправить до 10 файлов сразу", "Up to 10 files can be sent at once");
            return self.show_toast(text, cx);
        }
        let p = self.preferences;
        self.show_popup(Popup {
            body: Body::Files(Files { chat, topic: self.session.history.topic, ..Default::default() }),
            left: Some((p.text("Добавить", "Add").into(), Rc::new(|v, cx| v.pick_more(None, cx)))),
            ..Default::default()
        }, cx);
        self.change_files(files, None, cx);
    }

    fn pick_more(&mut self, replace: Option<usize>, cx: &mut Context<Self>) {
        let Some(Popup { body: Body::Files(files), .. }) = &self.popup else { return };
        let token = files.token.clone();
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true, directories: false, multiple: replace.is_none(), prompt: None,
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = view.update(cx, |v, cx| {
                    if v.file_selection().is_some_and(|f| Rc::ptr_eq(&f.token, &token)) {
                        v.change_files(paths, replace, cx);
                    }
                });
            }
        }).detach();
    }

    fn file_selection(&mut self) -> Option<&mut Files> {
        match &mut self.popup.as_mut()?.body {
            Body::Files(files) => Some(files),
            _ => None,
        }
    }

    fn change_files(&mut self, paths: Vec<PathBuf>, replace: Option<usize>, cx: &mut Context<Self>) {
        let Some(files) = self.file_selection() else { return };
        if let Some(i) = replace {
            if i >= files.items.len() { return; }
            files.items.remove(i);
        }
        if files.items.len() + paths.len() > 10 {
            let text = self.preferences.text("Можно отправить до 10 файлов сразу", "Up to 10 files can be sent at once");
            return self.show_toast(text, cx);
        }
        let mut jobs = Vec::new();
        for path in paths {
            let kind = match path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase().as_str() {
                "jpg" | "jpeg" | "png" | "webp" => FileKind::Image,
                "mp4" | "mov" | "m4v" => FileKind::Video,
                _ => FileKind::Document,
            };
            let token = Rc::new(());
            jobs.push((token.clone(), path.clone(), kind));
            files.items.insert(replace.unwrap_or(files.items.len()), Attachment {
                path, kind, token, crop: Default::default(), image: None, ratio: 1., bytes: None, video: None,
            });
        }
        self.files_title(cx);
        let side = (st::sendMediaPreviewSize * ui_scale() * real_scale()).ceil() as u32;
        cx.spawn(async move |view, cx| {
            for (token, path, kind) in jobs {
                let (bytes, frame) = cx.background_executor().spawn(async move {
                    let bytes = path.metadata().ok().map(|m| m.len() as i64);
                    let frame = if kind == FileKind::Document { None } else {
                        komaru_desktop::playback::attachment_preview(&path, kind == FileKind::Video, side)
                    };
                    (bytes, frame)
                }).await;
                let active = view.update(cx, |v, cx| {
                    let Some(files) = v.file_selection() else { return false };
                    if let Some(item) = files.items.iter_mut().find(|item| Rc::ptr_eq(&item.token, &token)) {
                        item.bytes = bytes;
                        if let Some((frame, video)) = frame {
                            item.video = video;
                            item.ratio = frame.buffer().width() as f32 / frame.buffer().height().max(1) as f32;
                            item.image = Some(Arc::new(gpui::RenderImage::new([frame])));
                        }
                        cx.notify();
                    }
                    true
                });
                if !matches!(active, Ok(true)) { break; }
            }
        }).detach();
    }

    fn files_title(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let Some(Popup { body: Body::Files(files), title, .. }) = &mut self.popup else { return };
        files.token = Rc::new(());
        let count = files.items.len() as i64;
        if count == 0 { return self.close_popup(cx); }
        let images = files.items.iter().all(|i| i.kind == FileKind::Image);
        *title = if count == 1 {
            match files.items[0].kind {
                FileKind::Image => p.text("Отправить изображение", "Send an image"),
                FileKind::Video => p.text("Отправить видео", "Send a video"),
                FileKind::Document => p.text("Отправить файл", "Send a file"),
            }.into()
        } else if p.english {
            format!("{count} {} selected", if images { "images" } else { "files" }).into()
        } else {
            let forms = if images { ["изображение","изображения","изображений"] } else { ["файл","файла","файлов"] };
            format!("Выбрано {}", top_bar::plural(count, forms)).into()
        };
        cx.notify();
    }

    fn attachment_controls(&self, i: usize, media: bool, cx: &mut Context<Self>) -> Div {
        let style = st::defaultComposeFiles;
        let group = st::sendBoxAlbumGroupSize;
        let (w,h) = if media { (group.width / 2., group.height) } else { (style.buttonFile.width,style.buttonFile.height) };
        let button = |name, icon| div().id((name, i)).w(px(w)).h(px(h)).flex()
            .items_center().justify_center().cursor_pointer().child(glyph(icon));
        div().absolute().flex().when(media, |s| s.bg(color(st::msgDateImgBg)).rounded_full())
            .top(px(if media { st::sendBoxAlbumGroupSkipTop } else { st::sendBoxFileGroupSkipTop }))
            .right(px(if media { st::sendBoxAlbumGroupSkipRight } else { st::sendBoxFileGroupSkipRight }))
            .child(button("replace-file", if media { st::sendBoxAlbumButtonMediaMore } else { style.buttonFileEdit })
                .on_click(cx.listener(move |v, _, _, cx| v.pick_more(Some(i), cx))))
            .child(button("delete-file", if media { st::sendBoxAlbumGroupButtonMediaDelete } else { style.buttonFileDelete })
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(files) = v.file_selection() {
                        if i >= files.items.len() { return; }
                        files.items.remove(i);
                        v.files_title(cx);
                    }
                })))
    }

    fn attachment_row(&self, i: usize, file: &Attachment, cx: &mut Context<Self>) -> Div {
        let style = st::defaultComposeFiles;
        let row = st::attachPreviewLayout;
        let name = file.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let size = file.bytes.map(|b| settings_account::size_text(b, !self.preferences.english)).unwrap_or_default();
        div().relative().flex_shrink_0().h(px(row.thumbSize))
            .child(div().size(px(row.thumbSize)).rounded_full().bg(color(style.iconBg))
                .flex().items_center().justify_center().child(glyph(style.iconDocument)))
            .child(line(st::semiboldFont).absolute().flex().top(px(row.nameTop)).text_color(color(style.nameFg))
                .left(px(row.thumbSize + row.thumbSkip)).right(px(2. * style.buttonFile.width)).child(elided(name)))
            .child(line(st::normalFont).absolute().top(px(row.statusTop)).left(px(row.thumbSize + row.thumbSkip))
                .text_color(color(style.statusFg)).child(size))
            .child(self.attachment_controls(i, false, cx))
    }

    pub(super) fn file_panel(&self, files: &Files, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let width = st::sendMediaPreviewSize;
        let style = st::defaultComposeFiles;
        let field = style.caption;
        let mut content = div().id("files-scroll").min_h_0().flex().flex_col().overflow_y_scroll()
            .gap(px(st::sendMediaRowSkip));
        let mut start = 0;
        while start < files.items.len() {
            let file = &files.items[start];
            if files.documents || file.image.is_none() {
                content = content.child(self.attachment_row(start, file, cx));
                start += 1;
                continue;
            }
            let ratios: Vec<_> = files.items[start..].iter().take_while(|f| f.image.is_some()).map(|f| f.ratio).collect();
            let (tiles, h) = if ratios.len() == 1 {
                let h = (width / ratios[0]).min((width * 1.5).min(st::confirmMaxHeight)).round();
                let w = (h * ratios[0]).round().min(width);
                let height = h.max(st::sendBoxAlbumGroupSize.height + 2. * st::sendBoxAlbumGroupSkipTop);
                let tile = album::Tile {
                    x: (width - w) / 2., y: (height - h) / 2., width: w, height: h, sides: [true; 4],
                };
                (vec![tile], height)
            } else {
                album::layout(&ratios, width, st::historyGroupWidthMin, st::historyGroupSkip / 2.)
            };
            let mut grid = div().relative().flex_shrink_0().w(px(width)).h(px(h));
            for (index, tile) in tiles.into_iter().enumerate() {
                let i = start + index;
                let file = &files.items[i];
                let [a,b,c,d] = tile.corners([st::roundRadiusLarge;4]);
                let single = ratios.len() == 1;
                let image = if single { file.image.clone().unwrap() } else { file.tile(tile, cx) };
                let original = Arc::ptr_eq(&image, file.image.as_ref().unwrap());
                let image = gpui::img(image).absolute().w(px(tile.width)).h(px(tile.height))
                    .object_fit(if original { gpui::ObjectFit::Contain } else { gpui::ObjectFit::Fill })
                    .rounded_tl(px(a)).rounded_tr(px(b)).rounded_br(px(c)).rounded_bl(px(d));
                grid = grid.child(div().absolute().overflow_hidden().left(px(tile.x)).top(px(tile.y)).w(px(tile.width)).h(px(tile.height))
                    .child(image).when(file.kind == FileKind::Video, |s| s.child(div().absolute().inset_0()
                        .flex().items_center().justify_center().child(glyph(st::historyFileThumbPlay))))
                    .child(self.attachment_controls(i,true,cx)));
            }
            content = content.child(grid);
            start += ratios.len();
        }
        let multiple = files.items.len() > 1;
        let label = if multiple { p.text("Отправить как файлы","Send as files") } else { p.text("Отправить как файл","Send as file") };
        let emoji = style.emoji.inner;
        div().flex().flex_col().min_h_0().mx(px((st::boxWideWidth - width) / 2.))
            .child(content)
            .when(files.items.iter().any(|f| f.kind != FileKind::Document), |s| s.child(
                div().id("as-document").flex().flex_shrink_0().items_center().cursor_pointer()
                    .my(px(st::sendMediaRowSkip)).gap(px(st::sendMediaRowSkip))
                    .child(popups::check_mark(files.documents)).child(line(style.checkbox.style.font).child(label))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(files) = v.file_selection() { files.documents = !files.documents; cx.notify(); }
                    }))))
            .when(files.emoji, |s| s.child(self.caption_emoji(cx)))
            .child(div().flex().items_center().flex_shrink_0().pt(px(st::boxAttachEmojiTop))
                .pb(px(field.textMargins.bottom)).border_b(px(field.border)).border_color(color(field.borderFg))
                .text_size(px(real_size(field.style.font.size))).child(self.input(cx))
                .child(icon_button("caption-emoji", emoji)
                    .child(div().absolute().left(px((emoji.width - EMOJI_RING)/2.)).top(px((emoji.height - EMOJI_RING)/2.))
                        .size(px(EMOJI_RING)).rounded_full().border(px(st::historyEmojiCircleLine as f32))
                        .border_color(color(style.emoji.lineFg)))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(files) = v.file_selection() { files.emoji = !files.emoji; cx.notify(); }
                    }))))
    }

    fn caption_emoji(&self, cx: &mut Context<Self>) -> Div {
        let size = st::defaultEmojiPan.desiredSize;
        let cols = ((st::sendMediaPreviewSize / size).floor() as usize).max(1);
        let items: Vec<_> = emoji::SOURCE.split('"').skip(1).step_by(2).collect();
        let view = cx.weak_entity();
        div().flex_shrink_0().h(px(st::emojiPanMinHeight / 2.)).child(
            gpui::uniform_list("caption-icons", items.len().div_ceil(cols), move |range, _, _| {
                range.map(|row| {
                    let start = row * cols;
                    div().flex().h(px(size)).children(items[start..].iter().take(cols).enumerate().map(|(i, &text)| {
                        let view = view.clone();
                        div().id(("caption-icon", start + i)).flex().items_center().justify_center().size(px(size))
                            .cursor_pointer().hover(|s| s.bg(color(st::defaultEmojiPan.overBg)))
                            .child(emoji::view(text, st::emojiSize * 4. / 3.))
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    v.insert_field_text(None, text);
                                    cx.notify();
                                });
                            })
                    }))
                }).collect()
            }).size_full()
        )
    }
}

#[derive(Default)]
pub(super) struct Files {
    token: Rc<()>,
    pub chat: i64,
    pub topic: i64,
    pub documents: bool,
    emoji: bool,
    items: Vec<Attachment>,
}

impl Files {
    pub fn paths(&self) -> Vec<(PathBuf, Option<[i64; 3]>)> {
        self.items.iter().map(|i| (i.path.clone(), i.video)).collect()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum FileKind { Image, Video, Document }

struct Attachment {
    path: PathBuf,
    token: Rc<()>,
    kind: FileKind,
    bytes: Option<i64>,
    ratio: f32,
    /// The width, the height and the length of a video, once they are known.
    video: Option<[i64; 3]>,
    image: Option<Arc<gpui::RenderImage>>,
    crop: std::cell::RefCell<Crop>,
}

#[derive(Default)]
struct Crop {
    size: (u32, u32),
    image: Option<Arc<gpui::RenderImage>>,
}

impl Drop for Crop {
    fn drop(&mut self) {
        if let Some(image) = self.image.take() {
            widgets::bury(image);
        }
    }
}

impl Attachment {
    fn tile(&self, tile: album::Tile, cx: &mut Context<LiveWindow>) -> Arc<gpui::RenderImage> {
        let real = |side: f32| (side * ui_scale() * real_scale()).round().clamp(1., 4096.) as u32;
        let size = (real(tile.width), real(tile.height));
        let source = self.image.as_ref().unwrap();
        let mut crop = self.crop.borrow_mut();
        if crop.size == size {
            return crop.image.as_ref().unwrap_or(source).clone();
        }
        let token = self.token.clone();
        let image = source.clone();
        *crop = Crop { size, image: None };
        cx.spawn(async move |view, cx| {
            let frame = cx.background_executor().spawn(async move {
                let old = image.size(0);
                let bytes = image.as_bytes(0)?.to_vec();
                let buffer = image::RgbaImage::from_raw(old.width.0 as u32, old.height.0 as u32, bytes)?;
                let scaled = image::DynamicImage::ImageRgba8(buffer)
                    .resize_to_fill(size.0, size.1, image::imageops::FilterType::CatmullRom);
                Some(image::Frame::new(scaled.into_rgba8()))
            }).await;
            let _ = view.update(cx, |v, cx| {
                let Some(files) = v.file_selection() else { return };
                let Some(file) = files.items.iter_mut().find(|f| Rc::ptr_eq(&f.token, &token)) else { return };
                let crop = file.crop.get_mut();
                if crop.size == size && let Some(frame) = frame {
                    *crop = Crop { size, image: Some(Arc::new(gpui::RenderImage::new([frame]))) };
                    cx.notify();
                }
            });
        }).detach();
        source.clone()
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        if let Some(image) = self.image.take() {
            widgets::bury(image);
        }
    }
}

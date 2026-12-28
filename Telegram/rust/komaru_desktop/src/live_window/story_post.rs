//! The box for a new story, by `boxes/send_story_box.cpp`.

mod editor;
use super::my_profile::Card;
use super::original::*;
use super::popups::{Body, Popup, box_card, box_title};
use super::settings::{Right, divider, divider_text, plain, radio, skip, subsection};
use super::*;
use gpui::{AnyElement, RenderImage, canvas, point};
use komaru_desktop::playback::story;
use komaru_desktop::telegram::{Audience, NewStory};
use komaru_style as st;
use std::path::PathBuf;

pub(super) struct StoryCard {
    pub story: NewStory,
    preview: Arc<RenderImage>,
    editor: Option<editor::Editor>,
    /// What was lost on the way.
    note: Option<[&'static str; 2]>,
}

impl Drop for StoryCard {
    fn drop(&mut self) {
        widgets::bury(self.preview.clone());
    }
}

fn is_video(path: &std::path::Path) -> bool {
    let extension = path.extension().map(|part| part.to_string_lossy().to_lowercase());
    extension.is_some_and(|own| ["mp4", "mov", "m4v", "mkv", "avi", "webm", "wmv", "3gp"].contains(&own.as_str()))
}

fn new_path(extension: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("komarugram-story-{}-{number}.{extension}", std::process::id()))
}

/// A small arrow after a text that opens something.
fn arrow() -> impl IntoElement {
    let size = st::storyRowArrowSize;
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut path = gpui::PathBuilder::stroke(px(st::storyRowArrowStroke));
            path.move_to(at(1., 0.));
            path.line_to(at(1. + size / 2., size / 2.));
            path.line_to(at(1., size));
            if let Ok(path) = path.build() {
                window.paint_path(path, color(st::sendStoryRowStyle.subtitleLinkFg));
            }
        },
    )
    .ml(px(st::storyRowArrowSkip))
    .w(px(size / 2. + 2.))
    .h(px(size))
    .flex_shrink_0()
}

impl LiveWindow {
    pub(super) fn choose_story(&mut self, cx: &mut Context<Self>) {
        if self.connection.is_none() || self.mine.preparing {
            return;
        }
        let files = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(files))) = files.await else { return };
            let Some(from) = files.into_iter().next() else { return };
            let video = is_video(&from);
            let started = view.update(cx, |v, cx| {
                v.mine.preparing = true;
                if video {
                    v.show_toast(v.preferences.text("Готовлю видео…", "Preparing the video…"), cx);
                }
            });
            if started.is_err() {
                return;
            }
            let to = new_path(if video { "mp4" } else { "jpg" });
            let path = to.clone();
            let ready = cx
                .background_executor()
                .spawn(async move { if video { story::video(&from, &to) } else { story::photo(&from, &to) } })
                .await;
            let _ = view.update(cx, |v, cx| {
                v.mine.preparing = false;
                let Some(ready) = ready else {
                    let _ = std::fs::remove_file(&path);
                    let text = v.preferences.text("Не удалось открыть этот файл.", "Could not open this file.");
                    return v.show_toast(text, cx);
                };
                v.show_story_card(path, video, ready, cx);
            });
        })
        .detach();
    }

    pub(super) fn show_story_card(&mut self, path: PathBuf, video: bool, ready: story::Ready, cx: &mut Context<Self>) {
        let note = match (ready.cut, ready.silent) {
            (true, false) => Some(["Видео обрезано до минуты.", "The video is cut to a minute."]),
            (false, true) => Some(["Звук этого видео взять не удалось.", "The sound of this video could not be taken."]),
            (true, true) => Some(["Видео обрезано до минуты, звук взять не удалось.", "The video is cut to a minute and has no sound."]),
            (false, false) => None,
        };
        let story = NewStory {
            path: path.to_string_lossy().into_owned(),
            video: video.then(|| ready.duration.as_secs_f64()),
            ..self.mine.last_story.clone()
        };
        let preview = Arc::new(RenderImage::new([ready.preview]));
        self.mine.card = Some(Card::Story(Box::new(StoryCard { story, preview, note, editor: None })));
        cx.notify();
    }

    fn new_story(&mut self) -> Option<&mut NewStory> {
        match &mut self.mine.card {
            Some(Card::Story(card)) => Some(&mut card.story),
            _ => None,
        }
    }

    /// Closes the box, its file is not needed any more.
    pub(super) fn drop_story(&mut self, cx: &mut Context<Self>) {
        if let Some(Card::Story(card)) = self.mine.card.take() {
            let _ = std::fs::remove_file(&card.story.path);
        }
        cx.notify();
    }

    fn post_story(&mut self, cx: &mut Context<Self>) {
        if self.connection.is_none() || self.story_editor().is_some() { return; }
        let Some(story) = self.new_story().cloned() else { return };
        let p = self.preferences;
        if story.audience == Audience::Selected && story.people[2].is_empty() {
            return self.show_toast(p.text("Выберите, кто увидит историю.", "Select who can view the story."), cx);
        }
        self.session.post_story(&story);
        // Who can see stories is kept for the next one.
        self.mine.last_story =
            NewStory { audience: story.audience, people: story.people, screenshots: story.screenshots, ..Default::default() };
        self.mine.card = None;
        self.show_toast(p.text("Публикую историю…", "Posting the story…"), cx);
        self.refresh(cx);
    }

    fn edit_story_caption(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let now = self.new_story().map(|story| story.caption.clone()).unwrap_or_default();
        let limit = if self.session.account.me.premium { 2048 } else { 200 };
        let popup = Popup {
            title: p.text("Подпись", "Caption").into(),
            body: Body::Form {
                labels: vec![p.text("Текст под историей", "Text under the story").into()],
                values: vec![now],
                active: 0,
                secret: false,
            },
            ok: Some((
                p.text("Готово", "Done").into(),
                std::rc::Rc::new(move |v, answer, cx| {
                    let text = answer.values[0].trim().to_owned();
                    if text.encode_utf16().count() > limit {
                        v.show_toast(v.preferences.text("Слишком длинный текст.", "The text is too long."), cx);
                        return false;
                    }
                    if let Some(story) = v.new_story() {
                        story.caption = text;
                    }
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    fn choose_story_time(&mut self, cx: &mut Context<Self>) {
        const HOURS: [i64; 4] = [6, 12, 24, 48];
        let p = self.preferences;
        let now = self.new_story().map_or(24, |story| story.hours);
        let options = HOURS.iter().map(|hours| story_time(*hours, p).into()).collect();
        self.choose(
            p.text("Сколько показывать", "How long to show"),
            options,
            HOURS.iter().position(|hours| *hours == now),
            |v, i, cx| {
                if HOURS[i] != 24 && !v.session.account.me.premium {
                    let text = v.preferences.text("Другой срок доступен с Telegram Premium.", "Other periods need Telegram Premium.");
                    return v.show_toast(text, cx);
                }
                if let Some(story) = v.new_story() {
                    story.hours = HOURS[i];
                }
            },
            cx,
        );
    }

    fn choose_story_album(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let now = self.new_story().and_then(|story| story.album);
        let mut ids = vec![None];
        ids.extend(self.session.mine.albums.iter().map(|(id, _)| Some(*id)));
        let mut names = vec![p.text("Без альбома", "No album").into()];
        names.extend(self.session.mine.albums.iter().map(|(_, name)| name.clone().into()));
        let current = ids.iter().position(|id| *id == now);
        self.choose(
            p.text("Альбом", "Album"),
            names,
            current,
            move |v, i, _| {
                if let Some(story) = v.new_story() {
                    story.album = ids[i];
                }
            },
            cx,
        );
    }

    fn choose_story_people(&mut self, audience: Audience, cx: &mut Context<Self>) {
        let p = self.preferences;
        let place = match audience {
            Audience::Everyone => 0,
            Audience::Contacts => 1,
            Audience::Selected => 2,
            Audience::Close => {
                let now = self.session.mine.close.clone();
                let done = |v: &mut Self, people, cx: &mut Context<Self>| {
                    v.session.set_close_friends(people);
                    v.refresh(cx);
                };
                return self.choose_chats(p.text("Близкие друзья", "Close Friends"), now, true, done, cx);
            }
        };
        let title = if place == 2 {
            p.text("Кто увидит историю", "Select Contacts")
        } else {
            p.text("Кто не увидит историю", "Exclude Contacts")
        };
        let now = self.new_story().map(|story| story.people[place].clone()).unwrap_or_default();
        let done = move |v: &mut Self, people, _: &mut Context<Self>| {
            if let Some(story) = v.new_story() {
                story.people[place] = people;
            }
        };
        self.choose_chats(title, now, true, done, cx);
    }

    /// One of the choices of who can see the story.
    fn audience_row(&self, card: &StoryCard, own: Audience, last: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let style = st::sendStoryRowStyle;
        let people = |list: &[i64], none: [&'static str; 2], except: bool| -> String {
            match list {
                [] => p.text(none[0], none[1]).to_owned(),
                [one] if except => format!("{} {}", p.text("кроме:", "except"), self.person(*one)),
                [one] => self.person(*one),
                many if p.english => format!("{}{} people", if except { "except " } else { "" }, many.len()),
                many if except => format!("кроме {}", top_bar::plural(many.len() as i64, ["человека", "человек", "человек"])),
                many => top_bar::plural(many.len() as i64, ["человек", "человека", "человек"]),
            }
        };
        let (id, title, icon, from, to, text) = match own {
            Audience::Everyone => (
                "story-everyone",
                p.text("Все", "Everyone"),
                st::storyPrivacyIconEveryone,
                st::historyPeer4UserpicBg,
                st::historyPeer4UserpicBg2,
                people(&card.story.people[0], ["исключить людей", "exclude people"], true),
            ),
            Audience::Contacts => (
                "story-contacts",
                p.text("Мои контакты", "My Contacts"),
                st::storyPrivacyIconContacts,
                st::historyPeer5UserpicBg,
                st::historyPeer5UserpicBg2,
                people(&card.story.people[1], ["исключить людей", "exclude people"], true),
            ),
            Audience::Close => (
                "story-close",
                p.text("Близкие друзья", "Close Friends"),
                st::storyPrivacyIconCloseFriends,
                st::historyPeer2UserpicBg,
                st::historyPeer2UserpicBg2,
                people(&self.session.mine.close, ["изменить список", "edit list"], false),
            ),
            Audience::Selected => (
                "story-selected",
                p.text("Выбранные люди", "Selected Users"),
                st::storyPrivacyIconSelected,
                st::historyPeer8UserpicBg,
                st::historyPeer8UserpicBg2,
                people(&card.story.people[2], ["изменить список", "edit list"], false),
            ),
        };
        let on = card.story.audience == own;
        let empty = match own {
            Audience::Close => self.session.mine.close.is_empty(),
            Audience::Selected => card.story.people[2].is_empty(),
            _ => false,
        };
        let (tall, side) = (st::storyRowHeight, st::storyRowIconSize);
        let mark = style.radio.diameter;
        let stop = |color: st::Color, place| gpui::linear_color_stop(super::original::color(color), place);
        div()
            .id(id)
            .relative()
            .flex_shrink_0()
            .h(px(tall))
            .cursor_pointer()
            .child(widgets::ripple(id, 0., style.ripple.color))
            .child(
                div()
                    .absolute()
                    .left(px(st::storyRowRadioLeft))
                    .top(px((tall - mark) / 2.))
                    .child(radio(on, color(style.radio.toggledFg), color(style.radio.untoggledFg))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(st::storyRowIconLeft))
                    .top(px((tall - side) / 2.))
                    .size(px(side))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::linear_gradient(180., stop(from, 0.), stop(to, 1.)))
                    .child(glyph(icon)),
            )
            .child(
                line(st::storyRowTitleStyle.font)
                    .absolute()
                    .left(px(st::storyRowTextLeft))
                    .right(px(st::storyRowTextRight))
                    .top(px(st::storyRowTitleTop))
                    .flex()
                    .text_color(color(style.titleFg))
                    .child(elided(title)),
            )
            .child(
                line(st::storyRowSubtitleStyle.font)
                    .absolute()
                    .left(px(st::storyRowTextLeft))
                    .right(px(st::storyRowTextRight))
                    .top(px(st::storyRowSubtitleTop))
                    .flex()
                    .items_center()
                    .text_color(color(style.subtitleLinkFg))
                    .child(div().min_w_0().overflow_hidden().child(text))
                    .child(arrow()),
            )
            .when(!last, |s| {
                s.child(
                    div()
                        .absolute()
                        .left(px(st::storyRowTextLeft))
                        .right_0()
                        .bottom_0()
                        .h(px(st::lineWidth))
                        .bg(color(style.dividerBg)),
                )
            })
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(story) = v.new_story() {
                    story.audience = own;
                }
                // The list opens by the second click or when nobody is in it.
                if on || empty {
                    v.choose_story_people(own, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The picture with things that are set in the editor of the original.
    fn story_head(&self, card: &StoryCard, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let story = &card.story;
        let caption = if story.caption.is_empty() { p.text("Добавить", "Add").to_owned() } else { story.caption.replace('\n', " ") };
        let field = |id: &'static str, name: &'static str, value: String| {
            div()
                .id(id)
                .relative()
                .flex()
                .flex_col()
                .py(px(6.))
                .px(px(8.))
                .rounded(px(st::boxRadius))
                .cursor_pointer()
                .hover(|s| s.bg(color(st::windowBgOver)))
                .child(line(st::normalFont).text_color(color(st::windowSubTextFg)).child(name))
                .child(line(st::normalFont).flex().text_color(color(st::windowActiveTextFg)).child(emoji::elided(&value)))
        };
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(12.))
            .px(px(st::boxRowPadding.left))
            .pb(px(8.))
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .w(px(90.))
                    .h(px(160.))
                    .child(gpui::img(card.preview.clone()).size_full().rounded(px(st::boxRadius)))
                    .when(story.video.is_none(), |s| s.child(
                        div().id("story-edit").absolute().inset_0().cursor_pointer().flex().items_end().justify_center()
                            .child(line(st::semiboldFont).w_full().text_center()
                                .bg(color(st::msgDateImgBg)).text_color(color(st::msgDateImgFg))
                                .child(p.text("Изменить", "Edit")))
                            .on_click(cx.listener(|v, _, _, cx| v.edit_story_photo(cx)))
                    ))
                    .children(story.video.map(|seconds| {
                        div()
                            .absolute()
                            .left(px(st::overviewVideoStatusMargin))
                            .bottom(px(st::overviewVideoStatusMargin))
                            .px(px(st::overviewVideoStatusPadding.x))
                            .rounded(px(st::overviewVideoStatusRadius))
                            .bg(color(st::msgDateImgBg))
                            .text_color(color(st::msgDateImgFg))
                            .child(line(st::normalFont).child(message::duration(seconds.round() as i64)))
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        field("story-caption", p.text("Подпись", "Caption"), caption)
                            .on_click(cx.listener(|v, _, _, cx| v.edit_story_caption(cx))),
                    )
                    .child(
                        field("story-time", p.text("Сколько показывать", "How long to show"), story_time(story.hours, p))
                            .on_click(cx.listener(|v, _, _, cx| v.choose_story_time(cx))),
                    )
                    .children(card.note.map(|note| {
                        div()
                            .px(px(8.))
                            .pt(px(6.))
                            .text_color(color(st::windowSubTextFg))
                            .child(p.text(note[0], note[1]))
                    })),
            )
    }

    pub(super) fn story_card(&self, card: &StoryCard, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let story = &card.story;
        if let Some(editor) = &card.editor {
            return self.photo_editor(editor, height, cx);
        }
        let style = st::sendStoryBox;
        let (padding, button) = (style.buttonPadding, style.button);
        let toggle = |id: &'static str, text: &'static str, on: bool, change: fn(&mut NewStory), cx: &mut Context<Self>| {
            plain(id, text, Right::Toggle(on)).on_click(cx.listener(move |v, _, _, cx| {
                if let Some(story) = v.new_story() {
                    change(story);
                }
                cx.notify();
            }))
        };
        let album = story.album.and_then(|id| self.session.mine.albums.iter().find(|(own, _)| *own == id));
        let album = album.map_or(p.text("Без альбома", "No album").to_owned(), |(_, name)| name.clone());
        let about = if p.english {
            format!("Keep this story on your profile even after it expires in {} hours. Privacy settings will apply.", story.hours)
        } else {
            format!("История останется в профиле и через {}, когда исчезнет из ленты. Видеть её будут те же люди.", hours_text(story.hours))
        };
        let audiences = [Audience::Everyone, Audience::Contacts, Audience::Close, Audience::Selected];
        box_card("story-card", st::boxWideWidth, height)
            .relative()
            .child(box_title(p.text("Новая история", "New Story")))
            .child(
                div().absolute().top_0().right_0().child(
                    icon_button("story-cancel", st::boxTitleClose).on_click(cx.listener(|v, _, _, cx| v.drop_story(cx))),
                ),
            )
            .child(
                div()
                    .id("story-content")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.story_head(card, cx))
                    .child(divider())
                    .child(skip())
                    .child(subsection(p.text("Кто увидит историю", "Who can view your story")))
                    .children(audiences.into_iter().enumerate().map(|(i, own)| self.audience_row(card, own, i == 3, cx)))
                    .child(skip())
                    .child(divider())
                    .child(skip())
                    .child(toggle("story-screens", p.text("Разрешить скриншоты", "Allow Screenshots"), story.screenshots, |story| {
                        story.screenshots = !story.screenshots;
                    }, cx))
                    .child(toggle("story-keep", p.text("Оставить в профиле", "Post to My Profile"), story.keep, |story| {
                        story.keep = !story.keep;
                    }, cx))
                    .when(story.keep && !self.session.mine.albums.is_empty(), |s| {
                        s.child(
                            plain("story-album", p.text("Альбом", "Album"), Right::Text(album.into()))
                                .on_click(cx.listener(|v, _, _, cx| v.choose_story_album(cx))),
                        )
                    })
                    .child(skip())
                    .child(divider_text(about)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .pl(px(padding.left))
                    .pr(px(padding.right))
                    .pt(px(padding.top))
                    .pb(px(padding.bottom))
                    .child(
                        div()
                            .id("story-post")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(button.height))
                            .rounded(px(button.radius))
                            .cursor_pointer()
                            .bg(color(button.textBg))
                            .hover(|s| s.bg(color(button.textBgOver)))
                            .text_color(color(button.textFg))
                            .child(widgets::ripple("story-post", button.radius, button.ripple.color))
                            .child(line(button.style.font).child(p.text("Опубликовать", "Post Story")))
                            .on_click(cx.listener(|v, _, _, cx| v.post_story(cx))),
                    ),
            )
            .into_any_element()
    }
}

/// After "in" in Russian, all of them are in the same form.
fn hours_text(hours: i64) -> String {
    top_bar::plural(hours, ["час", "часа", "часов"])
}

fn story_time(hours: i64, p: komaru_desktop::preferences::Preferences) -> String {
    if p.english { format!("{hours} hours") } else { hours_text(hours) }
}

pub(super) fn check() {
    assert!(is_video(std::path::Path::new("C:/a/b.MP4")) && !is_video(std::path::Path::new("b.jpeg")));
    assert_eq!([6, 12, 24, 48].map(hours_text), ["6 часов", "12 часов", "24 часа", "48 часов"]);
    assert_ne!(new_path("jpg"), new_path("jpg"));
}

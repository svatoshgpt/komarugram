use super::*;
use gpui::{Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, size};
use story::editor::{Edit, Scene};
use std::cell::Cell;
use std::rc::Rc;

type Place = story::editor::Point;

const COLORS: [st::Color; 7] = [
    st::mediaviewCaptionFg, st::historyPeer1UserpicBg, st::historyPeer2UserpicBg,
    st::historyPeer3UserpicBg, st::historyPeer4UserpicBg, st::historyPeer5UserpicBg, st::historyPeer6UserpicBg,
];

#[derive(Default, Clone, Copy, PartialEq)]
enum Tool {
    #[default]
    Pen,
    Crop,
    Text,
    Stickers,
    Emoji,
}

#[derive(Default)]
pub(super) struct Editor {
    scene: Scene,
    draft: Option<Arc<RenderImage>>,
    revision: u64,
    busy: bool,
    tool: Tool,
    color: usize,
    thickness: usize,
    path: Vec<Place>,
    stamp: Option<Arc<image::RgbaImage>>,
    text: String,
}

impl Drop for Editor {
    fn drop(&mut self) {
        if let Some(old) = self.draft.take() { widgets::bury(old); }
    }
}

fn pixels(image: &RenderImage) -> Option<image::RgbaImage> {
    let size = image.size(0);
    let mut bytes = image.as_bytes(0)?.to_vec();
    for pixel in bytes.chunks_exact_mut(4) { pixel.swap(0, 2); }
    image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)
}

impl Editor {
    fn width(&self) -> f32 {
        [0.012, 0.026, 0.052][self.thickness]
    }

    fn ink(&self) -> [u8; 4] {
        let mut ink = COLORS[self.color].rgba().to_be_bytes();
        ink[3] = 255;
        ink
    }

    fn finish_gesture(&mut self) -> Option<Edit> {
        let path = std::mem::take(&mut self.path);
        let at = *path.last()?;
        let amount = self.thickness as f32;
        Some(match self.tool {
            Tool::Crop => {
                let [x, y] = path[0];
                if (at[0] - x).abs() < 0.05 || (at[1] - y).abs() < 0.05 { return None; }
                Edit::Crop(path[0], at)
            }
            Tool::Pen => Edit::Pen(path, self.ink(), self.width()),
            Tool::Text if !self.text.is_empty() => Edit::Text(at, self.text.clone(), self.ink(), 0.09 + amount * 0.04),
            Tool::Text => return None,
            Tool::Stickers | Tool::Emoji => Edit::Stamp(at, self.stamp.clone()?, 0.22 + amount * 0.12),
        })
    }
}

impl LiveWindow {
    fn photo_card(&mut self) -> Option<&mut StoryCard> {
        match self.mine.card.as_mut()? {
            Card::Story(card) if card.story.video.is_none() => Some(card),
            _ => None,
        }
    }

    pub(super) fn story_editor(&mut self) -> Option<&mut Editor> {
        self.photo_card()?.editor.as_mut()
    }

    pub(super) fn edit_story_photo(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.photo_card() {
            card.editor = Some(Editor::default());
            if !self.session.stickers.loaded {
                self.session.load_stickers();
                self.flush_requests(cx);
            }
            cx.notify();
        }
    }

    #[cfg(debug_assertions)]
    pub(in crate::live_window) fn demo_editor(&mut self, cx: &mut Context<Self>) {
        let art = self.viewer.fixtures[0].clone();
        cx.spawn(async move |view, cx| {
            let path = new_path("jpg");
            let to = path.clone();
            let ready = cx.background_executor().spawn(async move { story::photo(&art, &to) }).await;
            let _ = view.update(cx, |v, cx| {
                let Some(ready) = ready else { return };
                v.show_story_card(path, false, ready, cx);
                v.edit_story_photo(cx);
                let Some(editor) = v.story_editor() else { return };
                editor.scene.push(Edit::Text([0.5, 0.15], "Привет!".into(), editor.ink(), 0.12));
                editor.color = 2;
                editor.scene.push(Edit::Pen(vec![[0.25, 0.79], [0.42, 0.82], [0.6, 0.82], [0.75, 0.79]], editor.ink(), 0.024));
                v.redraw_story(cx);
            });
        }).detach();
    }

    fn redraw_story(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.photo_card() else { return };
        let Some(editor) = &mut card.editor else { return };
        let base = card.preview.clone();
        let edits = editor.scene.edits.clone();
        editor.revision += 1;
        let revision = editor.revision;
        let path = card.story.path.clone();
        cx.notify();
        cx.spawn(async move |view, cx| {
            let draft = cx.background_executor().spawn(async move {
                story::editor::draft(pixels(&base)?, &edits)
            }).await;
            let _ = view.update(cx, |v, cx| {
                let Some(card) = v.photo_card().filter(|c| c.story.path == path) else { return };
                let Some(editor) = card.editor.as_mut().filter(|e| e.revision == revision) else { return };
                if let Some(frame) = draft {
                    if let Some(old) = editor.draft.replace(Arc::new(RenderImage::new([frame]))) {
                        widgets::bury(old);
                    }
                    cx.notify();
                }
            });
        }).detach();
    }

    fn save_story_edits(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.photo_card() else { return };
        let Some(editor) = card.editor.as_mut().filter(|e| !e.busy) else { return };
        if editor.scene.edits.is_empty() {
            card.editor = None;
            return cx.notify();
        }
        editor.busy = true;
        let edits = editor.scene.edits.clone();
        let from = PathBuf::from(&card.story.path);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let to = new_path("jpg");
            let (source, target) = (from.clone(), to.clone());
            let result = cx.background_executor().spawn(async move {
                story::editor::finish(&source, &edits, &target)
            }).await;
            let used = view.update(cx, |v, cx| {
                let Some(card) = v.photo_card().filter(|c| PathBuf::from(&c.story.path) == from) else { return false };
                let Some(editor) = card.editor.as_mut().filter(|e| e.busy) else { return false };
                let Some(ready) = result else {
                    editor.busy = false;
                    v.show_toast(v.preferences.text("Не удалось сохранить фото.", "Could not save photo."), cx);
                    return false;
                };
                card.story.path = to.to_string_lossy().into_owned();
                widgets::bury(std::mem::replace(&mut card.preview, Arc::new(RenderImage::new([ready.preview]))));
                card.editor = None;
                cx.notify();
                true
            }).unwrap_or(false);
            let _ = std::fs::remove_file(if used { from } else { to });
        }).detach();
    }

    fn story_text(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let Some(editor) = self.story_editor() else { return };
        let popup = Popup {
            title: p.text("Текст", "Text").into(),
            body: Body::Form {
                labels: vec![p.text("Текст на фото", "Text on photo").into()],
                values: vec![editor.text.clone()], active: 0, secret: false,
            },
            ok: Some((p.text("Готово", "Done").into(), Rc::new(|v, answer, _| {
                if let Some(editor) = v.story_editor() {
                    editor.text = answer.values[0].trim().chars().take(128).collect();
                    editor.tool = Tool::Text;
                }
                true
            }))),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    fn end_stroke(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.story_editor() else { return };
        if let Some(edit) = editor.finish_gesture() {
            editor.scene.push(edit);
            self.redraw_story(cx);
        } else {
            cx.notify();
        }
    }

    fn story_surface(&self, editor: &Editor, high: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(Card::Story(card)) = &self.mine.card else { return div().into_any_element() };
        let image = editor.draft.clone().unwrap_or_else(|| card.preview.clone());
        let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let store = area.clone();
        let local = move |p: Point<Pixels>| {
            let b = area.get();
            let part = |x: Pixels, w: Pixels| (f32::from(x) / f32::from(w).max(1.)).clamp(0., 1.);
            [part(p.x - b.left(), b.size.width), part(p.y - b.top(), b.size.height)]
        };
        let drag = local.clone();
        let path = editor.path.clone();
        let tool = editor.tool;
        let width = editor.width();
        let ink = color(COLORS[editor.color]);
        div().id("story-surface").relative().flex_shrink_0().h(px(high)).w(px(high * 9. / 16.))
            .overflow_hidden().cursor_crosshair().child(gpui::img(image).size_full())
            .child(canvas(move |bounds, _, _| store.set(bounds), move |bounds, _, window, _| {
                let at = |[x, y]: Place| bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
                let Some(&first) = path.first() else { return };
                if tool == Tool::Crop {
                    let a = at(first);
                    let b = at(*path.last().unwrap());
                    let min = point(a.x.min(b.x), a.y.min(b.y));
                    let max = point(a.x.max(b.x), a.y.max(b.y));
                    let rect = Bounds::new(min, size(max.x - min.x, max.y - min.y));
                    let fg = color(st::photoCropPointFg);
                    for i in 0..=3 {
                        let t = i as f32 / 3.;
                        for (origin, side) in [
                            (point(min.x + rect.size.width * t, min.y), size(px(st::lineWidth), rect.size.height)),
                            (point(min.x, min.y + rect.size.height * t), size(rect.size.width, px(st::lineWidth))),
                        ] {
                            window.paint_quad(gpui::fill(Bounds::new(origin, side), fg));
                        }
                    }
                } else if tool == Tool::Pen {
                    let stroke = bounds.size.width * width;
                    let mut line = gpui::PathBuilder::stroke(stroke);
                    line.move_to(at(first));
                    for &p in path.iter().skip(1) { line.line_to(at(p)); }
                    if let Ok(path) = line.build() { window.paint_path(path, ink); }
                }
            }).absolute().inset_0())
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                if let Some(editor) = v.story_editor() {
                    editor.path = vec![local(e.position)];
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                if e.dragging() && let Some(editor) = v.story_editor() && !editor.path.is_empty() {
                    editor.path.push(drag(e.position));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, cx| v.end_stroke(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, cx| v.end_stroke(cx)))
            .into_any_element()
    }

    fn story_tools(&self, editor: &Editor, cx: &mut Context<Self>) -> Div {
        let gap = st::photoEditorColorPaletteGap;
        let side = st::photoEditorColorPaletteItemSize;
        let row = div().flex().gap(px(gap)).items_center().justify_center().h(px(st::photoEditorButtonBarHeight));
        let content = match editor.tool {
            Tool::Stickers => {
                let stickers = &self.session.stickers;
                let list = stickers.recent.iter().chain(&stickers.favorite)
                    .chain(stickers.sets.iter().flat_map(|s| s.stickers.iter())).take(48);
                if list.clone().next().is_none() {
                    return row.child(self.preferences.text("Нет недавних стикеров", "No recent stickers"));
                }
                div().id("story-stamps").flex().min_w_0().overflow_x_scroll().children(list.enumerate().map(|(i, m)| {
                    let sticker = m.clone();
                    div().id(("story-sticker", i)).size(px(st::photoEditorTextButtonSize.width)).flex_shrink_0().cursor_pointer()
                        .child(self.viewer.sticker(m, komaru_desktop::playback::Repeat::Once, self.preferences))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let stamp = v.viewer.shown(&sticker).and_then(|image| pixels(&image));
                            if let Some(editor) = v.story_editor() {
                                editor.stamp = stamp.map(Arc::new);
                                cx.notify();
                            }
                        }))
                })).into_any_element()
            }
            Tool::Emoji => {
                div().id("story-emoji").flex().min_w_0().overflow_x_scroll()
                    .children(["❤️","🔥","🥰","👍","😊","🎉","⭐","🌙","🐱","🌈","✨","🤩","🌸","🍀","💎","🧸"]
                        .into_iter().enumerate().map(|(i, text)| {
                            div().id(("stamp-emoji", i)).size(px(st::photoEditorTextButtonSize.width)).cursor_pointer()
                                .flex_shrink_0().flex().items_center().justify_center().child(emoji::view(text, st::photoEditorColorButtonSize))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    let stamp = emoji::number(text).and_then(emoji::picture).and_then(|image| pixels(&image));
                                    if let Some(editor) = v.story_editor() {
                                        editor.stamp = stamp.map(Arc::new);
                                        cx.notify();
                                    }
                                }))
                        })).into_any_element()
            }
            Tool::Crop => line(st::normalFont)
                .child(self.preferences.text("Выделите область на фото", "Drag to crop the photo")).into_any_element(),
            _ => div().flex().gap(px(gap)).children(COLORS.iter().enumerate().map(|(i, &fg)| {
                let border = st::photoEditorColorPaletteSelectionWidth;
                div().id(("story-color", i)).size(px(side + border * 2.)).rounded_full().flex().items_center().justify_center()
                    .cursor_pointer().when(i == editor.color, |s| s.bg(color(st::photoEditorColorButtonBorderFg)))
                    .child(div().size(px(side)).rounded_full().bg(color(fg)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(editor) = v.story_editor() { editor.color = i; }
                        cx.notify();
                    }))
            })).into_any_element(),
        };
        row.child(content).when(editor.tool != Tool::Crop, |s| s.children((0..3).map(|i| {
            let diameter = st::photoEditorBrushSizeControlExpandedBottomWidth * (i + 1) as f32;
            div().id(("story-width", i)).size(px(st::photoEditorColorButtonSize)).rounded_full().cursor_pointer()
                .flex_shrink_0().flex().items_center().justify_center()
                .when(i == editor.thickness, |s| s.bg(color(st::mediaPlayerActiveFg)))
                .child(div().size(px(diameter)).rounded_full().bg(color(st::mediaviewCaptionFg)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(editor) = v.story_editor() { editor.thickness = i; }
                    cx.notify();
                }))
        })))
    }

    pub(super) fn photo_editor(&self, editor: &Editor, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let skip = st::photoEditorControlsBottomSkip;
        let bar = st::photoEditorButtonBarHeight;
        let high = (height - st::infoLayerTopMinimal * 2. - st::photoEditorControlsHeight - bar)
            .clamp(bar, st::photoEditorButtonBarWidth * 16. / 9.);
        let undo = |redo: bool, cx: &mut Context<Self>| {
            let (id, button, enabled) = if redo {
                ("story-redo", st::photoEditorRedoButton, !editor.scene.redo.is_empty())
            } else {
                ("story-undo", st::photoEditorUndoButton, !editor.scene.edits.is_empty())
            };
            icon_button(id, button).when(!enabled, |s| s.opacity(st::photoEditorButtonDisabledOpacity as f32))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if enabled && let Some(editor) = v.story_editor() {
                        editor.scene.undo(redo);
                        v.redraw_story(cx);
                    }
                }))
        };
        let tool = |id, kind, button, cx: &mut Context<Self>| {
            icon_button(id, button).when(editor.tool == kind, |s| s.rounded_full().bg(color(st::mediaPlayerActiveFg)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(editor) = v.story_editor() {
                        editor.tool = kind;
                        editor.stamp = None;
                        cx.notify();
                    }
                }))
        };
        let hint = match editor.tool {
            Tool::Stickers | Tool::Emoji if editor.stamp.is_none() => p.text("Выберите изображение", "Choose an image"),
            Tool::Stickers | Tool::Emoji | Tool::Text => p.text("Нажмите на фото", "Click the photo"),
            _ => p.text("Редактор", "Edit photo"),
        };
        let action = |id: &'static str, text: &'static str| {
            div().id(id).cursor_pointer().h(px(bar)).px(px(skip)).flex().items_center()
                .child(line(st::semiboldFont).child(text))
        };
        div().flex().flex_col().items_center().relative().rounded(px(st::boxRadius))
            .w(px(st::photoEditorButtonBarWidth + skip * 2.)).pb(px(skip)).bg(color(st::mediaviewBg))
            .text_color(color(st::mediaviewCaptionFg))
            .child(div().flex().w_full().items_center().justify_between()
                .child(action("cancel-photo", p.text("Отмена", "Cancel")).on_click(cx.listener(|v, _, _, cx| {
                    if let Some(card) = v.photo_card() { card.editor = None; }
                    cx.notify();
                })))
                .child(line(st::normalFont).child(hint))
                .child(action("apply-photo", p.text("Готово", "Done")).on_click(cx.listener(|v, _, _, cx| v.save_story_edits(cx)))))
            .child(self.story_surface(editor, high, cx))
            .child(div().w(px(st::photoEditorButtonBarWidth)).child(self.story_tools(editor, cx)))
            .child(div().flex().items_center().justify_center()
                .child(tool("crop-photo", Tool::Crop, st::photoEditorCropRatioButton, cx))
                .child(icon_button("rotate-photo", st::photoEditorRotateButton).on_click(cx.listener(|v, _, _, cx| {
                    if let Some(editor) = v.story_editor() {
                        editor.scene.push(Edit::Rotate);
                        v.redraw_story(cx);
                    }
                })))
                .child(tool("paint-photo", Tool::Pen, st::photoEditorPaintModeButton, cx))
                .child(div().id("text-photo").size(px(bar)).cursor_pointer().flex().items_center().justify_center()
                    .child(line(st::semiboldFont).child("Aa")).on_click(cx.listener(|v, _, _, cx| v.story_text(cx))))
                .child(tool("stickers-photo", Tool::Stickers, st::photoEditorStickersButton, cx))
                .child(tool("emoji-photo", Tool::Emoji, st::photoEditorTextEmojiButton, cx))
                .child(undo(false, cx)).child(undo(true, cx)))
            .when(editor.busy, |s| s.child(div().absolute().inset_0().occlude().bg(color(st::layerBg))
                .flex().items_center().justify_center().child(p.text("Сохранение…", "Saving…"))))
            .into_any_element()
    }
}

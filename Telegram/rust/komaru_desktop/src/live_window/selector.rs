//! Emoji, stickers and GIFs, by `chat_helpers/tabbed_selector.cpp`.

use super::original::*;
use super::*;
use gpui::{AnyElement, WeakEntity};
use komaru_desktop::telegram::Media;
use komaru_style as st;

/// `emojiSize` of the panel.
const EMOJI_SIDE: f32 = st::emojiSize * 4. / 3.;
const PER_ROW: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Emoji,
    Stickers,
    Gifs,
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Title(String),
    /// Places in the list of emoji, the last one is not included.
    Emoji(usize, Vec<usize>),
    /// The recent ones are -1, the favorite ones are -2.
    Stickers(i64, Vec<usize>),
    /// Numbers and widths.
    Gifs(Vec<(usize, f32)>),
}

#[derive(Default)]
pub(super) struct Selector {
    /// Over the messages.
    pub popup: bool,
    /// In the third column.
    pub column: bool,
    pub tab: Tab,
    lines: Vec<Line>,
    sections: Vec<(usize, Section)>,
    field: Option<gpui::Entity<input::ShortField>>,
    query: String,
    category: Option<usize>,
    grid: Grid,
    footer: gpui::ScrollHandle,
    top: usize,
    width: f32,
    pub(super) list: Option<ListState>,
    built: Option<(Tab, u32, u64, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Category(usize),
    Set(i64),
}

#[derive(Default)]
struct Grid {
    columns: usize,
    left: f32,
    width: f32,
    height: f32,
}

fn grid(width: f32, stickers: bool) -> Grid {
    let pan = st::defaultEmojiPan;
    let inner = width - st::emojiPanRadius - pan.scroll.width;
    let full = pan.margin.left + inner;
    let available = if stickers {
        full - st::stickerPanPadding
    } else {
        full + pan.margin.right - pan.padding.left - pan.padding.right
    };
    let minimum = if stickers { st::stickerPanWidthMin } else { pan.desiredSize };
    let columns = (available / minimum).max(1.) as usize;
    let cell = (available / columns as f32).floor();
    let used = columns as f32 * cell;
    let left = if stickers {
        let rest = full + pan.scroll.width - used;
        rest - (rest / 2.).floor().max(pan.scroll.width)
    } else {
        pan.padding.left + ((available - used) / 2.).floor()
    };
    Grid {
        columns,
        width: cell,
        height: cell - if stickers { 0. } else { 2. * pan.verticalSizeSub },
        left: left + st::emojiPanRadius - pan.margin.left,
    }
}

fn category_icon(index: usize, active: bool) -> st::Icon {
    let icons = st::defaultComposeIcons;
    let (normal, selected) = [
        (icons.recent, icons.recentActive),
        (icons.people, icons.peopleActive),
        (icons.nature, icons.natureActive),
        (icons.food, icons.foodActive),
        (icons.activity, icons.activityActive),
        (icons.travel, icons.travelActive),
        (icons.objects, icons.objectsActive),
        (icons.symbols, icons.symbolsActive),
    ][index.min(7)];
    if active { selected } else { normal }
}

fn matches_emoji(emoji: &str, query: &str, keywords: &[String]) -> bool {
    emoji.contains(query)
        || keywords.iter().any(|e| e == emoji)
        || (query.is_ascii() && emoji::keyword(emoji, query))
        || [
            ("кот кошка cat kitten", "🐱🐈😸😹😺😻😼😽😾😿🙀"),
            ("собака пёс dog puppy", "🐕🐶🐩"),
            ("любовь сердце love heart", "❤💕😍🥰💓💖💗💘💙💚💛💜🖤"),
            ("улыбка смех smile laugh", "😀😃😄😁😆😅😂🤣🙂😊"),
            ("огонь fire", "🔥"),
            ("палец класс thumb like", "👍"),
            ("грусть плач sad cry", "😢😭😞"),
        ]
        .iter()
        .any(|(words, icons)| !emoji.is_empty() && words.contains(query) && icons.contains(emoji.trim_end_matches('️')))
}

impl Selector {
    pub(super) fn open(&self) -> bool {
        self.popup || self.column
    }
}

/// Emoji by categories, without colors of skin.
static EMOJI: std::sync::LazyLock<Vec<Vec<&'static str>>> = std::sync::LazyLock::new(|| {
    let list = emoji::SOURCE.split("====").next().unwrap_or("");
    let mut result: Vec<Vec<&str>> = vec![vec![]];
    for line in list.lines() {
        let found = line
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|emoji| !emoji.is_empty() && !emoji.chars().any(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)));
        let last = result.len() - 1;
        if line.trim().is_empty() {
            if !result[last].is_empty() {
                result.push(vec![]);
            }
        } else {
            result[last].extend(found);
        }
    }
    result.retain(|category| !category.is_empty());
    result
});

const CATEGORIES: [[&str; 2]; 8] = [
    ["Эмоции и люди", "Emotions and people"],
    ["Животные и природа", "Animals and nature"],
    ["Еда и напитки", "Food and drinks"],
    ["Спорт и активность", "Sports and activities"],
    ["Путешествия и транспорт", "Travel and places"],
    ["Предметы", "Objects"],
    ["Символы", "Symbols"],
    ["Флаги", "Flags"],
];

/// Widths of pictures in rows that take all the place, by
/// `layout/layout_mosaic.cpp`.
fn mosaic(widths: &[f32], big: f32, full: f32, skip: f32, min: f32) -> Vec<Vec<(usize, f32)>> {
    let mut result = Vec::new();
    let mut row: Vec<usize> = Vec::new();
    let mut sum = 0.;
    let layout = |row: &[usize], sum: f32| {
        let mut order: Vec<usize> = (0..row.len()).collect();
        order.sort_by(|&a, &b| widths[row[a]].total_cmp(&widths[row[b]]));
        let (mut desired, mut available) = (sum, full);
        let mut shown = vec![0.; row.len()];
        for index in order {
            let own = widths[row[index]];
            let width = if desired > 0. { own * available / desired } else { own };
            shown[index] = width.floor().max(min);
            if desired > 0. {
                available -= shown[index];
                desired -= own;
                if index > 0 {
                    available -= skip;
                    desired -= skip;
                }
            }
        }
        row.iter().copied().zip(shown).collect::<Vec<_>>()
    };
    for (i, width) in widths.iter().enumerate() {
        if !row.is_empty() && (row.len() >= PER_ROW || sum >= big) {
            result.push(layout(&row, sum));
            row.clear();
            sum = 0.;
        }
        sum += width + if row.is_empty() { 0. } else { skip };
        row.push(i);
    }
    if !row.is_empty() {
        // The last one is not stretched when it is not full.
        let whole = row.len() >= PER_ROW || sum >= big;
        result.push(layout(&row, if whole { sum } else { 0. }));
    }
    result
}

fn media_width(media: &Media) -> f32 {
    if media.width <= 0 || media.height <= 0 {
        return st::inlineMediaHeight;
    }
    (media.width as f32 * st::inlineMediaHeight / media.height as f32)
        .clamp(st::inlineResultsMinWidth, 2. * st::emojiPanWidth)
}

impl LiveWindow {
    pub(super) fn toggle_selector(&mut self, cx: &mut Context<Self>) {
        let open = !self.selector.open();
        self.selector.popup = open && !self.side_profile;
        self.selector.column = open && self.side_profile;
        if self.selector.column && self.profile_open {
            self.profile_open = false;
            self.session.profile(false);
        }
        self.load_selector(cx);
    }

    pub(super) fn close_selector(&mut self, cx: &mut Context<Self>) {
        self.selector.popup = false;
        self.selector.column = false;
        self.load_selector(cx);
    }

    /// The button of the third column.
    pub(super) fn toggle_column(&mut self, cx: &mut Context<Self>) {
        if self.selector.column {
            self.close_selector(cx);
        } else {
            self.toggle_profile(cx);
        }
    }

    pub(super) fn preview_packs(&mut self) {
        use serde_json::json;
        let custom = self.selector.tab == Tab::Emoji;
        let part = if custom { "custom" } else { "sets" };
        let sets: Vec<_> = (1..=3).map(|i| json!({"id":i,"title":format!("Коты {i}"),"size":36})).collect();
        self.session.apply(&json!({"@type":"stickerSets","@extra":{"kind":"stickers","part":part},"sets":sets}));
        for i in 1..=3 {
            let stickers: Vec<_> = (0..36)
                .map(|j| {
                    json!({"@type":"sticker","width":512,"height":512,
                "emoji":"🐱","format":layout_check::sticker_format(),"sticker":{"id":3000 + j,"size":1000},
                "full_type":{"custom_emoji_id":(i * 100 + j).to_string()}})
                })
                .collect();
            self.session.apply(&json!({"@type":"stickerSet","@extra":{"kind":"stickers","part":"set","set":i},
                "stickers":stickers}));
        }
    }

    fn load_selector(&mut self, cx: &mut Context<Self>) {
        let open = self.selector.open();
        let gifs = open && self.selector.tab == Tab::Gifs;
        if gifs != self.session.attachments.open {
            self.session.gifs(gifs);
        }
        if open && self.selector.tab == Tab::Emoji {
            self.session.ask_custom_ids(self.lists.emoji_ids.iter().copied().collect());
        }
        if open && self.selector.tab != Tab::Gifs && !self.session.stickers.loaded {
            self.session.load_stickers();
        }
        self.reset_selector_search();
        self.refresh(cx);
    }

    pub(super) fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.selector.tab = tab;
        self.load_selector(cx);
    }

    fn reset_selector_search(&mut self) {
        self.selector.built = None;
        self.selector.field = None;
        self.selector.category = None;
        self.selector.query.clear();
        self.selector.top = 0;
        self.selector.footer = Default::default();
        self.session.search_stickers("");
    }

    fn start_selector_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_selector_search();
        let hint = self.preferences.text("Поиск", "Search");
        let field = cx.new(|cx| input::ShortField::new(hint, Some(self.focus.clone()), cx));
        field.read(cx).focus(window);
        cx.subscribe(&field, |v, _, event, cx| {
            match event {
                input::FieldEvent::Escape => v.reset_selector_search(),
                input::FieldEvent::Changed(query) | input::FieldEvent::Submit(query) => {
                    let query = query.trim().to_lowercase();
                    if query == v.selector.query {
                        return;
                    }
                    v.selector.footer = Default::default();
                    v.selector.query = query.clone();
                    v.selector.built = None;
                    v.selector.top = 0;
                    cx.spawn(async move |view, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(st::defaultEmojiPan.searchSwapDuration as u64))
                            .await;
                        let _ = view.update(cx, |v, cx| {
                            if v.selector.query == query {
                                v.session.search_stickers(&query);
                                v.flush_requests(cx);
                            }
                        });
                    })
                    .detach();
                }
            }
            cx.notify();
        })
        .detach();
        self.selector.field = Some(field);
        cx.notify();
    }

    /// Lines for the current width.
    pub(super) fn build_selector(&mut self, width: f32) {
        if !self.selector.open() {
            self.selector.list = None;
            self.selector.built = None;
            return;
        }
        let tab = self.selector.tab;
        let gifs = &self.session.attachments.gifs;
        let count = match tab {
            Tab::Emoji => self.lists.emoji.len(),
            Tab::Stickers => 0,
            Tab::Gifs => gifs.len(),
        };
        let key = (tab, width.to_bits(), self.session.stickers.revision, count);
        if self.selector.built == Some(key) {
            return;
        }
        let same_tab = self.selector.built.is_some_and(|built| built.0 == tab && built.1 == key.1);
        self.selector.built = Some(key);
        let mut lines = Vec::new();
        let p = self.preferences;
        let grid = grid(width, tab == Tab::Stickers);
        let mut sections = Vec::new();
        let known = &self.session.stickers;
        let query = self.selector.query.as_str();
        let category = self.selector.category;
        let searching = !query.is_empty() || category.is_some();
        let matches = |emoji: &str| {
            category.is_none_or(|i| EMOJI[i].contains(&emoji)) && matches_emoji(emoji, query, known.keywords_for(query))
        };
        let mut add = |section: Section, title: &str, indices: Vec<usize>| {
            if indices.is_empty() {
                return;
            }
            sections.push((lines.len(), section));
            if !title.is_empty() {
                lines.push(Line::Title(title.to_owned()));
            }
            for row in indices.chunks(grid.columns) {
                lines.push(match section {
                    Section::Category(i) => Line::Emoji(i, row.to_vec()),
                    Section::Set(id) => Line::Stickers(id, row.to_vec()),
                });
            }
        };
        match tab {
            Tab::Emoji | Tab::Stickers => {
                let sets = if tab == Tab::Emoji {
                    if !searching {
                        add(Section::Category(0), "", (0..self.lists.emoji.len()).collect());
                    }
                    for (i, (list, names)) in EMOJI.iter().zip(CATEGORIES).enumerate() {
                        if category.is_some_and(|c| c != i) {
                            continue;
                        }
                        let all = names.iter().any(|n| n.to_lowercase().contains(query));
                        let indices = (0..list.len()).filter(|&j| all || matches(list[j])).collect();
                        add(Section::Category(i + 1), p.text(names[0], names[1]), indices);
                    }
                    &known.custom
                } else {
                    if !query.is_empty() && known.current_query() == query {
                        add(Section::Set(-3), "", (0..known.matches.len()).collect());
                    }
                    for (id, list) in [(-2, &known.favorite), (-1, &known.recent)] {
                        let title = if id == -1 && !known.favorite.is_empty() {
                            p.text("Недавние", "Recent")
                        } else {
                            ""
                        };
                        add(Section::Set(id), title, (0..list.len()).filter(|&j| matches(&list[j].title)).collect());
                    }
                    &known.sets
                };
                for set in sets {
                    let all = category.is_none() && set.title.to_lowercase().contains(query);
                    let indices = (0..set.len())
                        .filter(|&j| all || set.stickers.get(j).is_some_and(|s| matches(&s.title)))
                        .collect();
                    add(Section::Set(set.id), &set.title, indices);
                }
            }
            Tab::Gifs => {
                let widths: Vec<f32> = gifs.iter().map(media_width).collect();
                let full = width - st::emojiScroll.width - st::gifsPadding.left - st::gifsPadding.right;
                let big = st::emojiPanWidth - st::inlineResultsLeft;
                lines.extend(
                    mosaic(&widths, big, full, st::inlineResultsSkip, st::inlineResultsMinWidth)
                        .into_iter()
                        .map(Line::Gifs),
                );
            }
        }
        self.selector.grid = grid;
        self.selector.width = width;
        let count = lines.len();
        let mut selected = 0;
        match &self.selector.list {
            Some(list) if same_tab => {
                let mut top = list.logical_scroll_top();
                if top.item_ix > 0
                    && let Some(&(old, section)) = self.selector.sections.iter().rev().find(|(i, _)| *i <= top.item_ix)
                    && let Some((new, _)) = sections.iter().find(|(_, id)| *id == section)
                {
                    top.item_ix = new + (top.item_ix - old);
                }
                list.reset(count);
                if top.item_ix < count {
                    selected = sections.partition_point(|(start, _)| *start <= top.item_ix).saturating_sub(1);
                    list.scroll_to(top);
                }
            }
            _ => self.selector.list = Some(ListState::new(count, ListAlignment::Top, px(self.selector.grid.height))),
        }
        if selected != self.selector.top {
            self.selector.footer.scroll_to_item(selected);
        }
        self.selector.top = selected;
        self.selector.sections = sections;
        self.selector.lines = lines;
    }

    fn insert_emoji(&mut self, emoji: String, id: i64, cx: &mut Context<Self>) {
        if !self.message_field() || !self.editable() || self.editor.composing() {
            return;
        }
        if id == 0 {
            self.editor.replace(None, &emoji, false);
        } else {
            self.editor.insert_custom(&emoji, id);
        }
        self.draft_changed(cx);
        self.lists.remember_emoji(emoji, id);
        self.save_lists(cx);
    }

    fn selector_line(&self, index: usize, view: &WeakEntity<Self>) -> AnyElement {
        let Some(line_of) = self.selector.lines.get(index) else {
            return div().into_any_element();
        };
        let grid = &self.selector.grid;
        match line_of {
            Line::Title(title) => {
                let style = st::defaultEmojiPan;
                line(st::emojiPanHeaderFont)
                    .flex()
                    .h(px(style.header))
                    .pl(px(style.headerLeft))
                    .pr(px(style.headerLeft))
                    .pt(px(style.headerTop))
                    .text_color(color(style.headerFg))
                    .child(elided(title.clone()))
                    .into_any_element()
            }
            Line::Emoji(category, range) => {
                let area = st::emojiPanArea;
                let at = |i: usize| match category.checked_sub(1) {
                    None => self.lists.emoji.get(i).cloned(),
                    Some(category) => EMOJI.get(category).and_then(|list| list.get(i)).map(|e| (*e).to_owned()),
                };
                div()
                    .flex()
                    .pl(px(grid.left))
                    .h(px(grid.height))
                    .children(range.iter().copied().filter_map(|i| Some((i, at(i)?))).map(|(i, emoji)| {
                        let view = view.clone();
                        let id =
                            if *category == 0 { self.lists.emoji_ids.get(i).copied().unwrap_or_default() } else { 0 };
                        div()
                            .id(("emoji", (category * 10_000 + i) as u64))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .w(px(grid.width))
                            .h(px(grid.height))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(area.width))
                                    .h(px(area.height))
                                    .rounded(px(st::emojiPanRadius))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(color(st::emojiPanHover)))
                                    .child(if id == 0 {
                                        emoji::view(&emoji, EMOJI_SIDE)
                                    } else {
                                        emoji::custom(id, &emoji, EMOJI_SIDE)
                                    }),
                            )
                            .on_click(move |_, window, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    v.focus.focus(window);
                                    v.insert_emoji(emoji.clone(), id, cx);
                                });
                            })
                    }))
                    .into_any_element()
            }
            Line::Stickers(set, range) => {
                let known = &self.session.stickers;
                let custom = self.selector.tab == Tab::Emoji;
                let sets = if custom { &known.custom } else { &known.sets };
                let pack = sets.iter().find(|pack| pack.id == *set);
                let list: &[Media] = match set {
                    -3 => &known.matches,
                    -2 => &known.favorite,
                    -1 => &known.recent,
                    _ => pack.map_or(&[], |set| &set.stickers),
                };
                let size = grid.width;
                let wanted = list.is_empty();
                let id = *set;
                let load = view.clone();
                div()
                    .relative()
                    .flex()
                    .h(px(grid.height))
                    .pl(px(grid.left))
                    .when(wanted, |s| {
                        // It is asked for when it is on the screen.
                        s.child(
                            gpui::canvas(
                                |_, _, _| (),
                                move |_, _, _, cx| {
                                    let load = load.clone();
                                    cx.defer(move |cx| {
                                        let _ = load.update(cx, |v, cx| {
                                            v.session.load_sticker_set(id);
                                            v.flush_requests(cx);
                                        });
                                    });
                                },
                            )
                            .absolute()
                            .size_full(),
                        )
                    })
                    .children(range.iter().copied().filter_map(|i| Some((i, list.get(i)?.clone()))).enumerate().map(
                        |(column, (i, sticker))| {
                            let view = view.clone();
                            let shown = (sticker.width.max(1) as f32, sticker.height.max(1) as f32);
                            let side = if custom { EMOJI_SIDE } else { size - 2. * st::roundRadiusSmall };
                            let scale = side / shown.0.max(shown.1);
                            let custom_id = pack.and_then(|set| set.custom_ids.get(i)).copied().unwrap_or_default();
                            let picture = if custom {
                                self.viewer.picture(sticker.thumb.unwrap_or(-sticker.id), sticker.mini.clone(), [0.; 4], false)
                            } else {
                                self.viewer.sticker(&sticker, komaru_desktop::playback::Repeat::Forever, self.preferences)
                            };
                            div()
                                .id(("sticker", (index * grid.columns + column) as u64))
                                .flex()
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .w(px(size))
                                .h(px(grid.height))
                                .rounded(px(st::emojiPanRadius))
                                .cursor_pointer()
                                .hover(|s| s.bg(color(st::emojiPanHover)))
                                .child(div().w(px(shown.0 * scale)).h(px(shown.1 * scale)).child(picture))
                                .on_click(move |_, window, cx| {
                                    let _ = view.update(cx, |v, cx| {
                                        v.focus.focus(window);
                                        if custom {
                                            if custom_id != 0 {
                                                v.insert_emoji(sticker.title.clone(), custom_id, cx);
                                            }
                                            return;
                                        }
                                        v.session.send_sticker(&sticker);
                                        v.selector.popup = false;
                                        v.load_selector(cx);
                                    });
                                })
                        },
                    ))
                    .into_any_element()
            }
            Line::Gifs(row) => div()
                .flex()
                .h(px(st::inlineMediaHeight
                    + st::inlineResultsSkip
                    + if index == 0 { st::gifsPadding.top } else { 0. }))
                .when(index == 0, |s| s.pt(px(st::gifsPadding.top)))
                .pl(px(st::gifsPadding.left))
                .gap(px(st::inlineResultsSkip))
                .children(row.iter().filter_map(|&(i, width)| {
                    let gif = self.session.attachments.gifs.get(i)?;
                    let (view, id) = (view.clone(), gif.id);
                    let picture = self.viewer.picture(gif.thumb.unwrap_or(-gif.id), gif.mini.clone(), [0.; 4], true);
                    Some(
                        div()
                            .id(("gif", i as u64))
                            .flex_shrink_0()
                            .w(px(width))
                            .h(px(st::inlineMediaHeight))
                            .overflow_hidden()
                            .cursor_pointer()
                            .relative()
                            .child(picture)
                            .children(self.viewer.looped(gif, [0.; 4], self.preferences))
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |v, cx| {
                                    v.session.send_gif(id);
                                    v.selector.popup = false;
                                    v.load_selector(cx);
                                });
                            }),
                    )
                }))
                .into_any_element(),
        }
    }

    /// All the tabs, for the column or for the box over the field.
    pub(super) fn selector_panel(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let tabs = st::emojiTabs;
        let names = [
            (Tab::Emoji, p.text("Эмодзи", "Emoji")),
            (Tab::Stickers, p.text("Стикеры", "Stickers")),
            (Tab::Gifs, "GIF"),
        ];
        let header = div()
            .flex()
            .flex_shrink_0()
            .h(px(tabs.height))
            .border_b(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .children(names.into_iter().enumerate().map(|(i, (tab, name))| {
                let on = tab == self.selector.tab;
                div()
                    .id(("tab", i))
                    .relative()
                    .flex()
                    .flex_1()
                    .justify_center()
                    .cursor_pointer()
                    .child(
                        line(tabs.labelStyle.font)
                            .relative()
                            .h_full()
                            .pt(px(tabs.labelTop))
                            .text_color(color(if on { tabs.labelFgActive } else { tabs.labelFg }))
                            .child(name)
                            .when(on, |s| {
                                s.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .right_0()
                                        .top(px(tabs.barTop))
                                        .h(px(tabs.height - tabs.barTop))
                                        .rounded_t(px(tabs.barRadius))
                                        .bg(color(tabs.barFgActive)),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.focus.focus(window);
                        v.show_tab(tab, cx);
                    }))
            }));
        let a = &self.session.attachments;
        let note = match self.selector.tab {
            _ if self.selector.lines.is_empty()
                && (!self.selector.query.is_empty() || self.selector.category.is_some()) =>
            {
                Some(p.text("Ничего не найдено", "No results"))
            }
            _ if !self.selector.lines.is_empty() => None,
            Tab::Gifs if a.failed => Some(p.text("Не удалось загрузить GIF", "Could not load GIFs")),
            Tab::Gifs if !a.loading => Some(p.text("Нет сохранённых GIF", "No saved GIFs")),
            _ => Some(p.text("Загрузка…", "Loading…")),
        };
        let panel = div().size_full().flex().flex_col().bg(color(st::emojiPanBg)).child(header);
        let panel = panel.when(self.selector.tab != Tab::Gifs, |s| s.child(self.selector_search(cx)));
        if let Some(note) = note {
            return panel.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(color(st::windowSubTextFg))
                    .child(note),
            );
        }
        let Some(state) = &self.selector.list else {
            return panel;
        };
        let view = cx.weak_entity();
        let scroll = view.clone();
        state.set_scroll_handler(move |event, _, cx| {
            let at = event.visible_range.start;
            let scroll = scroll.clone();
            cx.defer(move |cx| {
                let _ = scroll.update(cx, |v, cx| {
                    let s = &mut v.selector;
                    let top = s.sections.partition_point(|(start, _)| *start <= at).saturating_sub(1);
                    if top != s.top {
                        s.top = top;
                        s.footer.scroll_to_item(top);
                        cx.notify();
                    }
                });
            });
        });
        panel
            .child(
                list(state.clone(), move |index, _, cx| {
                    let line = view.read_with(cx, |v, _| v.selector_line(index, &view));
                    line.unwrap_or_else(|_| div().into_any_element())
                })
                .flex_1()
                .min_h_0(),
            )
            .when(self.selector.tab != Tab::Gifs, |s| s.child(self.emoji_footer(cx)))
    }

    fn selector_search(&self, cx: &mut Context<Self>) -> Div {
        let pan = st::defaultEmojiPan;
        let search = pan.search;
        let field = &self.selector.field;
        let back = field.is_some() || self.selector.category.is_some();
        let button = if back { search.back } else { search.search };
        let row = div()
            .flex()
            .items_center()
            .h(px(search.height))
            .bg(color(search.bg))
            .rounded(px(search.height / 2.))
            .overflow_hidden()
            .child(icon_button("selector-search", button).on_click(cx.listener(move |v, _, window, cx| {
                if back {
                    v.reset_selector_search();
                    v.focus.focus(window);
                    cx.notify();
                } else {
                    v.start_selector_search(window, cx);
                }
            })));
        let row = if let Some(field) = field {
            row.child(div().flex_1().min_w_0().mr(px(pan.headerLeft)).child(field.clone()))
        } else {
            row.child(
                line(st::normalFont)
                    .id("search-hint")
                    .cursor_text()
                    .text_color(color(st::placeholderFg))
                    .child(self.preferences.text("Поиск", "Search"))
                    .on_click(cx.listener(|v, _, window, cx| v.start_selector_search(window, cx))),
            )
            .child(
                div()
                    .id("search-categories")
                    .flex()
                    .min_w_0()
                    .flex_1()
                    .overflow_x_scroll()
                    .gap(px(search.groupSkip))
                    .children((0..CATEGORIES.len()).map(|i| {
                        let active = self.selector.category == Some(i);
                        div()
                            .id(("search-group", i))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .size(px(search.groupWidth))
                            .rounded_full()
                            .cursor_pointer()
                            .when(active, |s| s.bg(color(search.bgActive)))
                            .hover(|s| s.bg(color(search.bgActive)))
                            .child(if i == 7 {
                                emoji::view("🏁", st::emojiSize)
                            } else {
                                glyph(category_icon(i + 1, active))
                            })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.reset_selector_search();
                                v.selector.category = (!active).then_some(i);
                                cx.notify();
                            }))
                    })),
            )
        };
        div()
            .flex_shrink_0()
            .pl(px(st::emojiPanRadius + pan.searchMargin.left))
            .pr(px(pan.scroll.width + pan.searchMargin.right))
            .pt(px(pan.searchMargin.top))
            .pb(px(pan.searchMargin.bottom))
            .child(row)
    }

    fn emoji_footer(&self, cx: &mut Context<Self>) -> Div {
        let pan = st::defaultEmojiPan;
        let s = &self.selector;
        let width = ((s.width - 2. * pan.iconSkip) / s.sections.len().max(1) as f32).floor();
        let width = if s.tab == Tab::Emoji && s.sections.len() <= CATEGORIES.len() + 1 {
            width.max(pan.iconWidth)
        } else {
            pan.iconWidth
        };
        let known = &self.session.stickers;
        let sets = if s.tab == Tab::Emoji { &known.custom } else { &known.sets };
        let strip = div()
            .id("selector-footer")
            .flex()
            .items_center()
            .size_full()
            .track_scroll(&s.footer)
            .overflow_x_scroll()
            .on_scroll_wheel(cx.listener(|v, event: &gpui::ScrollWheelEvent, _, cx| {
                let handle = &v.selector.footer;
                let mut offset = handle.offset();
                offset.x += event.delta.pixel_delta(px(st::defaultEmojiPan.iconWidth)).y;
                handle.set_offset(offset);
                cx.notify();
            }))
            .children(s.sections.iter().copied().enumerate().map(|(i, (at, section))| {
                let active = i == s.top;
                let icon = match section {
                    Section::Category(8) => emoji::view("🏁", st::emojiSize),
                    Section::Category(index) => glyph(category_icon(index, active)),
                    Section::Set(-2) => glyph(st::menuIconFave),
                    Section::Set(-1) => glyph(category_icon(0, active)),
                    Section::Set(-3) => glyph(pan.search.search.icon),
                    Section::Set(id) => {
                        let media = sets
                            .iter()
                            .find(|set| set.id == id)
                            .and_then(|set| set.cover.as_ref().or_else(|| set.stickers.first()));
                        if let Some(media) = media {
                            div().size(px(EMOJI_SIDE)).child(self.viewer.picture(
                                media.thumb.unwrap_or(-media.id),
                                media.mini.clone(),
                                [0.; 4],
                                false,
                            ))
                        } else {
                            glyph(pan.icons.menuStickerSet)
                        }
                    }
                };
                div()
                    .id(("selector-pack", i))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .w(px(width))
                    .h_full()
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(pan.iconArea))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(st::emojiPanRadius))
                            .when(active, |s| s.bg(color(pan.categoriesBgOver)))
                            .hover(|s| s.bg(color(pan.overBg)))
                            .child(icon),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(list) = &v.selector.list {
                            list.scroll_to(gpui::ListOffset { item_ix: at, offset_in_item: px(0.) });
                            v.selector.top = i;
                            cx.notify();
                        }
                    }))
            }));
        div()
            .flex_shrink_0()
            .h(px(pan.footer))
            .px(px(pan.iconSkip))
            .bg(color(pan.categoriesBg))
            .border_t(px(st::lineWidth))
            .border_color(color(st::shadowFg))
            .child(strip)
    }
}

/// Checked together with the window.
pub(super) fn check() {
    assert_eq!(grid(st::emojiPanWidth, false).columns, 9);
    assert_eq!(grid(st::emojiPanWidth, true).columns, 5);
    assert!(matches_emoji("🚀", "rocket", &[]));
    assert!(matches_emoji("🐱", "кот", &[]));
    assert!(!matches_emoji("🐱", "dog", &[]));
    assert_eq!(EMOJI.len(), CATEGORIES.len());
    assert!(EMOJI.iter().all(|list| list.len() > 40));
    let rows = mosaic(&[200., 100., 100., 300., 96.], 334., 330., 3., 48.);
    assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2]);
    for row in &rows {
        let full = row.iter().map(|(_, width)| width).sum::<f32>() + 3. * (row.len() - 1) as f32;
        assert!((325. ..=330.).contains(&full), "{full}");
    }
    let last = mosaic(&[100.], 334., 330., 3., 48.);
    assert_eq!(last, [[(0, 100.)]]);
}

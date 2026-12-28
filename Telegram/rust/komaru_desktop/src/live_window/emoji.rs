//! The emoji of the client from its own images, by `lib_ui/ui/emoji_config.cpp`.

mod motion;
pub(super) use motion::{Motion, first};

use super::*;
use gpui::{Bounds, RenderImage, TextLayout, canvas, point, size};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

const SIDE: u32 = 72;
const IN_ROW: usize = 32;
const IN_SHEET: usize = IN_ROW * 16;
/// The size in the memory, enough for the double scale.
const KEPT: u32 = 40;
/// `emojiSize` and `emojiPadding`.
pub(crate) const TEXT_SIZE: f32 = 18.;
const TEXT_PADDING: f32 = 1.;

pub(crate) const SOURCE: &str = include_str!("../../../../lib_ui/emoji.txt");

static SHEETS: [&[u8]; 8] = [
    include_bytes!("../../../../Resources/emoji/emoji_1.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_2.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_3.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_4.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_5.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_6.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_7.webp"),
    include_bytes!("../../../../Resources/emoji/emoji_8.webp"),
];

/// Images stand in the order of the source.
struct Known {
    places: HashMap<&'static str, usize>,
    /// By the first letter, the longest ones go first.
    starts: HashMap<char, Vec<(String, usize)>>,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let mut places = HashMap::new();
    let mut starts: HashMap<char, Vec<(String, usize)>> = HashMap::new();
    for emoji in SOURCE.split('"').skip(1).step_by(2) {
        let next = places.len();
        let Some(first) = emoji.chars().next().filter(|_| !places.contains_key(emoji)) else {
            continue;
        };
        places.insert(emoji, next);
        let list = starts.entry(first).or_default();
        list.push((emoji.to_owned(), next));
        // The mark of a picture is often left out.
        let plain = emoji.replace('\u{fe0f}', "");
        if plain != emoji && plain.chars().next().is_some_and(|c| c >= '\u{2190}') {
            list.push((plain, next));
        }
    }
    for list in starts.values_mut() {
        list.sort_by_key(|(emoji, _)| std::cmp::Reverse(emoji.len()));
    }
    Known { places, starts }
});

pub(super) fn keyword(emoji: &str, query: &str) -> bool {
    static NAMES: std::sync::LazyLock<std::collections::HashMap<usize, String>> =
        std::sync::LazyLock::new(|| {
            let source = include_str!("../../../../lib_ui/emoji_suggestions/emoji_autocomplete.json");
            let entries: std::collections::HashMap<String, serde_json::Value> =
                serde_json::from_str(source).unwrap_or_default();
            entries.values().filter_map(|entry| {
                let emoji = entry["output"].as_str()?.split('-')
                    .map(|code| char::from_u32(u32::from_str_radix(code, 16).ok()?))
                    .collect::<Option<String>>()?;
                let names = ["name", "alpha_code", "aliases"].map(|field| entry[field].as_str().unwrap_or(""));
                Some((number(&emoji)?, names.join(" ").to_lowercase()))
            }).collect()
        });
    number(emoji).and_then(|id| NAMES.get(&id)).is_some_and(|text| {
        text.split(|c: char| !c.is_alphanumeric()).any(|word| word.starts_with(query))
            || (query.contains(' ') && text.contains(query))
    })
}

pub(crate) fn number(emoji: &str) -> Option<usize> {
    KNOWN.places.get(emoji).copied().or_else(|| {
        let found = find(emoji);
        found.first().filter(|(range, _)| range.len() == emoji.len()).map(|(_, number)| *number)
    })
}

/// All the emoji of a text.
pub(crate) fn find(text: &str) -> Vec<(Range<usize>, usize)> {
    let mut result = Vec::new();
    if text.is_ascii() {
        return result;
    }
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let list = KNOWN.starts.get(&c);
        let found = list.and_then(|list| list.iter().find(|(emoji, _)| text[at..].starts_with(emoji.as_str())));
        if let Some((emoji, number)) = found {
            let mut end = at + emoji.len();
            if text[end..].starts_with('\u{fe0f}') {
                end += '\u{fe0f}'.len_utf8();
            }
            result.push((at..end, *number));
            at = end;
        } else {
            at += c.len_utf8();
        }
    }
    result
}

type Images = Vec<Arc<RenderImage>>;
static IMAGES: [OnceLock<Images>; 8] = [const { OnceLock::new() }; 8];
static ASKED: AtomicU8 = AtomicU8::new(0);

fn cut(sheet: usize) -> Images {
    let Ok(all) = image::load_from_memory(SHEETS[sheet]) else {
        return Vec::new();
    };
    let all = all.into_rgba8();
    let (columns, rows) = (all.width() / SIDE, all.height() / SIDE);
    let mut result = Vec::with_capacity((columns * rows) as usize);
    for row in 0..rows {
        for column in 0..columns {
            let part = image::imageops::crop_imm(&all, column * SIDE, row * SIDE, SIDE, SIDE).to_image();
            let mut part = komaru_desktop::playback::resize_transparent(part, KEPT, KEPT);
            // The window takes blue before red.
            part.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
            result.push(Arc::new(RenderImage::new([image::Frame::new(part)])));
        }
    }
    result
}

/// Nothing while its sheet is read, the window is drawn again after that.
pub(super) fn picture(number: usize) -> Option<Arc<RenderImage>> {
    let (sheet, place) = (number / IN_SHEET, number % IN_SHEET);
    if let Some(images) = IMAGES.get(sheet)?.get() {
        return images.get(place).cloned();
    }
    let bit = 1 << sheet;
    if ASKED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        std::thread::spawn(move || {
            let _ = IMAGES[sheet].set(cut(sheet));
        });
    }
    super::widgets::again();
    None
}

pub(crate) fn paint(number: usize, bounds: Bounds<gpui::Pixels>, window: &mut Window) {
    if let Some(image) = picture(number) {
        let _ = window.paint_image(bounds, Default::default(), image, 0, false);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Picture {
    Usual(usize),
    /// With its own image, the usual one is shown until it is loaded.
    Custom(i64, Option<usize>),
    /// A small userpic by its file.
    Face(i64),
}

struct Custom {
    file: i64,
    animation: Option<i64>,
    repaint: bool,
    image: Option<Arc<RenderImage>>,
}

type Painted = std::rc::Rc<std::cell::RefCell<Vec<(i64, Option<Arc<str>>)>>>;

thread_local! {
    static PANEL: std::cell::RefCell<HashMap<i64, i64>> = Default::default();
    static CUSTOM: std::cell::RefCell<(HashMap<i64, Custom>, Painted)> = Default::default();
    static FILES: std::cell::RefCell<HashMap<i64, Option<Arc<RenderImage>>>> = Default::default();
    /// Images in the sizes and colors of texts.
    static FITTED: std::cell::RefCell<HashMap<(gpui::ImageId, u32, u32), Arc<RenderImage>>> = Default::default();
}

/// Emoji with their own images, `painted` gets files of the ones that are seen.
pub(super) fn set_custom(
    known: impl Iterator<Item = (i64, komaru_desktop::telegram::CustomEmoji)>,
    motion: &Motion,
    files: HashMap<i64, Option<Arc<RenderImage>>>,
    painted: Painted,
) {
    motion.begin();
    let mut panel = HashMap::new();
    let known = known.map(|(id, emoji)| {
        let komaru_desktop::telegram::CustomEmoji { file, animation, repaint } = emoji;
        if animation.is_some() || repaint {
            panel.insert(file, id);
        }
        let image = files.get(&file.abs()).cloned().flatten();
        (id, Custom { file, animation, repaint, image })
    }).collect();
    PANEL.replace(panel);
    FILES.replace(files);
    CUSTOM.with_borrow_mut(|own| *own = (known, painted));
}

/// Large images are rough when the window makes them small by itself.
fn fitted(image: &Arc<RenderImage>, side: u32, color: Option<gpui::Hsla>) -> Option<Arc<RenderImage>> {
    let color = color.map(gpui::Rgba::from);
    let color = color.map(|color| [color.r, color.g, color.b].map(|part| (part * 255.).round() as u8));
    let key = (image.id, side, color.map_or(0, |[red, green, blue]| u32::from_be_bytes([1, red, green, blue])));
    FITTED.with_borrow_mut(|known| {
        if known.len() > 400 {
            known.drain().for_each(|(_, image)| super::widgets::bury(image));
        }
        if let Some(own) = known.get(&key) {
            return Some(own.clone());
        }
        let size = image.size(0);
        let mut bytes = image.as_bytes(0)?.to_vec();
        if let Some([red, green, blue]) = color {
            bytes.chunks_exact_mut(4).for_each(|pixel| pixel[..3].copy_from_slice(&[blue, green, red]));
        }
        let buffer = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)?;
        let most = buffer.width().max(buffer.height()).max(1);
        let part = |own: u32| (own * side / most).max(1);
        let (width, height) = (part(buffer.width()), part(buffer.height()));
        let buffer = komaru_desktop::playback::resize_transparent(buffer, width, height);
        let own = Arc::new(RenderImage::new([image::Frame::new(buffer)]));
        known.insert(key, own.clone());
        Some(own)
    })
}

pub(super) fn needs_poster(file: i64) -> bool {
    file > 0 && PANEL.with_borrow(|panel| panel.contains_key(&-file))
}

fn poster(own: &Custom, painted: &Painted, side: u32, tint: Option<gpui::Hsla>) -> Option<Arc<RenderImage>> {
    painted.borrow_mut().push((own.file.abs(), None));
    fitted(own.image.as_ref()?, side, tint)
}

/// Whether it was painted, nothing is known about it at first.
fn paint_custom(id: i64, bounds: Bounds<gpui::Pixels>, window: &mut Window) -> bool {
    let image = CUSTOM.with_borrow(|(known, painted)| {
        let own = known.get(&id)?;
        if !bounds.intersects(&window.content_mask().bounds) {
            return None;
        }
        let side = (f32::from(bounds.size.width) * window.scale_factor()).round().max(1.) as u32;
        let tint = own.repaint.then(|| window.text_style().color);
        if let Some(file) = own.animation
            && let Some(frame) = motion::frame(file, side, tint)
        {
            return Some(frame);
        }
        if own.file < 0 && motion::selected(-own.file) {
            return None;
        }
        poster(own, painted, side, tint)
    });
    let Some(image) = image else {
        return false;
    };
    window.paint_image(bounds, Default::default(), image, 0, false).is_ok()
}

fn paint_picture(picture: Picture, bounds: Bounds<gpui::Pixels>, window: &mut Window) {
    match picture {
        Picture::Usual(number) => paint(number, bounds, window),
        Picture::Face(file) => {
            CUSTOM.with_borrow(|(_, painted)| painted.borrow_mut().push((file, None)));
            let image = FILES.with_borrow(|files| files.get(&file).cloned().flatten());
            let side = (f32::from(bounds.size.width) * window.scale_factor()).round().max(1.) as u32;
            if let Some(image) = image.and_then(|image| fitted(&image, side, None)) {
                let _ = window.paint_image(bounds, gpui::Corners::all(bounds.size.width / 2.), image, 0, false);
            }
        }
        Picture::Custom(id, usual) => {
            if !paint_custom(id, bounds, window)
                && let Some(number) = usual
            {
                paint(number, bounds, window);
            }
        }
    }
}

/// Only the shape of an emoji in one color.
pub(super) fn silhouette(id: i64, side: f32, fg: gpui::Rgba) -> impl IntoElement {
    let fg = gpui::Hsla::from(gpui::Rgba { a: 1., ..fg });
    let draw = move |bounds: Bounds<gpui::Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
        if !bounds.intersects(&window.content_mask().bounds) {
            return;
        }
        let image = CUSTOM.with_borrow(|(known, painted)| {
            let own = known.get(&id)?;
            let side = (f32::from(bounds.size.width) * window.scale_factor()).round().max(1.) as u32;
            poster(own, painted, side, Some(fg))
        });
        if let Some(image) = image {
            let _ = window.paint_image(bounds, Default::default(), image, 0, false);
        }
    };
    canvas(|_, _, _| (), draw).size(px(side))
}

#[cfg(debug_assertions)]
pub(super) fn visible_files() -> usize {
    motion::visible_files()
}

pub(super) fn panel_picture(file: i64) -> Option<Div> {
    let id = PANEL.with_borrow(|known| known.get(&file).copied())?;
    Some(div().size_full().child(canvas(|_, _, _| (), move |bounds, _, window, _| {
        paint_custom(id, bounds, window);
    }).size_full()))
}

/// An emoji with its own image by itself.
pub(super) fn custom(id: i64, usual: &str, side: f32) -> Div {
    let picture = Picture::Custom(id, number(usual));
    div().flex_shrink_0().size(px(side)).child(
        canvas(|_, _, _| (), move |bounds, _, window, _| paint_picture(picture, bounds, window)).size_full(),
    )
}

/// One emoji by itself, a usual text when there is no image.
pub(crate) fn view(emoji: &str, side: f32) -> Div {
    let base = div().flex_shrink_0().size(px(side));
    match number(emoji) {
        Some(number) => base.child(
            canvas(|_, _, _| (), move |bounds, _, window, _| paint(number, bounds, window)).size_full(),
        ),
        None => base.text_size(px(side * 0.8)).line_height(px(side)).child(emoji.to_owned()),
    }
}

thread_local! {
    /// The width of a space in a usual text.
    static SPACE: std::cell::Cell<f32> = const { std::cell::Cell::new(4.) };
}

pub(crate) fn set_space(width: f32) {
    SPACE.set(width);
}

/// A usual text with images.
pub(crate) fn usual(text: &str) -> Shown {
    Shown::new(text, SPACE.get())
}

/// `original::elided` with images of emoji.
pub(crate) fn elided(text: &str) -> Div {
    elided_with(text, &[])
}

pub(crate) fn elided_with(text: &str, own: &[(Range<usize>, i64)]) -> Div {
    let shown = Shown::with_own(text, SPACE.get(), own);
    if shown.places.is_empty() {
        return original::elided(text.to_owned());
    }
    shown.cut().0
}

/// A text with places for images instead of emoji.
pub(crate) struct Shown {
    pub text: String,
    /// Where the places are.
    places: Vec<(usize, Picture)>,
    /// Old and new positions after every emoji.
    shifts: Vec<(usize, usize)>,
}

impl Shown {
    /// `space` is the width of one space.
    pub fn new(text: &str, space: f32) -> Self {
        Self::with_own(text, space, &[])
    }

    /// `own` are places of emoji with their own images.
    pub fn with_own(text: &str, space: f32, own: &[(Range<usize>, i64)]) -> Self {
        let usual = find(text);
        let mut found: Vec<(Range<usize>, Picture)> = Vec::new();
        for (range, id) in own {
            // Places can be wrong when the text was changed.
            let after = found.last().is_none_or(|(before, _)| before.end <= range.start);
            if let Some(part) = text.get(range.clone()).filter(|part| after && !part.is_empty()) {
                found.push((range.clone(), Picture::Custom(*id, number(part))));
            }
        }
        for (range, number) in usual {
            if !found.iter().any(|(own, _)| own.start < range.end && range.start < own.end) {
                found.push((range, Picture::Usual(number)));
            }
        }
        found.sort_by_key(|(range, _)| range.start);
        let count = ((TEXT_SIZE + 2. * TEXT_PADDING) / space.max(1.)).round().max(1.) as usize;
        let place = "\u{a0}".repeat(count);
        let mut result = Self { text: String::with_capacity(text.len()), places: vec![], shifts: vec![] };
        let mut end = 0;
        for (range, picture) in found {
            result.text += &text[end..range.start];
            result.places.push((result.text.len(), picture));
            result.text += &place;
            result.shifts.push((range.end, result.text.len()));
            end = range.end;
        }
        result.text += &text[end..];
        result
    }

    /// A small userpic before `at`.
    pub fn with_face(text: &str, space: f32, at: usize, file: i64) -> Self {
        // One letter keeps the place in the source.
        let source = format!("{}\u{fffc}{}", &text[..at], &text[at..]);
        let mut shown = Self::with_own(&source, space, &[(at..at + 3, 0)]);
        for (_, picture) in &mut shown.places {
            if matches!(picture, Picture::Custom(0, _)) {
                *picture = Picture::Face(file);
            }
        }
        shown
    }

    pub(super) fn composer(text: &str, own: &[(Range<usize>, i64)]) -> Self {
        Self::with_own(text, SPACE.get(), own)
    }

    pub(super) fn source_index(&self, index: usize) -> usize {
        let i = self.shifts.partition_point(|(_, after)| *after <= index);
        let (before, after) = i.checked_sub(1).map(|i| self.shifts[i]).unwrap_or_default();
        if let Some((start, _)) = self.places.get(i)
            && index > *start
        {
            if index - start >= self.shifts[i].1 - index {
                return self.shifts[i].0;
            }
            return before + (start - after);
        }
        before + (index - after)
    }

    /// A position in the new text.
    pub fn position(&self, old: usize) -> usize {
        let last = self.shifts.partition_point(|(before, _)| *before <= old);
        match last.checked_sub(1).map(|i| self.shifts[i]) {
            Some((before, after)) => after + (old - before),
            None => old,
        }
        .min(self.text.len())
    }

    /// One line with the images, cut by its place.
    pub fn cut(self) -> (Div, std::rc::Rc<std::cell::RefCell<gpui::SharedString>>) {
        let places = self.places;
        original::cut_line(self.text, move |line, origin, window| {
            let height = window.line_height();
            for (at, picture) in &places {
                // The end of a long line can be cut.
                if line.text.get(*at..).is_some_and(|rest| rest.starts_with("\u{a0}\u{a0}")) {
                    let shift = point(px(TEXT_PADDING), (height - px(TEXT_SIZE)) / 2.);
                    let place = origin + point(line.x_for_index(*at), gpui::px(0.)) + shift;
                    paint_picture(*picture, Bounds::new(place, size(px(TEXT_SIZE), px(TEXT_SIZE))), window);
                }
            }
        })
    }

    /// Draws the images when the text has its place.
    pub fn overlay(&self, layout: TextLayout, hidden: &[Range<usize>]) -> Option<impl IntoElement + use<>> {
        let covered = |at: usize| hidden.iter().any(|range| range.contains(&at));
        let places: Vec<_> = self.places.iter().filter(|(at, _)| !covered(*at)).cloned().collect();
        (!places.is_empty()).then(|| {
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let line = layout.line_height();
                    // The end of a long line can be cut.
                    let text = layout.text();
                    let places = places.into_iter();
                    for (at, picture) in places.filter(|(at, _)| {
                        text.get(*at..).is_some_and(|rest| rest.starts_with("\u{a0}\u{a0}"))
                    }) {
                        if let Some(origin) = layout.position_for_index(at) {
                            let shift = point(px(TEXT_PADDING), (line - px(TEXT_SIZE)) / 2.);
                            let bounds = Bounds::new(origin + shift, size(px(TEXT_SIZE), px(TEXT_SIZE)));
                            paint_picture(picture, bounds, window);
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
        })
    }
}

/// Checked together with the window.
pub(crate) fn check() {
    motion::check();
    assert_eq!(KNOWN.places.len(), 3900);
    assert_eq!((number("😀"), number("🐶"), number("🇷🇺")), (Some(0), Some(2182), Some(3800)));
    assert_eq!(number("❤"), number("❤️"));
    assert_eq!(find("а 👍🏻b❤ 1").len(), 2);
    assert!(find("(c) 12 № © →").is_empty());
    let shown = Shown::new("а👍б", 5.);
    assert_eq!(shown.text, "а\u{a0}\u{a0}\u{a0}\u{a0}б");
    assert_eq!((shown.position(0), shown.position(2), shown.position(6)), (0, 2, 10));
    assert_eq!(shown.position("а👍б".len()), shown.text.len());
    let shown = Shown::with_own("а👍б", 5., &[(2..6, 7), (1..3, 8), (90..95, 9)]);
    assert_eq!(shown.source_index(shown.position(6)), 6);
    assert_eq!(shown.source_index(4), 2);
    assert!(shown.places.len() == 1 && matches!(shown.places[0].1, Picture::Custom(7, Some(_))));
}

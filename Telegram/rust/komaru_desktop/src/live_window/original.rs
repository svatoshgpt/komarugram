//! Drawing by the original styles.

use super::*;
use gpui::{AnyElement, RenderImage, img, svg};
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

pub(super) const FAMILY: &str = "Google Sans";

type Key = (&'static str, u32, u32);

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    static IMAGES: RefCell<HashMap<Key, Option<Arc<RenderImage>>>> = RefCell::default();
}

/// Things that every part of the window is drawn with.
#[derive(Clone, Copy)]
struct Drawing {
    scale: f32,
    avatars: f32,
    plain_switches: bool,
}

thread_local! {
    static DRAWING: Cell<Drawing> =
        const { Cell::new(Drawing { scale: 1., avatars: 23., plain_switches: false }) };
}

pub(super) fn set_drawing(preferences: komaru_desktop::preferences::Preferences) {
    DRAWING.set(Drawing {
        scale: match preferences.scale {
            0 => 1.,
            scale => (f32::from(scale) / 100.).clamp(0.5, 4.),
        },
        avatars: f32::from(preferences.avatars.unwrap_or(23)),
        plain_switches: preferences.plain_switches,
    });
}

pub(super) fn ui_scale() -> f32 {
    DRAWING.get().scale
}

pub(super) fn plain_switches() -> bool {
    DRAWING.get().plain_switches
}

/// Pixels with the scale of the interface, everything is measured in them.
pub(crate) fn px(size: f32) -> gpui::Pixels {
    gpui::px(size * ui_scale())
}

/// The other way round.
pub(super) fn unscaled(size: gpui::Pixels) -> f32 {
    f32::from(size) / ui_scale()
}

/// The radius of a userpic, 23 of 46 pixels are a circle.
pub(super) fn userpic_radius(size: f32) -> gpui::Pixels {
    px(size * DRAWING.get().avatars / 46.)
}

/// Real pixels in one pixel of the window.
pub(super) fn real_scale() -> f32 {
    (SCALE.get() / ui_scale()).max(0.1)
}

/// How many real pixels are in one, for choosing images.
pub(super) fn set_scale(scale: f32) {
    SCALE.set(scale * ui_scale());
}

/// The installed Google Sans has a real bold, the one from the client only a
/// medium. As in the original, the installed one is used when there is any.
static INSTALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn add_fonts(cx: &gpui::App) -> gpui::Result<()> {
    if cx.text_system().all_font_names().iter().any(|name| name == FAMILY) {
        INSTALLED.store(true, std::sync::atomic::Ordering::Relaxed);
        return Ok(());
    }
    cx.text_system().add_fonts(vec![
        include_bytes!("../../../../lib_ui/fonts/GoogleSans-Regular.ttf").into(),
        include_bytes!("../../../../lib_ui/fonts/GoogleSans-Medium.ttf").into(),
        include_bytes!("../../../../lib_ui/fonts/GoogleSans-Italic.ttf").into(),
        include_bytes!("../../../../lib_ui/fonts/GoogleSans-MediumItalic.ttf").into(),
    ])
}

pub(super) fn bold() -> gpui::FontWeight {
    if INSTALLED.load(std::sync::atomic::Ordering::Relaxed) {
        gpui::FontWeight::BOLD
    } else {
        gpui::FontWeight::MEDIUM
    }
}

/// The sizes in the styles are for Open Sans, letters of Google Sans are
/// smaller and are drawn larger.
pub(super) fn real_size(size: f32) -> f32 {
    (size * 14. / 13.).round()
}

pub(super) fn color(color: st::Color) -> gpui::Rgba {
    gpui::rgba(color.rgba())
}

pub(super) fn ascent(font: st::Font) -> f32 {
    (real_size(font.size) * 0.966).round()
}

pub(super) fn descent(font: st::Font) -> f32 {
    (real_size(font.size) * 0.286).round()
}

pub(super) fn height(font: st::Font) -> f32 {
    ascent(font) + descent(font)
}

/// Stands at the top when others are in the middle.
pub fn at_top<E: Styled>(mut element: E) -> E {
    element.style().align_self = Some(gpui::AlignSelf::FlexStart);
    element
}

/// Letters stand on a line that is rounded down here and to the nearest pixel
/// in the original, this is how much lower they have to be.
pub(super) fn letters_shift(size: f32) -> f32 {
    let scale = SCALE.get().max(0.1);
    let (up, down) = (size * 0.966, size * 0.286);
    let own = (up.round() + down.round() - up - down) / 2. + up;
    ((up * scale).round() / scale - own).max(0.) + 0.02
}

/// One line of text by the font.
pub(super) fn line(font: st::Font) -> Div {
    div()
        .text_size(px(real_size(font.size)))
        // Twice as much, the letters are in the middle of it.
        .line_height(px(height(font) + 2. * letters_shift(real_size(font.size))))
        .h(px(height(font)))
        .whitespace_nowrap()
        .font_weight(if font.bold { bold() } else { gpui::FontWeight::NORMAL })
        .when(font.italic, |s| s.italic())
}

/// Text for the rest of a line. The place is known before the text is measured,
/// so the end gets an ellipsis.
pub(super) fn elided(text: impl Into<gpui::SharedString>) -> Div {
    cut_line(text, |_, _, _| ()).0
}

/// A text that is cut by the place it really has. `after` gets the drawn line
/// with its place, the cell has the text as it is shown.
pub(crate) fn cut_line(
    text: impl Into<gpui::SharedString>,
    after: impl Fn(&gpui::ShapedLine, gpui::Point<gpui::Pixels>, &mut Window) + 'static,
) -> (Div, std::rc::Rc<RefCell<gpui::SharedString>>) {
    let text = text.into();
    let shown = std::rc::Rc::new(RefCell::new(text.clone()));
    let (own, cell) = (text.clone(), shown.clone());
    let line = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let height = style.line_height.to_pixels(size.into(), window.rem_size());
            let mut runs = vec![style.to_run(own.len())];
            let full = window.text_system().shape_line(own.clone(), size, &runs, None);
            let line = if full.width <= bounds.size.width + gpui::px(0.5) {
                full
            } else {
                // Letters are measured one by one, a pair can be a little narrower.
                let mut wrapper = cx.text_system().line_wrapper(style.font(), size);
                let cut = wrapper.truncate_line(own.clone(), bounds.size.width, "…", &mut runs);
                runs = vec![style.to_run(cut.len())];
                window.text_system().shape_line(cut, size, &runs, None)
            };
            *cell.borrow_mut() = line.text.clone();
            let _ = line.paint(bounds.origin, height, window, cx);
            after(&line, bounds.origin, window);
        },
    )
    .absolute()
    .inset_0();
    let base = div()
        .relative()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .child(div().invisible().child(text))
        .child(line);
    (base, shown)
}

/// A name of an image has its size and flips after a dash.
fn modifiers(path: &'static str) -> (&'static str, Option<(f32, f32)>, [bool; 2]) {
    let mut parts = path.split('-');
    let name = parts.next().unwrap_or(path);
    let (mut size, mut flips) = (None, [false; 2]);
    for part in parts {
        match part {
            "flip_horizontal" => flips[0] = true,
            "flip_vertical" => flips[1] = true,
            _ => {
                size = part
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            }
        }
    }
    (name, size, flips)
}

/// Images are masks: the light parts get the color.
fn tinted(path: &'static str, color: u32, scale: u32) -> Option<Arc<RenderImage>> {
    let (name, _, [horizontal, vertical]) = modifiers(path);
    let bytes = st::icon_bytes(name, scale)?;
    let mut mask = image::load_from_memory(bytes).ok()?.into_rgba8();
    if horizontal {
        image::imageops::flip_horizontal_in_place(&mut mask);
    }
    if vertical {
        image::imageops::flip_vertical_in_place(&mut mask);
    }
    let [red, green, blue, alpha] = color.to_be_bytes();
    for pixel in mask.pixels_mut() {
        let [r, g, b, a] = pixel.0.map(u32::from);
        let light = (r + g + b) * a * u32::from(alpha) / (3 * 255 * 255);
        // The window takes blue before red.
        pixel.0 = [blue, green, red, light as u8];
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(mask)])))
}

/// Size of a part without its margins.
fn part_size(path: &'static str) -> (f32, f32) {
    let (name, size, _) = modifiers(path);
    size.or_else(|| {
        if let Some(source) = st::icon_bytes(name, 0) {
            let source = std::str::from_utf8(source).ok()?;
            let head = &source[source.find("<svg")?..];
            let head = &head[..head.find('>')?];
            let read = |key: &str| head.split_once(key)?.1.split(['"', 'p']).next()?.parse().ok();
            return Some((read(" width=\"")?, read(" height=\"")?));
        }
        let bytes = st::icon_bytes(name, 1)?;
        // Width and height in the header of a PNG.
        let read = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        Some((read(16)? as f32, read(20)? as f32))
    })
    .unwrap_or_default()
}

pub(super) fn icon_size(icon: st::Icon) -> (f32, f32) {
    icon.0.iter().fold((0., 0.), |(width, height): (f32, f32), part| {
        let (w, h) = part_size(part.path);
        let m = part.margins;
        (width.max(w + m.left + m.right), height.max(h + m.top + m.bottom))
    })
}

fn part(part: &st::Part, fg: u32) -> Option<AnyElement> {
    let (name, _, _) = modifiers(part.path);
    let (width, height) = part_size(part.path);
    let (left, top) = (px(part.margins.left), px(part.margins.top));
    if st::icon_bytes(name, 0).is_some() {
        let scale = real_scale();
        let align = |v: gpui::Pixels| gpui::px((f32::from(v) * scale).round() / scale);
        let element = svg().path(name).absolute().left(align(left)).top(align(top));
        let element = element.w(align(px(width))).h(align(px(height))).text_color(gpui::rgba(fg));
        return Some(element.into_any_element());
    }
    let scale = (SCALE.get().ceil() as u32).clamp(1, 3);
    let key = (part.path, fg, scale);
    let image = IMAGES.with_borrow_mut(|images| {
        images.entry(key).or_insert_with(|| tinted(key.0, key.1, key.2)).clone()
    })?;
    let element = img(image).absolute().left(left).top(top).w(px(width)).h(px(height));
    Some(element.into_any_element())
}

/// An icon as wide and as high as its place.
pub(super) fn stretched(icon: st::Icon, width: f32, height: f32) -> Div {
    let scale = (SCALE.get().ceil() as u32).clamp(1, 3);
    div().w(px(width)).h(px(height)).relative().children(icon.0.iter().filter_map(|own| {
        let key = (own.path, own.color.rgba(), scale);
        let image = IMAGES.with_borrow_mut(|images| {
            images.entry(key).or_insert_with(|| tinted(key.0, key.1, key.2)).clone()
        })?;
        Some(img(image).absolute().size_full().object_fit(gpui::ObjectFit::Fill))
    }))
}

pub(super) fn glyph(icon: st::Icon) -> Div {
    drawn(icon, None)
}

/// An icon in another color, as 0xRRGGBBAA.
pub(super) fn glyph_of(icon: st::Icon, fg: u32) -> Div {
    drawn(icon, Some(fg))
}

fn drawn(icon: st::Icon, fg: Option<u32>) -> Div {
    let (width, height) = icon_size(icon);
    div()
        .relative()
        .flex_shrink_0()
        .w(px(width))
        .h(px(height))
        .children(icon.0.iter().filter_map(|own| part(own, fg.unwrap_or_else(|| own.color.rgba()))))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Usual,
    Over,
    Active,
}

impl Look {
    pub(super) fn pick<T>(self, usual: T, over: T, active: T) -> T {
        match self {
            Look::Usual => usual,
            Look::Over => over,
            Look::Active => active,
        }
    }

    pub(super) fn icon(self, icons: st::ThreeStateIcon) -> st::Icon {
        self.pick(icons.icon, icons.over, icons.active)
    }
}

/// A square button with an icon in its place.
pub(super) fn icon_button(id: &'static str, button: st::IconButton) -> gpui::Stateful<Div> {
    button_with(id, button, glyph(button.icon))
}

pub(super) fn icon_button_of(id: &'static str, button: st::IconButton, fg: u32) -> gpui::Stateful<Div> {
    button_with(id, button, glyph_of(button.icon, fg))
}

fn button_with(id: &'static str, button: st::IconButton, icon: Div) -> gpui::Stateful<Div> {
    let (width, height) = icon_size(button.icon);
    let place = |place: f32, full: f32, size: f32| {
        px(if place < 0. { ((full - size) / 2.).floor() } else { place })
    };
    let ripple = button.rippleAreaPosition;
    div()
        .id(id)
        .group(id)
        .relative()
        .flex_shrink_0()
        .w(px(button.width))
        .h(px(button.height))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .left(px(ripple.x))
                .top(px(ripple.y))
                .size(px(button.rippleAreaSize))
                .rounded_full()
                .group_hover(id, |s| s.bg(color(st::windowBgOver)))
                .child(widgets::ripple(("button", id), button.rippleAreaSize / 2., button.ripple.color)),
        )
        .child(
            div()
                .absolute()
                .left(place(button.iconPosition.x, button.width, width))
                .top(place(button.iconPosition.y, button.height, height))
                .child(icon),
        )
}

/// Where the arc of a spinner starts and how long it is, in parts of a circle,
/// by `InfiniteRadialAnimation::computeState`.
fn spinner_arc(style: st::InfiniteRadialAnimation, now: u64) -> (f32, f32) {
    let ease = |x: f32| (1. - (x * std::f32::consts::PI).cos()) / 2.;
    let [linear, period, sine, shift] =
        [style.linearPeriod, style.sinePeriod, style.sineDuration, style.sineShift]
            .map(|time| time.max(1) as u64);
    let (min, max) = (style.arcMin as f32, style.arcMax as f32);
    let turn = 1. - (now % linear) as f32 / linear as f32;
    let still = shift.saturating_sub(sine);
    let (cycle, time) = (now / period, now % period);
    let start = turn + min + (cycle % 1000) as f32 * (1. + min - max);
    let part = |from: u64| ease(((time - from) as f32 / sine as f32).clamp(0., 1.));
    let (from, length) = if time <= still {
        (start - min, min)
    } else if time <= shift {
        let length = min + (max - min) * part(still);
        (start - length, length)
    } else if time <= shift + still {
        (start - max, max)
    } else {
        (start - max, max - (max - min) * part(shift + still))
    };
    (from.rem_euclid(1.), length)
}

/// Something is loading.
pub(super) fn spinner(style: st::InfiniteRadialAnimation, size: f32) -> impl IntoElement {
    static START: std::sync::LazyLock<std::time::Instant> =
        std::sync::LazyLock::new(std::time::Instant::now);
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            super::widgets::again();
            let width = px(style.thickness);
            let radius = (bounds.size.width - width) / 2.;
            let (from, length) = spinner_arc(style, START.elapsed().as_millis() as u64);
            let count = (length * 64.).ceil().max(2.) as usize;
            let mut path = gpui::PathBuilder::stroke(width);
            for i in 0..=count {
                let angle = (from + length * i as f32 / count as f32) * std::f32::consts::TAU;
                let to = bounds.center() + gpui::point(radius * angle.cos(), radius * -angle.sin());
                if i == 0 { path.move_to(to) } else { path.line_to(to) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color(style.color));
            }
        },
    )
    .size(px(size))
    .flex_shrink_0()
}

/// The userpic of a chat without a photo.
pub(super) fn empty_userpic(name: &str, size: f32) -> Div {
    let font = st::Font { size: (size * 16. / 33.).floor(), ..st::semiboldFont };
    div()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .rounded(userpic_radius(size))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(color(st::sideBarBg))
        .text_color(color(st::windowBgActive))
        .child(line(font).child(userpic_letters(name)))
}

/// The first letter and one after a space, or after a dash.
fn userpic_letters(name: &str) -> String {
    let (mut letters, mut level, mut found) = (vec![], 0, false);
    for c in name.chars().filter(|c| u32::from(*c) <= 0xffff) {
        if !found && c.is_alphanumeric() {
            found = true;
            letters.push((c, level));
        } else if c == ' ' {
            (level, found) = (0, false);
        } else if found && c == '-' {
            // As in the original, a letter after a dash is not taken.
            level = 1;
        }
    }
    let first = letters.first().map(|(c, _)| *c);
    let second = letters[1.min(letters.len())..].iter().rev().min_by_key(|(_, level)| *level);
    first.into_iter().chain(second.map(|(c, _)| *c)).flat_map(char::to_uppercase).collect()
}

/// Time for the last 20 hours, a day of the week for a week, then a date.
pub(super) fn dialog_date(timestamp: i64, now: i64, russian: bool) -> String {
    const RUSSIAN: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];
    const ENGLISH: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let (date, today) = (visuals::day(timestamp), visuals::day(now));
    let (Some(then), Some(current)) = (day_number(&date), day_number(&today)) else {
        return String::new();
    };
    if date == today || (now - timestamp).abs() < 20 * 3600 {
        visuals::time(timestamp)
    } else if (current - then).abs() < 7 {
        // The first of January 1970 was a Thursday.
        let names = if russian { RUSSIAN } else { ENGLISH };
        names[(then + 3).rem_euclid(7) as usize].to_owned()
    } else {
        date
    }
}

/// Days since 1970 of "31.12.2026".
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.split('.').map(|part| part.parse::<i64>().ok());
    let (day, month, year) = (parts.next()??, parts.next()??, parts.next()??);
    let year = if month > 2 { year } else { year - 1 };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    Some(year * 365 + year / 4 - year / 100 + year / 400 + in_year - 719_468)
}

/// Checked together with the window.
pub(super) fn check() {
    for (name, letters) in [
        ("Иван Петров", "ИП"),
        ("мама", "М"),
        ("🐱 Кот Барсик", "КБ"),
        ("Анна-Мария", "А"),
        ("Один два три", "ОТ"),
        ("", ""),
    ] {
        assert_eq!(userpic_letters(name), letters, "{name}");
    }
    assert_eq!(day_number("01.01.1970"), Some(0));
    assert_eq!(day_number("25.12.2026"), Some(20_812));
    let now = 1_798_200_000;
    assert_eq!(dialog_date(now - 60, now, true), visuals::time(now - 60));
    assert_eq!(dialog_date(now - 30 * 86400, now, true), visuals::day(now - 30 * 86400));
    assert!(dialog_date(now - 3 * 86400, now, true).chars().count() == 2);
    for time in (0..9000).step_by(7) {
        let (from, length) = spinner_arc(st::connectingRadial, time);
        assert!((0. ..=1.).contains(&from) && length > 0.05 && length <= 1., "{time}");
    }
    assert_eq!(icon_size(st::dialogsMenuToggle.icon), part_size("dialogs/dialogs_menu"));
    assert!(icon_size(st::storiesAddPostIcon.icon).0 > 10.);
    assert!(tinted("dialogs/dialogs_menu", 0xffff_ffff, 1).is_some());
}

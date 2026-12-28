//! "My profile" over a faded window, by `info/stories/info_stories_inner_widget.cpp`,
//! `info/profile/info_profile_top_bar.cpp` and `ayu/ui/components/saved_music.cpp`.

use super::original::*;
use super::popups::{Body, Popup, menu_box, menu_item};
use super::settings::{Right, Section, divider, row_button};
use super::visuals::{day, unix_now};
use super::*;
use gpui::{AnyElement, Bounds, ClipboardItem, Pixels, RenderImage, Rgba, canvas, point, size};
use komaru_desktop::telegram::{Backdrop, Kind, Media, Mine, Peer, Row, Shelf};
use komaru_style as st;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// A box over the profile.
pub(super) enum Card {
    /// By its number.
    Gift { id: String, menu: bool },
    Story(Box<story_post::StoryCard>),
}

#[derive(Clone, Copy)]
enum Menu {
    Gifts,
    Album(i64),
    Story(i64),
}

/// Stories that are chosen for an album and the ones that were in it.
struct Picking {
    album: i64,
    had: BTreeSet<i64>,
    chosen: BTreeSet<i64>,
}

#[derive(Default)]
pub(super) struct Extra {
    pub card: Option<Card>,
    menu: Option<(Menu, gpui::Point<Pixels>)>,
    picking: Option<Picking>,
    /// A file is being made ready.
    pub preparing: bool,
    /// Who could see the last story.
    pub last_story: komaru_desktop::telegram::NewStory,
}

/// A text in the middle under a list.
pub(super) fn note(text: &'static str) -> Div {
    let (label, margin) = (st::giftListAbout, st::giftListAboutMargin);
    div()
        .flex_shrink_0()
        .pt(px(margin.top))
        .pb(px(margin.bottom))
        .px(px(margin.left))
        .text_center()
        .text_size(px(real_size(label.style.font.size)))
        .line_height(px(label.style.lineHeight))
        .text_color(color(label.textFg))
        .child(text)
}

/// The bar when nothing is scrolled, when it has no buttons yet and the lowest one.
pub(super) const FULL: f32 = st::infoProfileTopBarHeightMax;
pub(super) const LEAST: f32 = st::infoLayerTopBarHeight;
const MIDDLE: f32 = LEAST + st::infoProfileTopBarActionButtonsHeight;

fn between(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

pub(super) fn rgb_of(color: u32) -> Rgba {
    gpui::rgb(color & 0xff_ffff)
}

pub(super) fn mix(a: Rgba, b: Rgba, part: f32) -> Rgba {
    let own = |a: f32, b: f32| a + (b - a) * part;
    Rgba { r: own(a.r, b.r), g: own(a.g, b.g), b: own(a.b, b.b), a: own(a.a, b.a) }
}

pub(super) fn faded(color: Rgba, part: f32) -> Rgba {
    Rgba { a: color.a * part, ..color }
}

pub(super) fn packed(color: Rgba) -> u32 {
    u32::from(color)
}

/// By `CountContrast`.
fn contrast(a: Rgba, b: Rgba) -> f32 {
    let light = |color: Rgba| {
        let own = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        own(color.r) * 0.2126 + own(color.g) * 0.7152 + own(color.b) * 0.0722
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn is_light(color: Rgba) -> bool {
    color.r * 0.2126 + color.g * 0.7152 + color.b * 0.0722 > 0.72
}

/// The lightness in HSL.
fn lightness(color: Rgba) -> f32 {
    (color.r.max(color.g).max(color.b) + color.r.min(color.g).min(color.b)) / 2.
}

/// Where rings of stories disappear, `kStoryOutlineFadeEnd`.
const RING_END: f32 = 0.4;
pub(super) const BLACK: Rgba = Rgba { r: 0., g: 0., b: 0., a: 1. };
pub(super) const WHITE: Rgba = Rgba { r: 1., g: 1., b: 1., a: 1. };

/// Colors of the bar, by `TopBar::adjustColors` and `mapActionStyle`.
struct Look {
    edge: Option<Rgba>,
    title: Rgba,
    status: Rgba,
    icons: Rgba,
    button: Rgba,
    pattern: Rgba,
}

impl Look {
    fn new(own: Option<Backdrop>) -> Self {
        const LEAST: f32 = 5.5;
        let (title, status) = (color(st::windowBoldFg), color(st::windowActiveTextFg));
        let dark = st::Theme::current().dark();
        let Some(own) = own else {
            let grey = if dark { 0.5 } else { 0.3 };
            let button = faded(color(st::boxBg), 1. - st::infoProfileTopBarActionButtonBgOpacity as f32);
            let pattern = Rgba { r: grey, g: grey, b: grey, a: 0.6 };
            return Self { edge: None, title, status, icons: title, button, pattern };
        };
        let edge = rgb_of(own.edge);
        let covered = contrast(title, edge) < LEAST;
        let text = own.text.map(rgb_of);
        let muted = contrast(color(st::windowSubTextFg), edge) < LEAST;
        Self {
            edge: Some(edge),
            title: text.unwrap_or(if covered { color(st::groupCallMembersFg) } else { title }),
            status: text.unwrap_or(if covered || muted { color(st::groupCallVideoSubTextFg) } else { status }),
            icons: if is_light(edge) { BLACK } else { color(st::groupCallMembersFg) },
            button: mix(edge, BLACK, st::infoProfileTopBarActionButtonBgOpacity as f32),
            pattern: match own.pattern.map(rgb_of) {
                Some(pattern) => {
                    let darker = mix(pattern, BLACK, if dark { 140. } else { 160. } / 255.);
                    if contrast(darker, edge) > contrast(pattern, edge) { darker } else { pattern }
                }
                None => faded(BLACK, 0.8),
            },
        }
    }
}

type Gradient = ((u32, u32, u32, u32, u32), Arc<RenderImage>);

thread_local! {
    static GRADIENT: RefCell<Option<Gradient>> = const { RefCell::new(None) };
}

/// A light spot behind the photo with round corners at the top, by `CreateTopBgGradient`.
fn gradient(width: u32, height: u32, scale: f32, own: Backdrop) -> Arc<RenderImage> {
    let center = own.center.unwrap_or(own.edge);
    let key = (width, height, scale.to_bits(), own.edge, center);
    GRADIENT.with_borrow_mut(|known| {
        if let Some((_, image)) = known.as_ref().filter(|(old, _)| *old == key) {
            return image.clone();
        }
        let part = |color: u32| [color, color >> 8, color >> 16].map(|part| (part & 255) as f32);
        let (from, to) = (part(center), part(own.edge));
        let full = FULL * scale;
        // The whole picture stands in the middle of a low bar.
        let shift = (full - height as f32) / 2.;
        let middle = (width as f32 / 2., full / 2. - st::infoProfileTopBarPhotoBgShift * scale);
        let radius = st::boxRadius * scale;
        let picture = image::RgbaImage::from_fn(width, height, |x, y| {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let far = ((x - middle.0).powi(2) + (y + shift - middle.1).powi(2)).sqrt() / (full / 2.);
            let far = far.min(1.);
            let own: [f32; 3] = std::array::from_fn(|i| between(from[i], to[i], far));
            let alpha = widgets::corner_cover(x, y, width as f32, height as f32 + radius, radius);
            image::Rgba([own[0] as u8, own[1] as u8, own[2] as u8, (alpha * 255.) as u8])
        });
        let image = Arc::new(RenderImage::new([image::Frame::new(picture)]));
        if let Some((_, old)) = known.replace((key, image.clone())) {
            widgets::bury(old);
        }
        image
    })
}

/// Places, sizes and times of the emoji around the photo, by `GenerateAnimatedPattern`.
fn pattern_points((ax, ay): (f32, f32), side: f32) -> [(f32, f32, f32, f32, f32); 18] {
    let [p24, p16, p8, p12, p48, p96] = [24., 16., 8., 12., 48., 96.].map(|size: f32| size * 0.8);
    let (cx, cy, quarter) = (ax + side / 2., ay + side / 2., side / 4.);
    let turned = |angle: f32| angle.to_radians().cos();
    let r48 = (p48 + side / 2.) * turned(120.);
    let r16 = (p16 + side / 2.) * turned(160.);
    let (right, bottom) = (ax + side, ay + side);
    [
        (cx, ay - p24, 20., 0.02, 0.42),
        (cx, bottom + p24, 20., 0., 0.32),
        (ax - p16, cy - quarter - p8, 23., 0., 0.4),
        (right + p16, cy - quarter - p8, 18., 0., 0.4),
        (ax - p16, cy + quarter + p8, 24., 0., 0.4),
        (right + p16 - 4., cy + quarter + p8, 24., 0., 0.4),
        (ax - p48, cy, 19., 0.14, 0.6),
        (right + p48, cy, 19., 0.16, 0.64),
        (cx + r48, ay - p48 + p12, 17., 0.14, 0.7),
        (cx - r48, ay - p48 + p12, 17., 0.14, 0.9),
        (cx + r48, bottom + p48 - p12, 20., 0.2, 0.75),
        (cx - r48, bottom + p48 - p12, 20., 0.2, 0.85),
        (ax - p48 - p8, cy + r16, 20., 0.09, 0.45),
        (right + p48 + p8, cy + r16, 19., 0.09, 0.45),
        (ax - p48 - p8, cy - r16, 21., 0.09, 0.45),
        (right + p48 + p8, cy - r16, 18., 0.11, 0.45),
        (ax - p96, cy, 19., 0.14, 0.75),
        (right + p96, cy, 19., 0.2, 0.8),
    ]
}

/// By `TopBar::paintAnimatedPattern`.
fn pattern(id: i64, photo: (f32, f32), side: f32, progress: f32, fg: Rgba) -> Vec<Div> {
    const SMALLEST: f32 = 8.;
    let (cx, cy) = (photo.0 + side / 2., photo.1 + side / 2.);
    let points = pattern_points(photo, side).into_iter().filter_map(|(x, y, own, start, end)| {
        let shown = 1. - ((1. - progress - start) / (end - start)).clamp(0., 1.);
        if shown <= 0. {
            return None;
        }
        let y = y - 12. * (1. - progress);
        let (x, y) = (between(cx, x, shown), between(cy, y, shown));
        let half = between(SMALLEST, own / 2., shown);
        let side_now = st::emojiSize * half / (own / 2.);
        let far = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        let low = photo.1 + side + SMALLEST;
        let bottom = if y > low { 1. - ((y - low) / 56.).clamp(0., 1.) } else { 1. };
        let alpha = progress * (1. - (far / (side * 2.)).clamp(0., 1.)) * 0.5 * bottom * shown * fg.a;
        (alpha > 0.).then(|| {
            div()
                .absolute()
                .left(px(x - side_now / 2.))
                .top(px(y - side_now / 2.))
                .opacity(alpha)
                .child(emoji::silhouette(id, side_now, fg))
        })
    });
    points.collect()
}

fn level_icon(level: i64) -> st::Icon {
    let list = [
        (1, st::level1), (2, st::level2), (3, st::level3), (4, st::level4), (5, st::level5), (6, st::level6),
        (7, st::level7), (8, st::level8), (9, st::level9), (10, st::level10), (20, st::level20), (30, st::level30),
        (40, st::level40), (50, st::level50), (60, st::level60), (70, st::level70), (80, st::level80), (90, st::level90),
    ];
    if level < 0 {
        return st::levelNegative.icon;
    }
    list.iter().rev().find(|(least, _)| *least <= level).map_or(st::level1.icon, |(_, shape)| shape.icon)
}

/// The rating before the status, by `ui/controls/stars_rating.cpp`.
fn rating(level: i64, look: &Look) -> Div {
    let icon = level_icon(level);
    let (width, height) = icon_size(icon);
    let covered = look.edge.filter(|edge| contrast(color(st::windowBgActive), *edge) < 5.5);
    let (shape, text) = match covered {
        Some(edge) => (color(st::windowFgActive), edge),
        None => (color(st::windowBgActive), color(st::levelTextFg)),
    };
    let margin = st::levelMargin;
    div().relative().flex_shrink_0().w(px(width + margin.right - margin.left)).h_full().child(
        div()
            .absolute()
            .left(px(-margin.left))
            .top(px(-margin.top - st::lineWidth))
            .w(px(width))
            .h(px(height))
            .flex()
            .items_center()
            .justify_center()
            .child(div().absolute().inset_0().child(glyph_of(icon, packed(shape))))
            .when(level >= 0, |s| {
                s.child(line(st::levelStyle.font).relative().text_color(text).child(level.to_string()))
            }),
    )
}

/// Rings of active stories around the photo.
fn story_ring((count, fresh): (usize, usize), side: f32, edge: Option<Rgba>) -> impl IntoElement {
    let (new, old) = match edge.map(|edge| mix(edge, WHITE, 0.5)) {
        Some(own) => (own, faded(own, 0.5)),
        None => (color(st::groupCallLive1), color(st::dialogsUnreadBgMuted)),
    };
    let radius = unscaled(userpic_radius(side)) + 5.;
    let out = side / 2. + 5.;
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let count = count.min(50);
            let center = bounds.center();
            // As in the original, only circles are cut into parts.
            let round = radius >= out - 0.5;
            let parts = if round { count } else { 1 };
            let gap = if parts > 1 { (160. / 5760_f32).min(1. / (parts as f32 * 1.1)) } else { 0. };
            let length = 1. / parts as f32 - gap;
            for i in 0..parts {
                // The newest one is the first from the top.
                let own = i < fresh;
                let from = gap / 2. + i as f32 * (length + gap);
                let mut path = gpui::PathBuilder::stroke(px(if own { 3. } else { 1.5 }));
                let steps = (length * 120.).ceil().max(8.) as usize;
                for step in 0..=steps {
                    let angle = (from + length * step as f32 / steps as f32) * std::f32::consts::TAU;
                    let (x, y) = (angle.sin(), -angle.cos());
                    let far = if round {
                        out
                    } else {
                        // The way to the edge of a square with round corners.
                        let (mut near, mut far) = (0., out * 1.5);
                        for _ in 0..16 {
                            let middle: f32 = (near + far) / 2.;
                            let (dx, dy) = ((x * middle).abs() - (out - radius), (y * middle).abs() - (out - radius));
                            let inside = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) <= radius;
                            if inside { near = middle } else { far = middle }
                        }
                        near
                    };
                    let to = center + point(px(x * far), px(y * far));
                    if step == 0 { path.move_to(to) } else { path.line_to(to) }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, if own { new } else { old });
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// Notes at the right of the card with music, by `DrawNowPlayingPattern`.
fn notes(fg: Rgba, part: f32) -> impl IntoElement {
    const STAMPS: [[f32; 5]; 5] = [
        [0.58, 0.24, 0.72, -16., 0.11],
        [0.72, 0.74, 0.85, 14., 0.13],
        [0.84, 0.22, 0.92, -10., 0.15],
        [0.94, 0.66, 0.78, 18., 0.12],
        [0.64, 0.52, 0.62, -8., 0.08],
    ];
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            for [rx, ry, scale, angle, alpha] in STAMPS {
                let place = bounds.origin + point(bounds.size.width * rx, bounds.size.height * ry);
                let (sin, cos) = angle.to_radians().sin_cos();
                let oval = |cx: f32, cy: f32| -> Vec<(f32, f32)> {
                    let turn = |i: usize| (i as f32 / 20. * std::f32::consts::TAU).sin_cos();
                    (0..20).map(|i| (cx + 3.4 * turn(i).1, cy + 2.5 * turn(i).0)).collect()
                };
                let shapes = [
                    oval(-5.5, 5.5),
                    oval(4.5, 3.8),
                    vec![(-3.1, -4.1), (-1.1, -4.5), (-1.1, 5.5), (-3.1, 5.5)],
                    vec![(6.9, -6.), (8.9, -6.4), (8.9, 3.8), (6.9, 3.8)],
                    vec![(-3.1, -7.5), (8.9, -9.8), (8.9, -6.4), (-3.1, -4.1)],
                ];
                for shape in shapes {
                    let mut path = gpui::PathBuilder::fill();
                    for (i, (x, y)) in shape.into_iter().enumerate() {
                        let (x, y) = (x * scale, y * scale);
                        let to = place + point(px(x * cos - y * sin), px(x * sin + y * cos));
                        if i == 0 { path.move_to(to) } else { path.line_to(to) }
                    }
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, faded(fg, alpha * part));
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The triangle of the card, two lines while it plays.
fn play_mark(playing: bool, side: f32, fg: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let unit = side / 40.;
            let center = bounds.center();
            let at = |x: f32, y: f32| center + point(px(x * unit), px(y * unit));
            if playing {
                for x in [-5.75, 5.75] {
                    let bar = Bounds::new(at(x - 1.75, -8.25), size(px(3.5 * unit), px(16.5 * unit)));
                    window.paint_quad(gpui::fill(bar, fg).corner_radii(px(1.25 * unit)));
                }
                return;
            }
            let mut inside = gpui::PathBuilder::fill();
            let mut around = gpui::PathBuilder::stroke(px(2.5 * unit));
            for path in [&mut inside, &mut around] {
                path.move_to(at(-4.5, -7.));
                path.line_to(at(7., 0.));
                path.line_to(at(-4.5, 7.));
                path.close();
            }
            for path in [inside, around].into_iter().filter_map(|path| path.build().ok()) {
                window.paint_path(path, fg);
            }
        },
    )
    .size_full()
}

fn tabs_height() -> f32 {
    let (margin, padding) = (st::giftBoxTabsMargin, st::giftBoxTabPadding);
    margin.top + padding.top + height(st::giftBoxTabStyle.font) + padding.bottom + margin.bottom
}

/// A picture of a story as a high tile.
pub(super) fn portrait(width: f32) -> f32 {
    (width.min(2. * st::overviewPhotoMinSize) * 1.46).round()
}

/// How many tiles are in a row, their width and the place of the first one.
pub(super) fn grid(width: f32) -> (usize, f32, f32) {
    let skip = st::infoMediaSkip;
    let count = ((width - 2. * st::infoMediaLeft + skip) / (st::infoMediaMinGridSize + skip)).floor().max(1.);
    let own = ((width - 2. * st::infoMediaLeft + skip) / count).floor() - skip;
    (count as usize, own, ((width - (own + skip) * count + skip) / 2.).floor())
}

/// How old somebody is, nothing when the year is not known.
fn age((date, month, year): (i64, i64, i64), today: &str) -> Option<i64> {
    let mut parts = today.split('.').map(|part| part.parse::<i64>().ok());
    let (now_day, now_month, now_year) = (parts.next()??, parts.next()??, parts.next()??);
    let age = now_year - year - i64::from((now_month, now_day) < (month, date));
    (year > 0 && (year, month, date) < (now_year, now_month, now_day)).then_some(age)
}

pub(super) fn data_center(center: u8) -> String {
    let city = match center {
        1 | 3 => "Miami FL, USA",
        2 | 4 => "Amsterdam, NL",
        _ => "Singapore, SG",
    };
    format!("DC{center}, {city}")
}

/// A picture for a photo of the profile: a square from the middle.
fn prepare_photo(from: &std::path::Path) -> Option<std::path::PathBuf> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::open(from).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = reader.orientation().ok()?;
    let mut picture = image::DynamicImage::from_decoder(reader).ok()?;
    picture.apply_orientation(turned);
    let side = picture.width().min(picture.height());
    let picture = picture.crop_imm((picture.width() - side) / 2, (picture.height() - side) / 2, side, side);
    let picture = if side > 1280 {
        picture.resize_exact(1280, 1280, image::imageops::FilterType::Lanczos3)
    } else {
        picture
    };
    let to = std::env::temp_dir().join(format!("komarugram-photo-{}.jpg", std::process::id()));
    let file = std::fs::File::create(&to).ok()?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, 87).encode_image(&picture.into_rgb8()).ok()?;
    Some(to)
}

impl LiveWindow {
    pub(super) fn open_my_profile(&mut self, cx: &mut Context<Self>) {
        self.menu = false;
        self.mine_scroll = Default::default();
        (self.mine.card, self.mine.menu, self.mine.picking) = (None, None, None);
        self.session.open_mine();
        self.refresh(cx);
    }

    pub(super) fn close_my_profile(&mut self, cx: &mut Context<Self>) {
        self.drop_story(cx);
        (self.mine.menu, self.mine.picking) = (None, None);
        self.session.close_mine();
        self.refresh(cx);
    }

    /// Closes what is on top, then the page and then the profile.
    pub(super) fn my_profile_back(&mut self, cx: &mut Context<Self>) {
        if self.mine.menu.take().is_some() {
            cx.notify();
        } else if matches!(self.mine.card, Some(Card::Story(_))) {
            self.drop_story(cx);
        } else if self.mine.card.take().is_some() {
            cx.notify();
        } else if self.session.gifts.open {
            self.mine_scroll = Default::default();
            self.session.close_gifts();
            self.refresh(cx);
        } else if let Some(picking) = self.mine.picking.take() {
            self.show_stories(Shelf::Album(picking.album), cx);
        } else if self.session.mine.shelf == Shelf::Archive {
            self.show_stories(Shelf::Saved, cx);
        } else {
            self.close_my_profile(cx);
        }
    }

    fn show_stories(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        if [shelf, self.session.mine.shelf].contains(&Shelf::Archive) {
            self.mine_scroll = Default::default();
        }
        self.session.show_shelf(shelf);
        self.refresh(cx);
    }

    /// Asks for older stories near the end.
    pub(super) fn watch_stories(&mut self, cx: &mut Context<Self>) {
        let (mine, gifts) = (&self.session.mine, &self.session.gifts);
        let (loading, end) = if gifts.open { (gifts.loading, gifts.end) } else { (mine.loading, mine.end) };
        if !mine.open || loading || end {
            return;
        }
        let left = self.mine_scroll.max_offset().height + self.mine_scroll.offset().y;
        if left < px(600.) {
            if self.session.gifts.open {
                self.session.more_gifts();
            } else {
                self.session.more_stories();
            }
            self.flush_requests(cx);
        }
    }

    fn edit_my_profile(&mut self, cx: &mut Context<Self>) {
        self.close_my_profile(cx);
        self.open_settings(cx);
        self.show_section(Section::Profile, cx);
    }

    fn choose_my_photo(&mut self, cx: &mut Context<Self>) {
        if self.connection.is_none() {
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
            let ready = cx.background_executor().spawn(async move { prepare_photo(&from) }).await;
            let _ = view.update(cx, |v, cx| {
                let p = v.preferences;
                let Some(path) = ready else {
                    let text = p.text("Не удалось открыть это фото.", "Could not open this photo.");
                    return v.show_toast(text, cx);
                };
                v.ask(
                    p.text(
                        "Поставить это фото в профиль? Возьму квадрат из середины.",
                        "Use this photo for your profile? It will be cropped to a square.",
                    ),
                    p.text("Поставить", "Set"),
                    move |v, cx| {
                        v.session.set_photo(&path.to_string_lossy());
                        v.show_toast(v.preferences.text("Загружаю фото…", "Uploading the photo…"), cx);
                        v.refresh(cx);
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    fn click_my_photo(&mut self, cx: &mut Context<Self>) {
        let mine = &self.session.mine;
        if let Some(row) = mine.active.len().checked_sub(mine.fresh.1.max(1)).and_then(|i| mine.active.get(i)) {
            let (rows, id) = (mine.active.clone(), row.id);
            self.session.open_story(&rows, id);
        } else if let Some(photo) = mine.photo.clone() {
            self.session.open_media(photo);
        }
        self.refresh(cx);
    }

    fn open_from(&mut self, active: bool, id: i64, cx: &mut Context<Self>) {
        let mine = &self.session.mine;
        let rows = if active { mine.active.clone() } else { mine.stories.clone() };
        self.session.open_story(&rows, id);
        self.refresh(cx);
    }

    fn play_my_music(&mut self, track: Media, cx: &mut Context<Self>) {
        if self.session.attachments.active.as_ref().is_some_and(|active| active.id == track.id) {
            if self.viewer.has_player() {
                self.viewer.toggle();
                cx.notify();
            }
            return;
        }
        self.viewer.clear(cx);
        self.session.open_media(track);
        self.refresh(cx);
    }

    fn album_form(&mut self, id: Option<i64>, now: String, cx: &mut Context<Self>) {
        const LONGEST: usize = 12;
        let p = self.preferences;
        let (title, button) = match id {
            Some(_) => (p.text("Название альбома", "Edit Name"), p.text("Сохранить", "Save")),
            None => (p.text("Новый альбом", "Create a New Album"), p.text("Создать", "Create")),
        };
        let popup = Popup {
            title: title.into(),
            body: Body::Form {
                labels: vec![p.text("Название, до 12 символов", "Title, up to 12 characters").into()],
                values: vec![now],
                active: 0,
                secret: false,
            },
            ok: Some((
                button.into(),
                Rc::new(move |v, answer, _| {
                    let name = answer.values[0].trim();
                    let suits = !name.is_empty() && name.encode_utf16().count() <= LONGEST;
                    if suits {
                        match id {
                            Some(id) => v.session.rename_album(id, name),
                            None => v.session.new_album(name),
                        }
                    }
                    suits
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    /// Shows all the stories to choose what is in the album.
    fn pick_stories(&mut self, album: i64, cx: &mut Context<Self>) {
        let mine = &self.session.mine;
        let had: BTreeSet<i64> = if mine.shelf == Shelf::Album(album) {
            mine.stories.iter().map(|row| row.id).collect()
        } else {
            BTreeSet::new()
        };
        self.mine.picking = Some(Picking { album, chosen: had.clone(), had });
        self.show_stories(Shelf::Archive, cx);
    }

    fn finish_picking(&mut self, cx: &mut Context<Self>) {
        let Some(Picking { album, had, chosen }) = self.mine.picking.take() else { return };
        let added = chosen.difference(&had).copied().collect();
        let removed = had.difference(&chosen).copied().collect();
        self.session.fill_album(album, added, removed);
        self.show_stories(Shelf::Album(album), cx);
    }

    pub(super) fn copy(&mut self, text: String, done: [&'static str; 2], cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.show_toast(self.preferences.text(done[0], done[1]), cx);
    }

    fn head_photo(&self, head: &Head, side: f32, whole: bool) -> Div {
        let base = empty_userpic(&head.name, side);
        let Some(photo) = &head.own.photo else {
            return base.child(div().absolute().inset_0().child(self.userpic(head.peer, side)));
        };
        let radius = unscaled(userpic_radius(side));
        let small = photo.thumb.unwrap_or(photo.id);
        base.child(div().absolute().inset_0().child(self.viewer.picture(small, photo.mini.clone(), [radius; 4], false)))
            .children(whole.then(|| self.viewer.sharp(photo, (side, side), [radius; 4])).flatten())
            .children(head.own.moving.as_ref().and_then(|media| self.viewer.looped(media, [radius; 4], self.preferences)))
    }

    fn my_top_bar(&self, height: f32, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let mine = &self.session.mine;
        let me = self.session.my_user();
        let connected = matches!(self.session.connection, "" | "В сети");
        let act = |id, icon, text, press: Press| Action { id, icon, text, pale: false, press };
        let mut actions = vec![act(
            "set-photo",
            st::infoProfileTopBarActionSetPhoto,
            p.text("Сменить фото", "Set Photo"),
            Rc::new(|v, _, _, cx| v.choose_my_photo(cx)),
        )];
        if mine.can_post {
            let text = p.text("Новая история", "Add Story");
            actions.push(act("add-story", st::infoProfileTopBarActionStory, text, Rc::new(|v, _, _, cx| v.choose_story(cx))));
        }
        let text = p.text("Изменить", "Edit Info");
        actions.push(act("edit-info", st::infoProfileTopBarActionEditInfo, text, Rc::new(|v, _, _, cx| v.edit_my_profile(cx))));
        let status = if connected { p.text("в сети", "online") } else { p.text("подключение…", "connecting…") };
        self.head_bar(Head {
            own: mine,
            peer: Peer::User(me),
            badge: Some(me),
            name: self.session.my_name().to_owned(),
            status: (status.to_owned(), true),
            width: self.mine_width.get(),
            height,
            layer: true,
            back: None,
            close: Rc::new(|v, _, _, cx| v.close_my_profile(cx)),
            photo: Rc::new(|v, _, _, cx| v.click_my_photo(cx)),
            actions,
        }, cx)
    }

    pub(super) fn head_bar(&self, head: Head, cx: &mut Context<Self>) -> Div {
        let height = head.height;
        let mine = head.own;
        let own = self.session.backdrop_of(mine, st::Theme::current().dark());
        let mut look = Look::new(own);
        let active = color(st::windowActiveTextFg);
        if !head.status.1 && look.status == active {
            look.status = color(st::windowSubTextFg);
        }
        let progress = ((height - MIDDLE) / (FULL - MIDDLE)).clamp(0., 1.);
        let bar = st::infoTopBar;
        let [back_button, close] = if head.layer {
            [st::infoLayerTopBarBlackBack, st::infoLayerTopBarBlackClose]
        } else {
            [st::infoTopBarBlackBack, st::infoTopBarBlackClose]
        };
        let most_left = |own: f32| if head.back.is_some() { back_button.width } else { own };

        let side = between(st::infoProfileTopBarPhotoSize / 4., st::infoProfileTopBarPhotoSize, progress);
        let photo_top = between(-st::infoProfileTopBarPhotoSize / 4., st::infoProfileTopBarPhotoTop, progress);
        let width = head.width;
        let photo_left = (width - side) / 2.;

        // A line that goes from the left side to the middle.
        let row = |top: f32, left: f32| {
            let mut before = div();
            before.style().flex_grow = Some(progress);
            let mut after = div();
            after.style().flex_grow = Some(2. - progress);
            let base = div()
                .absolute()
                .top(px(top))
                .left(px(between(left, st::boxRowPadding.left, progress)))
                .right(px(between(close.width, st::boxRowPadding.right, progress)))
                .flex();
            (base.child(before), after)
        };
        let (title, title_end) =
            row(between(bar.titleWithSubtitlePosition.y, st::infoProfileTopBarTitleTop, progress), most_left(bar.titleWithSubtitlePosition.x));
        let status_mark = self.status_mark(head.peer, super::original::Look::Usual);
        let title = title
            .child(
                line(bar.title.style.font)
                    .flex()
                    .min_w_0()
                    .text_color(look.title)
                    .child(self.badges.name_with("mine-name", &head.name, head.badge, status_mark)),
            )
            .child(title_end);
        let (status, status_end) =
            row(between(bar.subtitlePosition.y, st::infoProfileTopBarStatusTop, progress), most_left(bar.subtitlePosition.x));
        let status = status
            .children(mine.level.map(|level| {
                // It leaves its place to the status in a low bar.
                let part = (progress / 0.15).min(1.);
                let icon = icon_size(level_icon(level)).0;
                rating(level, &look)
                    .w(px((icon + st::levelMargin.right - st::levelMargin.left) * part))
                    .opacity(progress)
            }))
            .child(
                line(st::infoProfileStatus.style.font)
                    .flex()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(look.status)
                    .child(head.status.0.clone()),
            )
            .child(status_end);

        let ratio = height / MIDDLE;
        let full = st::infoProfileTopBarActionButtonSize;
        let tall = if ratio >= 1. { full } else { (full * (ratio - 0.5) / 0.5).max(0.) };
        let padding = st::infoProfileTopBarActionButtonsPadding;
        let part = tall / full;
        let shadow = look.edge.is_none() && !st::Theme::current().dark();
        let button = |id: &'static str, icon: st::Icon, text: &'static str, pale: bool| {
            let shown = ((part - 0.4) / 0.6).clamp(0., 1.);
            let over = faded(look.icons, st::infoProfileTopBarBackdropRippleOpacity as f32);
            let font = st::infoProfileTopBarActionButtonFont;
            div()
                .id(id)
                .group(id)
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(st::boxRadius))
                .overflow_hidden()
                .cursor_pointer()
                .bg(look.button)
                .when(shadow, |s| {
                    s.shadow(vec![gpui::BoxShadow {
                        color: gpui::Hsla::from(faded(BLACK, 0.25)),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(1.),
                        spread_radius: px(0.),
                    }])
                })
                .opacity(part * if pale { st::defaultCheckbox.disabledOpacity as f32 } else { 1. })
                .child(widgets::ripple(("mine", head.layer, id), st::boxRadius, st::shadowFg))
                .when(look.edge.is_some(), |s| {
                    s.child(div().absolute().inset_0().rounded(px(st::boxRadius)).group_hover(id, |s| s.bg(over)))
                })
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(st::infoProfileTopBarActionButtonIconTop))
                        .flex()
                        .justify_center()
                        .opacity(shown)
                        .child(glyph_of(icon, packed(look.icons))),
                )
                .child(
                    line(font)
                        .absolute()
                        .left(px(st::infoProfileTopBarActionButtonTextPadding))
                        .right(px(st::infoProfileTopBarActionButtonTextPadding))
                        .top(px(st::infoProfileTopBarActionButtonTextTop))
                        .flex()
                        .justify_center()
                        .text_color(look.icons)
                        .child(text),
                )
        };
        let actions = div()
            .absolute()
            .left(px(padding.left))
            .right(px(padding.right))
            .bottom(px(padding.bottom))
            .h(px(tall))
            .flex()
            .gap(px(st::infoProfileTopBarActionButtonsSpace))
            .children(head.actions.iter().map(|own| {
                let press = own.press.clone();
                button(own.id, own.icon, own.text, own.pale)
                    .on_click(cx.listener(move |v, event, window, cx| press(v, event, window, cx)))
            }));
        let ring = (mine.fresh.0 > 0).then(|| story_ring(mine.fresh, side, look.edge));
        let back = own.filter(|own| own.center.is_some()).map(|own| {
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let scale = window.scale_factor();
                    let real = |side: Pixels| (f32::from(side) * scale).round().max(1.) as u32;
                    let image = gradient(real(bounds.size.width), real(bounds.size.height), scale * ui_scale(), own);
                    let _ = window.paint_image(bounds, Default::default(), image, 0, false);
                },
            )
            .absolute()
            .inset_0()
        });
        let stars = mine.pattern.filter(|_| progress > 0.).map(|id| {
            pattern(id, (photo_left, photo_top), side, progress, look.pattern)
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(height))
            .overflow_hidden()
            .when(head.layer, |s| s.rounded_t(px(st::boxRadius)))
            .when(back.is_none(), |s| s.bg(look.edge.unwrap_or(color(st::boxDividerBg))))
            .children(back)
            .children(stars.into_iter().flatten())
            .child(
                div()
                    .id("mine-photo")
                    .absolute()
                    .left(px(photo_left))
                    .top(px(photo_top))
                    .size(px(side))
                    .cursor_pointer()
                    .child(self.head_photo(&head, side, progress >= 1.))
                    .children(ring.filter(|_| progress > RING_END).map(|ring| {
                        let part = ((progress - RING_END) / (1. - RING_END)).clamp(0., 1.);
                        div().absolute().inset_0().opacity(part).child(ring)
                    }))
                    .on_click({
                        let press = head.photo.clone();
                        cx.listener(move |v, event, window, cx| press(v, event, window, cx))
                    }),
            )
            .child(title)
            .child(status)
            .child(actions)
            .child(
                div().absolute().top_0().right_0().child(
                    icon_button_of("mine-close", close, packed(look.icons)).on_click({
                        let press = head.close.clone();
                        cx.listener(move |v, event, window, cx| press(v, event, window, cx))
                    }),
                ),
            )
            .children(head.back.clone().map(|press| {
                div().absolute().top_0().left_0().child(
                    icon_button_of("mine-back", back_button, packed(look.icons))
                        .on_click(cx.listener(move |v, event, window, cx| press(v, event, window, cx))),
                )
            }))
    }

    /// The card with music, by `AyuMusicButton`.
    pub(super) fn music_card(&self, mine: &Mine, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let track = mine.audio.clone()?;
        let edge = self.session.backdrop_of(mine, st::Theme::current().dark()).map(|own| rgb_of(own.edge));
        let own = width - st::boxRowPadding.left - st::boxRowPadding.right;
        let [pad, cover, round] = match own {
            ..300. => [10., 48., 32.],
            420.0.. => [14., 64., 40.],
            _ => [12., 56., 36.],
        };
        let dark = lightness(color(st::windowBg)) < 0.5;
        let darker = |color: Rgba| mix(color, BLACK, st::infoProfileTopBarActionButtonBgOpacity as f32);
        let (card, fg, part) = match edge {
            Some(edge) if lightness(edge) >= 180. / 255. => (darker(edge), BLACK, 0.3),
            Some(edge) => (darker(edge), WHITE, 0.42),
            None if dark => (darker(color(st::boxDividerBg)), color(st::windowSubTextFg), 0.28),
            None => (color(st::windowBg), color(st::windowSubTextFg), 0.2),
        };
        let accent = edge.map_or(color(st::windowActiveTextFg), |_| fg);
        let playing = self.session.attachments.active.as_ref().is_some_and(|active| active.id == track.id)
            && self.viewer.has_player()
            && !self.viewer.paused();
        let radius = st::roundRadiusLarge;
        let picture = if track.thumb.is_some() || track.mini.is_some() {
            let small = track.thumb.unwrap_or(-track.id);
            self.viewer.picture(small, track.mini.clone(), [radius; 4], true)
        } else {
            let base = color(st::windowBoldFg);
            let back = if dark { mix(base, BLACK, 0.5) } else { mix(base, WHITE, 0.33) };
            div().size_full().rounded(px(radius)).bg(back).child(
                gpui::img(NO_COVER.clone()).size_full().rounded(px(radius)),
            )
        };
        let text = |font: st::Font, fg: st::Color, text: String| {
            line(font).flex().text_color(color(fg)).child(elided(text))
        };
        let [performer, title] = mine.song.clone();
        let gap = 2.;
        Some(
            div()
                .flex_shrink_0()
                .bg(edge.unwrap_or(color(st::boxDividerBg)))
                .pl(px(st::boxRowPadding.left))
                .pr(px(st::boxRowPadding.right))
                .py(px((st::infoProfileSkip / 2.).floor()))
                .child(
                    div()
                        .id("mine-music")
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(pad))
                        .p(px(pad))
                        .rounded(px(radius))
                        .overflow_hidden()
                        .cursor_pointer()
                        .bg(card)
                        .child(widgets::ripple("mine-music", radius, st::infoMusicButtonRipple.color))
                        .child(notes(fg, part))
                        .child(div().flex_shrink_0().size(px(cover)).child(picture))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(gap))
                                .child(text(st::infoMusicButtonTitle.style.font, st::infoMusicButtonTitle.textFg, title))
                                .when(!performer.is_empty(), |s| {
                                    let own = st::infoMusicButtonPerformer;
                                    s.child(text(own.style.font, own.textFg, performer))
                                })
                                .child(text(
                                    st::infoMusicButtonPerformer.style.font,
                                    st::infoMusicButtonPerformer.textFg,
                                    "Telegram".into(),
                                )),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .size(px(round))
                                .rounded_full()
                                .bg(faded(accent, 0.14))
                                .child(play_mark(playing, round, accent)),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.play_my_music(track.clone(), cx))),
                ),
        )
    }

    /// A text with what it is under it, by `CreateTextWithLabel`.
    pub(super) fn detail(&self, id: &'static str, text: impl IntoElement, label: impl IntoElement, right: Option<AnyElement>) -> gpui::Stateful<Div> {
        let padding = st::infoProfileLabeledPadding;
        let style = st::infoLabeled.style;
        div()
            .id(id)
            .relative()
            .flex_shrink_0()
            .pl(px(padding.left))
            .pr(px(padding.right))
            .pt(px(padding.top))
            .pb(px(padding.bottom))
            .text_size(px(real_size(style.font.size)))
            .line_height(px(style.lineHeight))
            .text_color(color(st::infoLabeled.textFg))
            .child(div().min_h(px(style.lineHeight)).when(right.is_some(), |s| s.mr(px(st::infoProfileLabeledButtonQr.width))).child(text))
            .child(
                div()
                    .mt(px(st::infoLabelSkip))
                    .h(px(style.lineHeight))
                    .flex()
                    .text_color(color(st::infoLabel.textFg))
                    .child(label),
            )
            .children(right.map(|right| {
                div()
                    .absolute()
                    .right(px(padding.right + st::infoProfileLabeledButtonQrRightSkip))
                    .top(px(padding.top))
                    .bottom(px(padding.bottom))
                    .flex()
                    .items_center()
                    .child(right)
            }))
    }

    fn my_details(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let mine = &self.session.mine;
        let mut list = vec![];
        if let Some(about) = &mine.about {
            let text = self.message_text(about, message::PAPER, 0., cx.weak_entity(), window);
            list.push(self.detail("mine-about", text, p.text("О себе", "Bio"), None).into_any_element());
        }
        list.extend(self.names_line(&mine.usernames, false, |v, cx| v.show_my_code(cx), cx));
        if let Some(date) = self.session.account.me.birthday {
            list.push(self.birthday_line(date));
        }
        list.extend(self.id_line(self.session.my_user(), mine.center, cx));
        list
    }

    /// Links to a user or to a chat with the button of the code.
    pub(super) fn names_line(
        &self,
        names: &[String],
        chat: bool,
        code: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.preferences;
        let shown = |name: &str| if chat { format!("t.me/{name}") } else { format!("@{name}") };
            let name = names.first()?;
            let view = cx.weak_entity();
            let copy = |name: &str| {
                let (link, view) = (format!("https://t.me/{name}"), view.clone());
                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                    let done = ["Ссылка скопирована в буфер обмена.", "Link copied to clipboard."];
                    let _ = view.update(cx, |v, cx| v.copy(link.clone(), done, cx));
                }
            };
            let others = &names[1..];
            let label = if others.is_empty() {
                div().child(if chat { p.text("Ссылка", "Link") } else { p.text("Имя пользователя", "Username") })
            } else {
                let last = others.len() - 1;
                div().flex().overflow_hidden().child(p.text("а также\u{a0}", "also\u{a0}")).children(others.iter().enumerate().map(|(i, name)| {
                    div()
                        .flex()
                        .child(
                            underlined(shown(name))
                                .id(("mine-other", i))
                                .cursor_pointer()
                                .text_color(color(st::windowActiveTextFg))
                                .on_click(copy(name)),
                        )
                        .when(i < last, |s| s.child(",\u{a0}"))
                }))
            };
            let main = div().flex().child(
                underlined(shown(name))
                    .id("mine-link")
                    .cursor_pointer()
                    .text_color(color(st::windowActiveTextFg))
                    .on_click(copy(name)),
            );
            let code = icon_button("mine-qr", st::infoProfileLabeledButtonQr)
                .on_click(cx.listener(move |v, _, _, cx| code(v, cx)))
                .into_any_element();
            Some(self.detail("mine-username", main, label, Some(code)).into_any_element())
    }

    pub(super) fn birthday_line(&self, date: (i64, i64, i64)) -> AnyElement {
        let p = self.preferences;
            let today = day(unix_now());
            let now = today.starts_with(&format!("{:02}.{:02}.", date.0, date.1));
            let years = age(date, &today).map(|age| {
                if p.english {
                    format!(" ({age} year{} old)", if age == 1 { "" } else { "s" })
                } else {
                    format!(" ({})", top_bar::plural(age, ["год", "года", "лет"]))
                }
            });
            let cake = if now { "🎂 " } else { "" };
            let text = format!("{cake}{}{}", settings_account::birthday_text(date, p), years.unwrap_or_default());
            let label = if now { ["День рождения сегодня", "Birthday today"] } else { ["Дата рождения", "Date of birth"] };
            let text = div().flex().child(emoji::elided(&text));
            self.detail("mine-birthday", text, p.text(label[0], label[1]), None).into_any_element()
    }

    pub(super) fn id_line(&self, id: i64, center: Option<u8>, cx: &mut Context<Self>) -> Option<AnyElement> {
            let shown = settings_komaru::peer_id(id, self.preferences)?;
            let label = center.map_or("ID".to_owned(), data_center);
            let text = div().flex().child(
                div()
                    .font_family("Consolas")
                    .text_color(color(st::defaultTextPalette.monoFg))
                    .child(shown.clone()),
            );
            Some(
                self.detail("mine-id", text, label, None)
                    .cursor_pointer()
                    .on_click(cx.listener(move |v, _, _, cx| v.copy(shown.clone(), ["ID скопирован.", "ID copied."], cx)))
                    .into_any_element(),
            )
    }

    pub(super) fn story_button(&self, id: &'static str, icon: st::Icon, text: impl Into<gpui::SharedString>, right: Right) -> gpui::Stateful<Div> {
        let place = st::infoSharedMediaButtonIconPosition;
        let icon = div().absolute().left(px(place.x)).top(px(place.y)).child(glyph(icon));
        row_button(id, st::infoSharedMediaButton, None, text, right).child(icon)
    }

    fn my_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let mine = &self.session.mine;
        let mut list = vec![];
        if mine.gifts > 0 {
            list.push(
                self.story_button("mine-gifts", st::infoIconMediaGifts, p.text("Подарки", "Gifts"), Right::Text(mine.gifts.to_string().into()))
                    .on_click(cx.listener(|v, _, _, cx| v.open_my_gifts(cx)))
                    .into_any_element(),
            );
        }
        if mine.archive > 0 {
            list.push(
                self.story_button(
                    "mine-archive",
                    st::infoIconMediaStoriesArchive,
                    p.text("Архив историй", "Story Archive"),
                    Right::Text(mine.archive.to_string().into()),
                )
                .on_click(cx.listener(|v, _, _, cx| v.show_stories(Shelf::Archive, cx)))
                .into_any_element(),
            );
        }
        if let Some(first) = mine.active.first().map(|row| row.id) {
            let small = st::dialogsStories;
            let shown = mine.active.len().min(3);
            let right = st::settingsButtonRightSkip - small.left - small.photoLeft;
            let faces = mine.active.iter().rev().take(shown).enumerate().rev().map(|(i, row)| {
                div()
                    .absolute()
                    .left(px(small.photoLeft + small.shift * i as f32))
                    .top(px(small.photoTop))
                    .size(px(small.photo))
                    .child(row.media.as_ref().map_or(div(), |media| {
                        let small_file = media.thumb.unwrap_or(-media.id);
                        self.viewer.picture(small_file, media.mini.clone(), [small.photo / 2.; 4], true)
                    }))
            });
            let high = small.photo + 2. * small.photoTop;
            let wide = small.photo + 2. * small.photoLeft + small.shift * (shown - 1) as f32;
            list.push(
                self.story_button("mine-recent", st::infoIconMediaStoriesRecent, p.text("Недавние истории", "Recent Stories"), Right::Nothing)
                    .child(
                        div().absolute().right(px(right)).top_0().bottom_0().flex().items_center().child(
                            div().relative().w(px(wide)).h(px(high)).children(faces),
                        ),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| v.open_from(true, first, cx)))
                    .into_any_element(),
            );
        }
        list
    }

    /// Albums on the band, by `ui/controls/sub_tabs.cpp`.
    fn my_albums(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let mine = &self.session.mine;
        let mut tabs = vec![];
        if !mine.albums.is_empty() {
            tabs.push((Some(Shelf::Saved), p.text("Все истории", "All Stories").to_owned()));
            tabs.extend(mine.albums.iter().map(|(id, name)| (Some(Shelf::Album(*id)), name.clone())));
        }
        if mine.archive > 0 {
            tabs.push((None, p.text("+Новый альбом", "+Add Album").to_owned()));
        }
        if tabs.is_empty() {
            return divider();
        }
        let active = tabs.iter().position(|(own, _)| *own == Some(mine.shelf));
        let shelves: Vec<_> = tabs.iter().map(|(own, _)| *own).collect();
        let menus = shelves.clone();
        let names = tabs.into_iter().map(|(_, name)| name).collect();
        let outer = st::giftBoxPadding.top;
        let list = self.sub_tabs(
            "mine-albums",
            names,
            active,
            cx,
            move |v, i, cx| match shelves[i] {
                Some(own) => v.show_stories(own, cx),
                None => v.album_form(None, String::new(), cx),
            },
            move |v, i, at, cx| {
                if let Some(Shelf::Album(id)) = menus[i] {
                    v.mine.menu = Some((Menu::Album(id), at));
                    cx.notify();
                }
            },
        );
        divider().h(px(2. * outer + tabs_height())).child(div().absolute().left_0().right_0().top(px(outer)).child(list))
    }

    /// A line of tabs, by `ui/controls/sub_tabs.cpp`. `menu` is for the right button.
    pub(super) fn sub_tabs(
        &self,
        id: &'static str,
        names: Vec<String>,
        active: Option<usize>,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
        menu: impl Fn(&mut Self, usize, gpui::Point<Pixels>, &mut Context<Self>) + 'static,
    ) -> Div {
        let tabs = names.into_iter().map(|name| (name, None)).collect();
        self.sub_tabs_with_icons(id, tabs, active, cx, press, menu)
    }

    pub(super) fn sub_tabs_with_icons(
        &self,
        id: &'static str,
        tabs: Vec<(String, Option<Div>)>,
        active: Option<usize>,
        cx: &mut Context<Self>,
        press: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
        menu: impl Fn(&mut Self, usize, gpui::Point<Pixels>, &mut Context<Self>) + 'static,
    ) -> Div {
        let (margin, padding) = (st::giftBoxTabsMargin, st::giftBoxTabPadding);
        let font = st::giftBoxTabStyle.font;
        let (press, menu) = (Rc::new(press), Rc::new(menu));
        div().h(px(tabs_height())).child(
            div()
                .id(id)
                .size_full()
                .flex()
                .items_center()
                .overflow_x_scroll()
                .px(px(margin.left))
                .gap(px(st::giftBoxTabSkip))
                .child(div().flex_1())
                .children(tabs.into_iter().enumerate().map(|(i, (name, icon))| {
                    let on = active == Some(i);
                    let (press, menu) = (press.clone(), menu.clone());
                    div()
                        .id((id, i))
                        .flex_shrink_0()
                        .px(px(padding.left))
                        .py(px(padding.top))
                        .rounded_full()
                        .cursor_pointer()
                        .when(on, |s| s.bg(color(st::giftBoxTabBgActive)))
                        .text_color(color(if on { st::giftBoxTabFgActive } else { st::giftBoxTabFg }))
                        .flex()
                        .items_center()
                        .gap(px(st::giftBoxTabSkip * 2.))
                        .children(icon)
                        .child(line(font).child(name))
                        .on_click(cx.listener(move |v, _, _, cx| press(v, i, cx)))
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |v, event: &gpui::MouseDownEvent, _, cx| menu(v, i, event.position, cx)),
                        )
                }))
                .child(div().flex_1()),
        )
    }

    fn story_tile(&self, row: &Arc<Row>, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let height = portrait(width);
        let id = row.id;
        let Some(media) = row.media.as_ref() else {
            return div().into_any_element();
        };
        let small = media.thumb.unwrap_or(-media.id);
        let video = (media.kind == Kind::Video).then(|| {
            let (margin, padding) = (st::overviewVideoStatusMargin, st::overviewVideoStatusPadding);
            div()
                .absolute()
                .left(px(margin))
                .bottom(px(margin))
                .flex()
                .items_center()
                .gap(px(padding.x))
                .px(px(padding.x))
                .py(px(padding.y))
                .rounded(px(st::overviewVideoStatusRadius))
                .bg(color(st::msgDateImgBg))
                .child(glyph(st::overviewVideoPlay))
                .child(line(st::normalFont).text_color(color(st::msgDateImgFg)).child(message::duration(media.duration)))
        });
        div()
            .id(("mine-story", id as u64))
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .cursor_pointer()
            .bg(color(st::overviewPhotoBg))
            .child(div().absolute().inset_0().child(self.viewer.picture(small, media.mini.clone(), [0.; 4], false)))
            .children(self.viewer.sharp(media, (width, height), [0.; 4]))
            .children(video)
            .when(self.session.mine.pinned.contains(&id), |s| {
                s.child(div().absolute().top_0().right_0().child(glyph(st::storyPinnedIcon)))
            })
            .children(self.mine.picking.as_ref().map(|picking| {
                let style = st::overviewCheck;
                let on = picking.chosen.contains(&id);
                let side = style.size - 2. * style.width;
                div()
                    .absolute()
                    .right(px(st::overviewCheckSkip))
                    .bottom(px(st::overviewCheckSkip))
                    .size(px(side))
                    .rounded_full()
                    .border(px(style.width))
                    .border_color(color(style.border))
                    .bg(color(if on { style.bgActive } else { style.bgInactive }))
                    .when(on, |s| {
                        s.child(div().absolute().left(px(-2. * style.width)).top(px(-2. * style.width)).child(glyph(style.check)))
                    })
            }))
            .on_click(cx.listener(move |v, _, _, cx| {
                let Some(picking) = &mut v.mine.picking else {
                    return v.open_from(false, id, cx);
                };
                if !picking.chosen.remove(&id) {
                    picking.chosen.insert(id);
                }
                cx.notify();
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |v, event: &gpui::MouseDownEvent, _, cx| {
                    if v.mine.picking.is_none() {
                        v.mine.menu = Some((Menu::Story(id), event.position));
                        cx.notify();
                    }
                }),
            )
            .into_any_element()
    }

    /// An album without stories, by `InnerWidget::refreshEmpty`.
    fn empty_album(&self, id: i64, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let button = st::collectionEmptyButton;
        let spaced = |margin: st::Margins| div().flex_shrink_0().px(px(margin.left)).pt(px(margin.top)).pb(px(margin.bottom));
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .child(
                spaced(st::collectionEmptyTitleMargin).child(
                    line(st::collectionEmptyTitle.style.font)
                        .text_color(color(st::collectionEmptyTitle.textFg))
                        .child(p.text("Разложите истории по альбомам", "Organize Your Stories")),
                ),
            )
            .child(
                spaced(st::collectionEmptyTextMargin).child(
                    line(st::collectionEmptyText.style.font)
                        .text_color(color(st::collectionEmptyText.textFg))
                        .child(p.text("В этом альбоме пока пусто.", "Add some of your stories to this album.")),
                ),
            )
            .child(
                spaced(st::collectionEmptyAddMargin).child(
                    div()
                        .id("mine-fill")
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .h(px(button.height))
                        .px(px(-button.width / 2.))
                        .rounded(px(button.radius))
                        .cursor_pointer()
                        .bg(color(button.textBg))
                        .hover(|s| s.bg(color(button.textBgOver)))
                        .text_color(color(button.textFg))
                        .child(widgets::ripple("mine-fill", button.radius, button.ripple.color))
                        .child(glyph(st::collectionAddIcon.icon))
                        .child(line(button.style.font).child(p.text("Добавить истории", "Add Stories")))
                        .on_click(cx.listener(move |v, _, _, cx| v.pick_stories(id, cx))),
                ),
            )
            .into_any_element()
    }

    fn my_stories(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let mine = &self.session.mine;
        if mine.stories.is_empty() {
            return match (mine.known || !mine.loading, mine.shelf) {
                (false, _) => note(p.text("Загрузка…", "Loading…")).into_any_element(),
                (true, Shelf::Album(id)) => self.empty_album(id, cx),
                (true, _) => note(p.text("Здесь будут ваши истории.", "Your stories will be here.")).into_any_element(),
            };
        }
        let (count, own, left) = grid(width);
        let margin = st::infoMediaMargin;
        div()
            .flex_shrink_0()
            .pt(px(margin.top + st::infoMediaSkip))
            .pb(px(margin.bottom))
            .pl(px(left))
            .flex()
            .flex_col()
            .gap(px(st::infoMediaSkip))
            .children(mine.stories.chunks(count).map(|row| {
                div()
                    .flex()
                    .flex_shrink_0()
                    .gap(px(st::infoMediaSkip))
                    .children(row.iter().map(|row| self.story_tile(row, own, cx)))
            }))
            .into_any_element()
    }

    fn page_bar(&self, cx: &mut Context<Self>) -> Div {
        let bar = st::infoLayerTopBar;
        let p = self.preferences;
        let gifts = self.session.gifts.open;
        let title = match (gifts, self.mine.picking.is_some()) {
            (true, _) => p.text("Подарки", "Gifts"),
            (false, true) => p.text("Добавить истории", "Add Stories"),
            (false, false) => p.text("Архив историй", "Story Archive"),
        };
        div()
            .flex()
            .flex_shrink_0()
            .h(px(bar.height))
            .child(icon_button("mine-back", bar.back).on_click(cx.listener(|v, _, _, cx| v.my_profile_back(cx))))
            .child(
                line(bar.title.style.font)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .mt(px(bar.titlePosition.y))
                    .text_color(color(bar.title.textFg))
                    .child(elided(title)),
            )
            .when(gifts, |s| {
                s.child(icon_button("mine-filter", st::infoLayerTopBarMenu).on_click(cx.listener(
                    move |v, _: &gpui::ClickEvent, window, cx| {
                        let right = window.viewport_size().width / 2. + px(v.mine_width.get() / 2. - st::infoLayerTopBarClose.width);
                        let place = settings::Place::new(window);
                        let below = title::title_height(window) + place.top + st::infoLayerTopBarMenuPosition.y;
                        v.mine.menu = Some((Menu::Gifts, point(right, px(below))));
                        cx.notify();
                    },
                )))
            })
            .child(
                icon_button("mine-close", st::infoLayerTopBarClose)
                    .on_click(cx.listener(|v, _, _, cx| v.close_my_profile(cx))),
            )
    }

    /// The button that stands over the end of the stories.
    fn post_button(&self, cx: &mut Context<Self>) -> Option<Div> {
        let mine = &self.session.mine;
        let left = self.mine_scroll.max_offset().height + self.mine_scroll.offset().y;
        let near = left <= px(st::storiesBottomButtonRevealAfter);
        let p = self.preferences;
        // The button of the album is there only while it has something.
        let (text, icon) = match mine.shelf {
            _ if self.session.gifts.open => return None,
            _ if self.mine.picking.is_some() => (p.text("Готово", "Done"), None),
            _ if !near || mine.stories.is_empty() => return None,
            Shelf::Saved if mine.can_post => (p.text("Новая история", "Add Story"), Some(st::storiesAddPostIcon.icon)),
            Shelf::Album(_) => (p.text("Добавить истории", "Add Stories"), Some(st::collectionAddIcon.icon)),
            _ => return None,
        };
        let shelf = mine.shelf;
        let style = st::storiesBottomButton;
        let halo = st::storiesBottomButtonHalo;
        let shadow = st::storiesBottomButtonShadow;
        Some(
            div().absolute().left_0().right_0().bottom(px(st::storiesBottomButtonBottom)).flex().justify_center().child(
                div()
                    .p(px(halo))
                    .rounded_full()
                    .bg(color(st::windowBg))
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::Hsla::from(faded(BLACK, shadow.opacity as f32)),
                        offset: point(px(shadow.offset.x), px(shadow.offset.y)),
                        blur_radius: px(shadow.blurRadius),
                        spread_radius: px(0.),
                    }])
                    .child(
                        div()
                            .id("mine-post")
                            .relative()
                            .flex()
                            .items_center()
                            .gap(px(st::storiesAddPostIcon.padding.right))
                            .h(px(style.height))
                            .px(px(-style.width / 2.))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(color(style.textBg))
                            .hover(|s| s.bg(color(style.textBgOver)))
                            .text_color(color(style.textFg))
                            .child(widgets::ripple("mine-post", style.height / 2., style.ripple.color))
                            .children(icon.map(glyph))
                            .child(line(style.style.font).child(text))
                            .on_click(cx.listener(move |v, _, _, cx| match shelf {
                                _ if v.mine.picking.is_some() => v.finish_picking(cx),
                                Shelf::Album(id) => v.pick_stories(id, cx),
                                _ => v.choose_story(cx),
                            })),
                    ),
            ),
        )
    }

    fn my_menu(&self, cx: &mut Context<Self>) -> Option<Div> {
        type Act = Box<dyn Fn(&mut LiveWindow, &mut Context<LiveWindow>)>;
        let (menu, at) = self.mine.menu?;
        let p = self.preferences;
        let mut items: Vec<(&'static str, st::Icon, &'static str, bool, Act)> = vec![];
        const NOTHING: st::Icon = st::Icon(&[]);
        match menu {
            Menu::Gifts => {
                let filter = self.session.gifts.filter;
                let change = |change: fn(&mut komaru_desktop::telegram::GiftFilter, usize), kind: usize| -> Act {
                    Box::new(move |v, cx| {
                        let mut filter = v.session.gifts.filter;
                        change(&mut filter, kind);
                        v.mine_scroll = Default::default();
                        v.session.filter_gifts(filter, v.session.gifts.collection);
                        v.refresh(cx);
                    })
                };
                let (icon, text) = if filter.by_price {
                    (st::menuIconSchedule, p.text("Сначала новые", "Sort by Date"))
                } else {
                    (st::menuIconEarn, p.text("Сначала дорогие", "Sort by Value"))
                };
                items.push(("gifts-order", icon, text, false, change(|filter, _| filter.by_price = !filter.by_price, 0)));
                let names = [
                    ("gifts-unlimited", p.text("Обычные", "Unlimited")),
                    ("gifts-limited", p.text("Лимитированные", "Limited")),
                    ("gifts-upgradable", p.text("Улучшаемые", "Upgradeable")),
                    ("gifts-unique", p.text("Коллекционные", "Unique")),
                    ("gifts-saved", p.text("Показанные", "Displayed")),
                    ("gifts-hidden", p.text("Скрытые", "Hidden")),
                ];
                for (kind, ((id, name), on)) in names.into_iter().zip(filter.shown()).enumerate() {
                    let icon = if on { st::mediaPlayerMenuCheck } else { NOTHING };
                    items.push((id, icon, name, false, change(|filter, kind| filter.turn(kind), kind)));
                }
            }
            Menu::Album(id) => {
                let name = self.session.mine.albums.iter().find(|(own, _)| *own == id)?.1.clone();
                items.push(("album-fill", st::menuIconStoriesSave, p.text("Добавить истории", "Add Stories"), false, Box::new(move |v, cx| {
                    // What is in the album is known only when it is shown.
                    if v.session.mine.shelf == Shelf::Album(id) && v.session.mine.known {
                        v.pick_stories(id, cx);
                    } else {
                        v.show_stories(Shelf::Album(id), cx);
                    }
                })));
                items.push(("album-name", st::menuIconEdit, p.text("Переименовать", "Edit Name"), false, Box::new(move |v, cx| {
                    v.album_form(Some(id), name.clone(), cx);
                })));
                items.push(("album-delete", st::menuIconDeleteAttention, p.text("Удалить альбом", "Delete Album"), true, Box::new(move |v, cx| {
                    let p = v.preferences;
                    v.confirm(
                        p.text("Удалить этот альбом? Сами истории останутся.", "Are you sure you want to delete this album?"),
                        p.text("Удалить", "Delete"),
                        move |v, cx| {
                            v.session.delete_album(id);
                            v.refresh(cx);
                        },
                        cx,
                    );
                })));
            }
            Menu::Story(id) => {
                let archive = self.session.mine.shelf == Shelf::Archive;
                let (icon, text) = if archive {
                    (st::menuIconStoriesSave, p.text("Показать в профиле", "Post to Profile"))
                } else {
                    (st::menuIconStoriesArchive, p.text("Убрать из профиля", "Remove from Profile"))
                };
                items.push(("story-keep", icon, text, false, Box::new(move |v, cx| {
                    v.session.keep_story(id, archive);
                    let text = if archive {
                        ["История добавлена в профиль.", "Story posted to your profile."]
                    } else {
                        ["История убрана из профиля.", "This story is hidden from your profile."]
                    };
                    v.show_toast(v.preferences.text(text[0], text[1]), cx);
                    v.refresh(cx);
                })));
                items.push(("story-delete", st::menuIconDeleteAttention, p.text("Удалить", "Delete"), true, Box::new(move |v, cx| {
                    let p = v.preferences;
                    v.confirm(
                        p.text("Удалить эту историю? Вернуть её не получится.", "Are you sure you want to delete this story?"),
                        p.text("Удалить", "Delete"),
                        move |v, cx| {
                            v.session.delete_story(id);
                            v.refresh(cx);
                        },
                        cx,
                    );
                })));
            }
        }
        let list = items.into_iter().map(|(id, icon, text, attention, act)| {
            menu_item(id, icon, text, attention).on_click(cx.listener(move |v, _, _, cx| {
                v.mine.menu = None;
                act(v, cx);
                cx.notify();
            }))
        });
        let content = menu_box("mine-menu").children(list);
        let close = cx.listener(|v: &mut Self, _: &gpui::ClickEvent, _, cx| {
            v.mine.menu = None;
            cx.notify();
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().id("mine-menu-fade").occlude().size_full().on_click(close))
                .child(gpui::deferred(
                    gpui::anchored()
                        .position(at)
                        .when(matches!(menu, Menu::Gifts), |s| s.anchor(gpui::Corner::TopRight))
                        .snap_to_window()
                        .child(content),
                )),
        )
    }

    /// A box over the profile, by `LayerStackWidget`.
    pub(super) fn my_card(&self, height: f32, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let card = match self.mine.card.as_ref()? {
            Card::Gift { id, menu } => self.gift_card(id, *menu, height, window, cx)?,
            Card::Story(card) => self.story_card(card, height, cx),
        };
        let gift = matches!(self.mine.card, Some(Card::Gift { .. }));
        Some(
            div().absolute().inset_0().child(
                div()
                    .id("mine-card-fade")
                    .occlude()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(color(st::layerBg))
                    // A new story is not lost by a click beside it.
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if gift {
                            v.mine.card = None;
                            cx.notify();
                        }
                    }))
                    .child(div().id("mine-card-place").on_click(|_, _, cx| cx.stop_propagation()).child(card))
                    .opacity(widgets::shown("mine-card-show", st::boxDuration, widgets::circ)),
            ),
        )
    }

    pub(super) fn my_profile_layer(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.session.mine.open {
            return None;
        }
        let place = settings::Place::new(window);
        self.mine_width.set(place.width);
        let gifts = self.session.gifts.open && self.session.gifts.other.is_none();
        let page = gifts || self.session.mine.shelf == Shelf::Archive;
        let scrolled = unscaled((-self.mine_scroll.offset().y).min(self.mine_scroll.max_offset().height)).max(0.);
        let bar = (FULL - scrolled).clamp(LEAST, FULL);
        let mut rows: Vec<AnyElement> = vec![];
        if gifts {
            rows.extend(self.gifts_page(place.width, window, cx));
        } else if page {
            let padding = st::infoStoriesAboutArchivePadding;
            let text = self.preferences.text(
                "Истории из архива видите только вы, пока не добавите их в профиль.",
                "Only you can see archived stories unless you choose to post them to your profile.",
            );
            let about = settings::divider_text(text)
                .pt(px(padding.top))
                .pb(px(padding.bottom))
                .text_center();
            rows.push(about.into_any_element());
        } else {
            rows.push(settings::gap(FULL));
            rows.extend(self.music_card(&self.session.mine, place.width, cx).map(IntoElement::into_any_element));
            rows.push(settings::gap(st::infoProfileSkip));
            let (details, buttons) = (self.my_details(window, cx), self.my_buttons(cx));
            let both = !details.is_empty() && !buttons.is_empty();
            rows.extend(details);
            if both {
                rows.push(settings::gap(st::infoProfileSkip));
                rows.push(divider().into_any_element());
                rows.push(settings::gap(st::infoProfileSkip));
            }
            rows.extend(buttons);
            rows.push(settings::gap(st::infoProfileSkip));
            rows.push(self.my_albums(cx).into_any_element());
        }
        if !gifts {
            rows.push(self.my_stories(place.width, cx));
        }
        let fits = !place.whole && self.mine_scroll.max_offset().height <= gpui::px(0.);
        let content = div()
            .id("mine-content")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.mine_scroll)
            .children(rows);
        let layer = place
            .layer("mine-layer", fits)
            .when(page, |s| s.child(self.page_bar(cx)))
            .child(content)
            .when(!page, |s| s.child(self.my_top_bar(bar, cx)))
            .child(scrollbar::scrollbar(
                "mine",
                st::defaultScrollArea,
                scrollbar::Scrolled::Handle(self.mine_scroll.clone()),
                if page { 0. } else { bar },
            ))
            .children(self.post_button(cx));
        let card = self.my_card(place.height, window, cx);
        let menu = self.my_menu(cx);
        Some(
            div().absolute().inset_0().child(
                div()
                    .id("mine-fade")
                    .occlude()
                    .size_full()
                    .flex()
                    .justify_center()
                    .items_start()
                    .pt(px(place.top))
                    .bg(color(st::layerBg))
                    .on_click(cx.listener(|v, _, _, cx| v.close_my_profile(cx)))
                    .child(div().id("mine-place").occlude().on_click(|_, _, cx| cx.stop_propagation()).child(layer))
                    .opacity(widgets::shown("mine-show", st::boxDuration, widgets::circ)),
            )
            .children(card)
            .children(menu),
        )
    }
}

pub(super) type Press = Rc<dyn Fn(&mut LiveWindow, &gpui::ClickEvent, &mut Window, &mut Context<LiveWindow>)>;

/// A button in the bar.
pub(super) struct Action {
    pub id: &'static str,
    pub icon: st::Icon,
    pub text: &'static str,
    /// There is no such feature yet.
    pub pale: bool,
    pub press: Press,
}

/// What is shown in the bar over a profile.
pub(super) struct Head<'a> {
    pub own: &'a Mine,
    pub peer: Peer,
    pub badge: Option<i64>,
    pub name: String,
    /// The status and whether it has the color of a link.
    pub status: (String, bool),
    pub width: f32,
    pub height: f32,
    /// It stands over the window and not beside the chat.
    pub layer: bool,
    pub back: Option<Press>,
    pub close: Press,
    pub photo: Press,
    pub actions: Vec<Action>,
}

static NO_COVER: LazyLock<Arc<gpui::Image>> = LazyLock::new(|| {
    let bytes = include_bytes!("../../../../Resources/icons/ayu/nocover.svg");
    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, bytes.to_vec()))
});

/// Checked together with the window.
pub(super) fn check() {
    assert_eq!(grid(st::infoDesiredWidth), (4, 95., 3.));
    assert_eq!(portrait(95.), 139.);
    assert_eq!(age((24, 12, 2000), "26.12.2026"), Some(26));
    assert_eq!(age((27, 12, 2000), "26.12.2026"), Some(25));
    assert_eq!((age((1, 2, 0), "26.12.2026"), age((1, 1, 2030), "26.12.2026")), (None, None));
    assert!(contrast(BLACK, WHITE) > 20.9 && contrast(WHITE, WHITE) == 1.);
    assert!(is_light(WHITE) && !is_light(BLACK));
    assert_eq!(level_icon(15).0[0].path, st::level10.icon.0[0].path);
    assert_eq!(level_icon(300).0[0].path, st::level90.icon.0[0].path);
    for progress in [0., 0.3, 0.7, 1.] {
        assert!(pattern(1, (156., 24.), 80., progress, BLACK).len() <= 18);
    }
}

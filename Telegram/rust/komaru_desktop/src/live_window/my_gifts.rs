//! Gifts of the own profile, by `info/peer_gifts/info_peer_gifts_common.cpp` and
//! `boxes/gift_premium_box.cpp`.

use super::my_profile::{Card, WHITE, mix, packed, rgb_of};
use super::original::*;
use super::popups::{box_button, box_card, menu_box, menu_item};
use super::settings::gap;
use super::visuals::{day, time};
use super::*;
use gpui::{AnyElement, Bounds, Pixels, RenderImage, Rgba, canvas};
use komaru_desktop::playback::Repeat;
use komaru_desktop::telegram::{Backdrop, Gift, Mark, Media, Peer, Presence, Unique};
use komaru_style as st;
use std::cell::RefCell;
use std::collections::HashMap;

type SpotKey = (u32, u32, u32, u32, [u32; 2], bool);

thread_local! {
    static HIDDEN: RefCell<Option<(u32, Arc<RenderImage>)>> = RefCell::default();
    static SPOTS: RefCell<HashMap<SpotKey, Arc<RenderImage>>> = RefCell::default();
    static RIBBONS: RefCell<HashMap<(String, u32, u32), (Arc<gpui::Image>, f32)>> = RefCell::default();
}

/// A light spot in the middle of a card with round corners, all in real pixels.
fn spot(width: u32, height: u32, radius: f32, reach: f32, own: Backdrop, top: bool) -> Arc<RenderImage> {
    let center = own.center.unwrap_or(own.edge);
    let key = (width, height, radius.to_bits(), reach.to_bits(), [own.edge, center], top);
    SPOTS.with_borrow_mut(|known| {
        if known.len() > 80 {
            known.drain().for_each(|(_, image)| widgets::bury(image));
        }
        let image = known.entry(key).or_insert_with(|| {
            let part = |color: u32| [color, color >> 8, color >> 16].map(|part| (part & 255) as f32);
            let (from, to) = (part(center), part(own.edge));
            let (middle, tall) = ((width as f32 / 2., height as f32 / 2.), height as f32 + if top { radius } else { 0. });
            let picture = image::RgbaImage::from_fn(width, height, |x, y| {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let far = ((x - middle.0).hypot(y - middle.1) / reach.max(1.)).min(1.);
                let own: [f32; 3] = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * far);
                let alpha = widgets::corner_cover(x, y, width as f32, tall, radius);
                image::Rgba([own[0] as u8, own[1] as u8, own[2] as u8, (alpha * 255.) as u8])
            });
            Arc::new(RenderImage::new([image::Frame::new(picture)]))
        });
        image.clone()
    })
}

fn backdrop(own: Backdrop, radius: f32, top: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let scale = window.scale_factor();
            let real = |side: Pixels| (f32::from(side) * scale).round().max(1.) as u32;
            let (width, height) = (real(bounds.size.width), real(bounds.size.height));
            let reach = if top { height as f32 / 2. } else { width as f32 / 2. };
            let image = spot(width, height, radius * scale * ui_scale(), reach, own, top);
            let _ = window.paint_image(bounds, Default::default(), image, 0, false);
        },
    )
    .absolute()
    .inset_0()
}

/// Small symbols over the backdrop, by `PatternBgPoints` and `PaintBgPoints`.
fn symbols(id: i64, fg: Rgba, (x, y, width, height): (f32, f32, f32, f32), small: bool) -> Vec<Div> {
    // The place, whether it is large and whether it is seen better.
    const POINTS: [(f32, f32, bool, bool); 18] = [
        (0.5, 0.066, false, false),
        (0.177, 0.168, false, false),
        (0.822, 0.168, false, false),
        (0.37, 0.168, true, true),
        (0.63, 0.168, true, true),
        (0.277, 0.308, false, true),
        (0.723, 0.308, false, true),
        (0.13, 0.42, false, false),
        (0.87, 0.42, false, false),
        (0.27, 0.533, true, true),
        (0.73, 0.533, true, true),
        (0.2, 0.73, false, false),
        (0.8, 0.73, false, false),
        (0.302, 0.825, true, true),
        (0.698, 0.825, true, true),
        (0.5, 0.876, true, false),
        (0.144, 0.936, false, false),
        (0.856, 0.936, false, false),
    ];
    let sizes = if small { [0.45, 0.55] } else { [0.7, 0.85] };
    let points = POINTS.into_iter().map(|(px_part, py_part, large, clear)| {
        let side = st::largeEmojiSize * sizes[usize::from(large)];
        div()
            .absolute()
            .left(px(x + width * px_part - side / 2.))
            .top(px(y + height * py_part - side / 2.))
            .opacity(if clear { 0.3 } else { 0.2 })
            .child(emoji::silhouette(id, side, fg))
    });
    points.collect()
}

/// A band over the right corner of a card, by `ValidateRotatedBadge`. The window
/// can not turn letters, so it is a picture.
fn ribbon(text: &str, back: Rgba, fg: Rgba, width: f32) -> Div {
    let key = (text.to_owned(), packed(back), packed(fg));
    let font = st::giftBoxGiftBadgeFont;
    let (image, side) = RIBBONS.with_borrow_mut(|known| {
        if known.len() > 200 {
            known.clear();
        }
        known
            .entry(key)
            .or_insert_with(|| {
                let tall = height(font);
                let side = (width + tall * 2.).ceil();
                let skip = (width / std::f32::consts::SQRT_2).ceil();
                // The window shows red as blue in such images.
                let hex = |color: Rgba| {
                    let [red, green, blue, _] = packed(color).to_be_bytes();
                    format!("#{blue:02x}{green:02x}{red:02x}")
                };
                let words = text.replace('&', "&amp;").replace('<', "&lt;");
                let source = format!(
                    "<svg xmlns='http://www.w3.org/2000/svg' width='{0}' height='{0}' viewBox='0 0 {side} {side}'>\
                     <g transform='translate({1} 0) rotate(45)'>\
                     <rect x='{2}' y='0' width='{3}' height='{tall}' fill='{4}'/>\
                     <text x='{5}' y='{6}' text-anchor='middle' font-family='{FAMILY}, Segoe UI' font-weight='600' \
                     font-size='{7}' fill='{8}'>{words}</text></g></svg>",
                    side * 3.,
                    side - skip,
                    -5. * width,
                    12. * width,
                    hex(back),
                    width / 2.,
                    ascent(font),
                    real_size(font.size),
                    hex(fg),
                );
                (Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, source.into_bytes())), side)
            })
            .clone()
    });
    div().absolute().top(px(-1.)).right(px(-1.)).size(px(side)).child(gpui::img(image).size_full())
}

fn count_text(count: i64) -> String {
    match count {
        0..10_000 => top_bar::spaced(count),
        10_000..1_000_000 => format!("{}K", count / 1000),
        _ => format!("{}M", count / 1_000_000),
    }
}

/// 5 of a thousand are 0.5%.
fn percent(rarity: i64) -> String {
    if rarity % 10 == 0 { format!("{}%", rarity / 10) } else { format!("{}.{}%", rarity / 10, rarity % 10) }
}

fn hidden_sender(side: f32) -> Div {
    let icon = st::dialogsHiddenAuthorUserpic;
    let size = (side * icon_size(icon).0 / st::defaultDialogRow.photoSize).round();
    let fg = st::windowBgActive.rgba();
    let image = HIDDEN.with_borrow_mut(|cached| {
        if let Some((old, image)) = cached && *old == fg {
            return Some(image.clone());
        }
        let bytes = st::icon_bytes(icon.0.first()?.path, 3)?;
        let mut mask = image::load_from_memory(bytes).ok()?.into_rgba8();
        let [red, green, blue, alpha] = fg.to_be_bytes();
        for pixel in mask.pixels_mut() {
            let [r, g, b, a] = pixel.0.map(u32::from);
            let light = (r + g + b) * a * u32::from(alpha) / (3 * 255 * 255);
            pixel.0 = [blue, green, red, light as u8];
        }
        let image = Arc::new(RenderImage::new([image::Frame::new(mask)]));
        if let Some((_, old)) = cached.replace((fg, image.clone())) {
            widgets::bury(old);
        }
        Some(image)
    });
    dialogs::special_userpic(div().size(px(size)).children(image.map(|img| gpui::img(img).size_full())), side)
}

fn fitted(width: f32, height: f32, side: f32) -> (f32, f32) {
    if width <= 0. || height <= 0. {
        return (side, side);
    }
    let scale = side / width.max(height);
    ((width * scale).round(), (height * scale).round())
}

fn mark_color(image: &RenderImage, fraction: f32) -> Option<Rgba> {
    let size = image.size(0);
    let (w, h) = (size.width.0 as usize, size.height.0 as usize);
    let side = ((w.max(h) as f32 * fraction).round() as usize).max(1);
    let (width, height) = (w.min(side), h.min(side));
    let (x, y) = ((w - width) / 2, (h - height) / 2);
    let bytes = image.as_bytes(0)?;
    let mut sum = [0u64; 4];
    for row in y..y + height {
        let start = (w * row + x) * 4;
        for pixel in bytes[start..start + width * 4].chunks_exact(4) {
            let alpha = u64::from(pixel[3]);
            for i in 0..3 {
                sum[i] += u64::from(pixel[i]) * alpha;
            }
            sum[3] += alpha;
        }
    }
    let channel = |i: usize| sum[i] as f32 / (255. * sum[3] as f32);
    (sum[3] > 0).then(|| Rgba { r: channel(2), g: channel(1), b: channel(0), a: 1. })
}

fn gift_date(date: &str, today: &str, english: bool) -> String {
    const MONTHS: [[&str; 2]; 12] = [
        ["янв", "Jan"], ["фев", "Feb"], ["мар", "Mar"], ["апр", "Apr"],
        ["мая", "May"], ["июн", "Jun"], ["июл", "Jul"], ["авг", "Aug"],
        ["сен", "Sep"], ["окт", "Oct"], ["ноя", "Nov"], ["дек", "Dec"],
    ];
    let mut parts = date.split('.');
    let day = parts.next().unwrap_or_default().trim_start_matches('0');
    let month = parts.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 12);
    let year = parts.next().unwrap_or_default();
    let [ru, en] = MONTHS[month - 1];
    let mut result = if english { format!("{en} {day}") } else { format!("{day} {ru}") };
    if !today.ends_with(year) {
        result.push_str(if english { ", " } else { " " });
        result.push_str(year);
    }
    result
}

fn gift_value(own: &Unique) -> String {
    let amount = own.value;
    match own.currency.as_str() {
        "TON" => format!("~{} TON", amount as f64 / 1e9),
        "XTR" => format!("~⭐ {}", top_bar::spaced(amount)),
        "USD" => format!("~${}.{:02}", amount / 100, amount % 100),
        "EUR" => format!("~{},{:02} €", amount / 100, amount % 100),
        "RUB" => format!("~{},{:02} ₽", amount / 100, amount % 100),
        currency => format!("~{}.{:02} {currency}", amount / 100, amount % 100),
    }
}

fn table_badge(text: String) -> Div {
    let button = st::giveawayGiftCodeTable.smallButton;
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .h(px(button.height))
        .px(px(-button.width / 2.))
        .rounded(px(button.radius))
        .bg(color(button.textBg))
        .text_color(color(button.textFg))
        .child(line(button.style.font).text_size(px(button.style.font.size)).child(text))
}

/// How many gifts are in a row, their width and the place of the first one.
fn grid(width: f32, count: usize) -> (usize, f32, f32) {
    let (padding, skip) = (st::giftBoxPadding, st::giftBoxGiftSkip.x);
    let least = ((st::boxWideWidth - padding.left - padding.right - 2. * skip) / 3.).floor();
    let place = width - padding.left - padding.right;
    let row = ((place + skip) / (least + skip)).floor().min(count.max(1) as f32).max(1.);
    let own = (((place + skip) / row).floor() - skip).min(2. * least);
    let full = row * (own + skip) - skip;
    (row as usize, own, padding.left + ((place - full) / 2.).floor())
}

impl LiveWindow {
    pub(super) fn open_my_gifts(&mut self, cx: &mut Context<Self>) {
        self.mine_scroll = Default::default();
        self.session.open_gifts();
        self.refresh(cx);
    }

    fn gift_picture(&self, media: &Media, side: f32) -> Div {
        let id = media.thumb.unwrap_or(-media.id);
        let (w, h) = self.viewer.image(id).filter(|_| !media.lottie).map_or((media.width as f32, media.height as f32), |image| {
            let size = image.size(0);
            (size.width.0 as f32, size.height.0 as f32)
        });
        let (w, h) = fitted(w, h, side);
        div().flex_shrink_0().size(px(side)).flex().items_center().justify_center().child(
            div().w(px(w)).h(px(h)).child(self.viewer.sticker(media, Repeat::Once, self.preferences)),
        )
    }

    fn gift_sticker(&self, gift: &Gift, side: f32) -> Div {
        div().size(px(side)).children(gift.sticker.as_ref().map(|media| self.gift_picture(media, side)))
    }

    fn gift_sender(&self, from: Option<Peer>, side: f32) -> AnyElement {
        match from {
            Some(peer) => self.userpic(peer, side),
            None => hidden_sender(side).into_any_element(),
        }
    }

    fn gift_ribbon(&self, gift: &Gift, window: &Window) -> Option<Div> {
        let p = self.preferences;
        let one_of = |count: i64| match count {
            1 => p.text("один", "unique").to_owned(),
            count if p.english => format!("1 of {}", count_text(count)),
            count => format!("1 из {}", count_text(count)),
        };
        let (text, back, fg) = match &gift.unique {
            Some(own) if own.on_sale => (p.text("продаётся", "on sale").to_owned(), color(st::boxTextFgGood), color(st::windowBg)),
            Some(own) => {
                let edge = rgb_of(own.backdrop.edge);
                let back = mix(edge, own.backdrop.pattern.map_or(edge, rgb_of), 0.5);
                (if gift.pinned { format!("#{}", top_bar::spaced(own.number)) } else { one_of(gift.total.max(1)) }, back, WHITE)
            }
            None if gift.total > 0 => (one_of(gift.total), color(st::windowActiveTextFg), color(st::windowBg)),
            None => return None,
        };
        let marks = vec![(0..text.len(), Mark::Bold)];
        let width = message::natural_width(window, &text, &marks, real_size(st::giftBoxGiftBadgeFont.size));
        Some(ribbon(&text, back, fg, width))
    }

    fn gift_tile(&self, gift: &Gift, width: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let height = st::giftBoxGiftSmall;
        let radius = st::giftBoxGiftRadius;
        let side = st::giftBoxStickerSize.width;
        let skip = st::giftBoxUserpicSkip;
        let small = st::giftBoxUserpicSize;
        // The place is counted from the shadow of the card.
        let top = st::giftBoxSmallStickerTop - st::defaultDropdownMenu.wrap.shadow.extend.top;
        // A collectible tells about its sender only with a message.
        let from = gift.visible_sender();
        let sender = gift.unique.is_none() || gift.message.is_some() && from.is_some_and(|peer| {
            !matches!(peer, Peer::User(id) if matches!(self.session.presence(id), Presence::Service(_)))
        });
        let unique = gift.unique.as_ref();
        let id = gift.id.clone();
        div()
            .id(gpui::SharedString::from(format!("gift-{id}")))
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(height))
            .rounded(px(radius))
            .overflow_hidden()
            .cursor_pointer()
            .when(unique.is_none(), |s| s.bg(color(st::windowBg)))
            .children(unique.map(|own| backdrop(own.backdrop, radius, false)))
            .children(unique.and_then(|own| own.symbol.zip(own.backdrop.pattern)).into_iter().flat_map(|(id, fg)| {
                symbols(id, rgb_of(fg), (-width / 3., 0., width * 5. / 3., height), true)
            }))
            .child(
                div().absolute().left(px(((width - side) / 2.).floor())).top(px(top)).child(self.gift_sticker(gift, side)),
            )
            .when(!gift.saved, |s| {
                let (wide, tall) = icon_size(st::giftBoxHiddenMark);
                let mark = wide.max(tall);
                let fallback = color(st::windowSubTextFg);
                let bg = gift.sticker.as_ref()
                    .and_then(|media| self.viewer.shown(media))
                    .and_then(|image| mark_color(&image, mark / side))
                    .map_or(fallback, |own| mix(own, fallback, 0.3));
                s.child(
                    div()
                        .absolute()
                        .left(px((width - mark) / 2.))
                        .top(px(top + (side - mark) / 2.))
                        .size(px(mark))
                        .rounded_full()
                        .bg(bg)
                        .child(glyph(st::giftBoxHiddenMark)),
                )
            })
            .when(sender, |s| {
                s.child(div().absolute().left(px(skip)).top(px(skip)).child(self.gift_sender(from, small)))
            })
            .children(unique.filter(|_| gift.pinned).map(|own| {
                div()
                    .absolute()
                    .left(px(skip + if sender { small + skip } else { 0. }))
                    .top(px(skip))
                    .size(px(small))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb_of(own.backdrop.pattern.unwrap_or(own.backdrop.edge)))
                    .child(glyph(st::giftBoxPinIcon))
            }))
            .children(self.gift_ribbon(gift, window))
            .when_some(gift.sticker.as_ref().filter(|media| media.lottie), |s, media| {
                let id = media.id;
                s.on_hover(cx.listener(move |v, over, _, _| {
                    if *over {
                        v.viewer.again(id);
                    }
                }))
            })
            .child(widgets::ripple(("gift", gift.id.clone()), radius, st::defaultRippleAnimation.color))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.mine.card = Some(Card::Gift { id: id.clone(), menu: false });
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn gifts_page(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let gifts = &self.session.gifts;
        let (row, own, left) = grid(width, gifts.list.len());
        let padding = st::giftBoxPadding;
        let tabs = (!gifts.collections.is_empty()).then(|| {
            let ids: Vec<_> = std::iter::once(0).chain(gifts.collections.iter().map(|c| c.0)).collect();
            let active = ids.iter().position(|id| *id == gifts.collection);
            let mut tabs = vec![(p.text("Все подарки", "All Gifts").to_owned(), None)];
            tabs.extend(gifts.collections.iter().map(|(_, name, icon)| {
                (name.clone(), icon.as_ref().map(|media| self.gift_picture(media, emoji::TEXT_SIZE)))
            }));
            self.sub_tabs_with_icons("gift-tabs", tabs, active, cx, move |v, i, cx| {
                v.mine_scroll = Default::default();
                v.session.filter_gifts(v.session.gifts.filter, ids[i]);
                #[cfg(debug_assertions)]
                if v.connection.is_none() {
                    v.answer_profile(false);
                }
                v.refresh(cx);
            }, |_, _, _, _| ())
        });
        let mut list = vec![];
        if !gifts.list.is_empty() {
            list.push(
                div()
                    .flex_shrink_0()
                    .bg(color(st::boxDividerBg))
                    .pt(px(if tabs.is_some() { padding.top } else { padding.bottom }))
                    .pb(px(padding.bottom))
                    .children(tabs)
                    .child(
                        div()
                            .pl(px(left))
                            .flex()
                            .flex_col()
                            .gap(px(st::giftBoxGiftSkip.y))
                            .children(gifts.list.chunks(row).map(|part| {
                                div()
                                    .flex()
                                    .gap(px(st::giftBoxGiftSkip.x))
                                    .children(part.iter().map(|gift| self.gift_tile(gift, own, window, cx)))
                            })),
                    )
                    .into_any_element(),
            );
        } else {
            list.extend(tabs.map(IntoElement::into_any_element));
        }
        let text = match (gifts.list.is_empty(), gifts.known) {
            (true, true) if gifts.other.is_some() => p.text("Подарков нет.", "No gifts"),
            (false, _) if gifts.other.is_some() => "",
            (true, false) => p.text("Загрузка…", "Loading…"),
            (true, true) if gifts.filter.skips() => p.text("Таких подарков нет.", "No matching gifts"),
            (true, true) => p.text("Здесь будут ваши подарки.", "Your gifts will be here."),
            (false, _) => p.text(
                "Эти подарки вам прислали другие пользователи. Нажмите на подарок, чтобы показать его в профиле или скрыть.",
                "These gifts were sent to you by other users. Click on a gift to change its privacy settings.",
            ),
        };
        if !text.is_empty() && (gifts.collection == 0 || gifts.list.is_empty()) {
            list.push(my_profile::note(text).into_any_element());
        }
        list
    }

    fn gift_peer(
        &self,
        id: &'static str,
        peer: Option<Peer>,
        with_photo: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.preferences;
        let size = st::giveawayGiftCodeUserpic.photoSize;
        let name = match peer {
            None => p.text("Скрытый пользователь", "Hidden User").to_owned(),
            Some(peer) => match self.session.peer_name(peer) {
                "" => {
                    let (Peer::User(id) | Peer::Chat(id)) = peer;
                    format!("ID: {id}")
                }
                name => name.to_owned(),
            },
        };
        let base = div().flex().min_w_0().items_center()
            .when(with_photo, |s| s.child(div().flex_shrink_0().w(px(st::giveawayGiftCodeNamePosition.x))
                .child(self.gift_sender(peer, size))))
            .child(emoji::elided(&name));
        let Some(peer) = peer else { return base.into_any_element() };
        base.id(id)
            .cursor_pointer()
            .text_color(color(st::windowActiveTextFg))
            .on_click(cx.listener(move |v, _, _, cx| {
                v.mine.card = None;
                if v.session.mine.open {
                    v.close_my_profile(cx);
                }
                v.show_peer(peer, cx);
            }))
            .into_any_element()
    }

    fn gift_table(&self, gift: &Gift, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let table = st::giveawayGiftCodeTable;
        let (label, value) = (table.defaultLabel, table.defaultValue);
        let normal = st::giveawayGiftCodeValueMargin;
        let peer_margin = st::giveawayGiftCodePeerMargin;
        let space = message::space_width(window);
        let mut rows = vec![];
        let words = |text: String| div().child(text).into_any_element();
        let today = day(visuals::unix_now());
        let date = |stamp| gift_date(&day(stamp), &today, p.english);
        if let Some(own) = &gift.unique {
            let owner = p.text("Владелец", "Owner");
            let name = if own.owner_name.is_empty() { &own.owner_address } else { &own.owner_name };
            if !name.is_empty() && (own.explorer_address().is_some() || own.owner.is_none()) {
                let text = if own.owner_name.is_empty() && name.len() == 48 && name.is_ascii() && !name.contains('.') {
                    format!("{}\n{}", &name[..24], &name[24..])
                } else {
                    name.clone()
                };
                let address = div().text_color(color(st::windowActiveTextFg)).child(text);
                rows.push((owner, normal, address.into_any_element()));
            } else if let Some(peer) = own.owner {
                rows.push((owner, peer_margin, self.gift_peer("gift-owner", Some(peer), true, cx)));
            }
            if let Some(host) = own.host && (own.owner.is_none() || own.explorer_address().is_some()) {
                rows.push(("Telegram", peer_margin, self.gift_peer("gift-host", Some(host), true, cx)));
            }
        } else if gift.from != Some(Peer::User(self.session.my_user())) || self.session.gifts.other.is_some() {
            let sender = if self.session.gifts.other.is_none() { gift.from } else { gift.visible_sender() };
            let send = self.session.gifts.other.is_none()
                && matches!(sender, Some(Peer::User(id)) if self.session.presence(id) != Presence::Bot);
            let from = div().flex().items_center().gap(px(space)).child(self.gift_peer("gift-from", sender, true, cx))
                .when(send, |s| s.child(table_badge(p.text("подарок", "send a gift").into())
                    .opacity(st::defaultCheckbox.disabledOpacity as f32)));
            rows.push((p.text("От", "From"), peer_margin, from.into_any_element()));
        }
        if gift.date > 0 {
            let clock = time(gift.date);
            let text = format!("{} {} {}", date(gift.date), p.text("в", "at"), clock.strip_prefix('0').unwrap_or(&clock));
            rows.push((p.text("Дата", "Date"), normal, words(text)));
        }
        if let Some(own) = &gift.unique {
            for (name, part) in [
                (p.text("Модель", "Model"), &own.traits[0]),
                (p.text("Узор", "Symbol"), &own.traits[2]),
                (p.text("Фон", "Backdrop"), &own.traits[1]),
            ] {
                if !part.name.is_empty() {
                    let text = div().flex().items_center().gap(px(space))
                        .child(div().min_w_0().child(elided(part.name.clone())))
                        .children(part.rarity.map(|r| table_badge(percent(r))));
                    rows.push((name, normal, text.into_any_element()));
                }
            }
            if gift.total > 0 {
                let (issued, total) = (top_bar::spaced(own.issued), top_bar::spaced(gift.total));
                let text = if p.english { format!("{issued} of {total} issued") } else { format!("{issued}, выпущено {total}") };
                rows.push((p.text("Количество", "Quantity"), normal, words(text)));
            }
            if own.value > 0 && !own.currency.is_empty() {
                rows.push((p.text("Стоимость", "Value"), normal, words(gift_value(own))));
            }
        } else {
            let stars = div().flex().items_center().gap(px(space))
                .child(glyph(st::starIconEmoji.icon)).child(top_bar::spaced(gift.stars));
            rows.push((p.text("Стоимость", "Value"), normal, stars.into_any_element()));
            if gift.total > 0 {
                let (left, total) = (top_bar::spaced(gift.left), top_bar::spaced(gift.total));
                let text = match (gift.left, p.english) {
                    (0, true) => format!("None of {total} left"),
                    (0, false) => format!("все {total} разобраны"),
                    (_, true) => format!("{left} of {total} left"),
                    (_, false) => format!("осталось {left} из {total}"),
                };
                rows.push((p.text("Доступно", "Availability"), normal, words(text)));
            }
            if gift.upgradable {
                rows.push((p.text("Статус", "Status"), normal, words(p.text("Не улучшен", "Non-Unique").into())));
            }
        }
        let edge = color(table.borderFg);
        let padding = st::giveawayGiftCodeLabelMargin;
        let margin = st::giveawayGiftCodeTableMargin;
        let width = rows.iter().map(|(name, _, _)| {
            let marks = vec![(0..name.len(), Mark::Bold)];
            message::natural_width(window, name, &marks, label.style.font.size) + padding.left + padding.right
        }).fold(table.labelMinWidth, f32::max);
        let view = cx.weak_entity();
        let comment = |row: &_| self.message_text(row, message::PAPER, 0., view.clone(), window);
        let details = gift.original.as_ref().map(|original| {
            div().flex().flex_wrap().items_center().gap(px(space))
                .when(original.from.is_some(), |s| s.child(p.text("От", "Gifted by")))
                .children(original.from.map(|from| self.gift_peer("gift-original-from", Some(from), false, cx)))
                .child(match original.from {
                    Some(_) => p.text("для", "to"),
                    None => p.text("Подарок для", "Gifted to"),
                })
                .child(self.gift_peer("gift-original-to", Some(original.to), false, cx))
                .when(original.date > 0, |s| s.child(format!("· {}", date(original.date))))
                .children(original.message.as_deref().map(comment))
                .into_any_element()
        }).or_else(|| gift.message.as_deref().map(comment));
        let count = rows.len();
        let radius = table.radius - table.border;
        div()
            .flex_shrink_0()
            .ml(px(margin.left))
            .mr(px(margin.right))
            .mt(px(margin.top))
            .mb(px(margin.bottom))
            .rounded(px(table.radius))
            .border(px(table.border))
            .border_color(edge)
            .overflow_hidden()
            .text_size(px(value.style.font.size))
            .line_height(px(height(value.style.font)))
            .children(rows.into_iter().enumerate().map(|(i, (name, inset, own))| {
                div()
                    .flex()
                    .when(i > 0, |s| s.border_t(px(table.border)).border_color(edge))
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(px(width + table.border))
                            .px(px(padding.left))
                            .py(px(padding.top))
                            .bg(color(table.headerBg))
                            .when(i == 0, |s| s.rounded_tl(px(radius)))
                            .when(i + 1 == count && details.is_none(), |s| s.rounded_bl(px(radius)))
                            .border_r(px(table.border))
                            .border_color(edge)
                            .text_color(color(label.textFg))
                            .child(line(label.style.font).text_size(px(label.style.font.size)).child(name)),
                    )
                    .child(div().flex_1().min_w_0().flex().flex_col().justify_center()
                        .pl(px(inset.left)).pr(px(inset.right)).pt(px(inset.top)).pb(px(inset.bottom)).child(own))
            }))
            .children(details.map(|text| {
                div().border_t(px(table.border)).border_color(edge)
                    .px(px(normal.left)).py(px(normal.top)).child(text)
            }))
    }

    fn unique_cover(&self, gift: &Gift, own: &Unique) -> Div {
        let size = st::creditsHistoryEntryStarGiftSize;
        let tall = st::uniqueGiftSubtitleTop + height(st::uniqueGiftSubtitle.style.font) + st::uniqueGiftBottom;
        let width = st::boxWideWidth;
        let fg = own.backdrop.text.map_or(WHITE, rgb_of);
        let text = |top: f32, font: st::Font, fg: Rgba, text: String| {
            line(font).absolute().left_0().right_0().top(px(top)).flex().justify_center().text_color(fg).child(text)
        };
        div()
            .relative()
            .flex_shrink_0()
            .h(px(tall))
            .overflow_hidden()
            .child(backdrop(own.backdrop, st::boxRadius, true))
            .children(own.symbol.zip(own.backdrop.pattern).into_iter().flat_map(|(id, fg)| {
                symbols(id, rgb_of(fg), (0., 0., width, st::uniqueGiftSubtitleTop), false)
            }))
            .child(
                div()
                    .absolute()
                    .left(px((width - size) / 2.))
                    .top(px(st::uniqueGiftModelTop))
                    .child(self.gift_sticker(gift, size)),
            )
            .child(div().absolute().top(px(st::uniqueGiftTitleTop)).left_0().right_0()
                .flex().items_baseline().justify_center()
                .child(line(st::uniqueGiftTitle.style.font).text_color(WHITE).child(own.title.clone()))
                .child(line(st::uniqueGiftNumber.style.font).text_color(WHITE)
                    .child(format!(" #{}", top_bar::spaced(own.number)))))
            .child(text(st::uniqueGiftSubtitleTop, st::uniqueGiftSubtitle.style.font, fg, own.traits[0].name.clone()))
    }

    fn gift_controls(&self, gift: &Gift, menu: bool, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let unique = gift.unique.is_some();
        let (more, close) = if unique {
            (st::uniqueMenuButton, st::uniqueCloseButton)
        } else {
            (st::regularGiftMenuButton, st::boxTitleClose)
        };
        let buttons = div().absolute().top_0().right_0().flex()
            .child(icon_button("gift-more", more).on_click(cx.listener(|v, _, _, cx| {
                if let Some(Card::Gift { menu, .. }) = &mut v.mine.card {
                    *menu = !*menu;
                    cx.notify();
                }
            })))
            .child(icon_button("gift-close", close).on_click(cx.listener(|v, _, _, cx| {
                v.mine.card = None;
                cx.notify();
            })));
        if !menu {
            return buttons;
        }
        let mine = self.session.gifts.other.is_none();
        let (key, saved) = (gift.id.clone(), gift.saved);
        let mut items = menu_box("gift-actions");
        if mine {
            let (icon, text) = if saved {
                (st::menuIconStealth, p.text("Скрыть из профиля", "Hide from Profile"))
            } else {
                (st::menuIconShowInChat, p.text("Показать в профиле", "Show on Profile"))
            };
            items = items.child(menu_item("gift-visibility", icon, text, false).on_click(cx.listener(move |v, _, _, cx| {
                v.session.show_gift(&key, !saved);
                if let Some(Card::Gift { menu, .. }) = &mut v.mine.card {
                    *menu = false;
                }
                v.refresh(cx);
            })));
        }
        for (id, icon, text, show) in [
            ("gift-send", st::menuIconGiftPremium, p.text("Подарить", "Send Gift"), !unique || !mine),
            ("gift-sell", st::menuIconTagSell, p.text("Продать", "Sell"), unique && mine),
            ("gift-transfer", st::menuIconReplace, p.text("Передать", "Transfer"), unique && mine),
            ("gift-upgrade", st::menuIconStar, p.text("Улучшить", "Upgrade"), !unique && mine && gift.upgradable),
        ] {
            if show {
                items = items.child(menu_item(id, icon, text, false)
                    .cursor_default().opacity(st::defaultCheckbox.disabledOpacity as f32));
            }
        }
        div().absolute().inset_0()
            .child(buttons)
            .child(div().id("gift-actions-fade").occlude().absolute().inset_0().on_click(cx.listener(|v, _, _, cx| {
                if let Some(Card::Gift { menu, .. }) = &mut v.mine.card {
                    *menu = false;
                    cx.notify();
                }
            })))
            .child(items.absolute().top(px(more.height)).right(px(close.width)))
    }

    /// One gift, by `ShowSavedStarGiftBox`.
    pub(super) fn gift_card(
        &self,
        id: &str,
        menu: bool,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.preferences;
        let gift = self.session.gifts.list.iter().find(|gift| gift.id == id)?;
        let size = st::creditsHistoryEntryStarGiftSize;
        let mine = self.session.gifts.other.is_none();
        let (key, saved) = (gift.id.clone(), gift.saved);
        let buttons = st::giveawayGiftCodeBox.buttonPadding;
        let skip = st::defaultVerticalListSkip;
        let about = |style: st::FlatLabel, text: &'static str| {
            div().flex_shrink_0().text_center()
                .px(px(st::boxRowPadding.left))
                .text_size(px(real_size(style.style.font.size)))
                .line_height(px(original::height(style.style.font)))
                .text_color(color(style.textFg))
                .child(text)
        };
        let link = |id: &'static str, text: &'static str| {
            line(st::creditsBoxAboutDivider.style.font).id(id).flex_shrink_0()
                .flex().justify_center().text_color(color(st::windowActiveTextFg))
                .cursor_pointer().child(text)
        };
        let mut content = div()
            .id("gift-content")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll();
        if let Some(own) = &gift.unique {
            content = content.child(self.unique_cover(gift, own)).child(gap(3. * skip));
            if let Some(address) = own.explorer_address() {
                let url = format!("https://tonviewer.com/{}", address.trim_start_matches('/'));
                content = content
                    .child(about(st::creditsBoxAboutDivider, p.text("Подарок хранится в блокчейне TON.", "This gift is in TON blockchain.")))
                    .child(link("gift-ton", p.text("Посмотреть ›", "View ›"))
                        .on_click(move |_, _, cx| cx.open_url(&url)));
            }
        } else {
            let title = if !mine {
                p.text("Подарок", "Gift")
            } else if gift.from == Some(Peer::User(self.session.my_user())) {
                p.text("Подарок себе", "Saved Gift")
            } else {
                p.text("Подарок Вам", "Received Gift")
            };
            content = content
                .child(div().flex_shrink_0().flex().justify_center()
                    .h(px(st::creditsHistoryEntryStarGiftSpace))
                    .pt(px(st::creditsHistoryEntryStarGiftSkip))
                    .child(self.gift_sticker(gift, size)))
                .child(gap(5. * skip))
                .child(line(st::creditsBoxAboutTitle.style.font).flex_shrink_0().flex().justify_center().child(title))
                .when(mine, |s| s.child(gap(2. * skip)).child(about(st::creditsBoxAbout, if saved {
                    p.text("Вы можете скрыть этот подарок из профиля.", "You can remove this gift from your page.")
                } else {
                    p.text("Вы можете показать этот подарок в профиле.", "You can keep this gift on your page.")
                })))
                .child(gap(skip));
        }
        content = content.child(gap(skip)).child(self.gift_table(gift, window, cx)).child(gap(skip));
        if mine {
            let (hint, action) = if saved {
                (p.text("Этот подарок виден всем в Вашем профиле.", "This gift is visible on your page."),
                 p.text("Скрыть ›", "Hide ›"))
            } else {
                let hint = if gift.unique.is_some() {
                    p.text("Этот подарок не показан в Вашем профиле.", "This gift is not displayed on your page.")
                } else {
                    p.text("Подарок скрыт. Его видите только Вы.", "This gift is hidden. Only you can see it.")
                };
                (hint, p.text("Показать в профиле ›", "Show on Profile ›"))
            };
            content = content.child(about(st::creditsBoxAboutDivider, hint))
                .child(link("gift-toggle", action).on_click(cx.listener(move |v, _, _, cx| {
                    v.session.show_gift(&key, !saved);
                    v.refresh(cx);
                })))
                .when(gift.private && gift.from.is_some() && gift.unique.is_none(), |s| {
                    s.child(gap(skip)).child(about(st::creditsBoxAboutDivider,
                        p.text("Только Вы видите имя отправителя.", "Only you can see the sender's name.")))
                })
                .child(gap(skip));
        }
        let button = st::giveawayGiftCodeBoxButton;
        let card = box_card("gift-card", st::boxWideWidth, height)
            .relative()
            .overflow_hidden()
            .child(content)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .px(px(buttons.right))
                    .pt(px(buttons.top))
                    .pb(px(buttons.bottom))
                    .child(box_button("gift-ok", p.text("ОК", "OK").into(), button)
                        .w_full().justify_center().bg(color(button.textBg))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.mine.card = None;
                            cx.notify();
                        }))),
            )
            .child(self.gift_controls(gift, menu, cx));
        Some(card.into_any_element())
    }
}

pub(super) fn check() {
    // Three gifts in a row, as in the original.
    assert_eq!(grid(st::infoDesiredWidth, 9), (3, 116., 12.));
    assert_eq!(grid(st::infoDesiredWidth, 1).0, 1);
    assert_eq!(gift_date("07.12.2025", "27.12.2026", false), "7 дек 2025");
    assert_eq!(gift_date("01.11.2026", "27.12.2026", false), "1 ноя");
    assert_eq!((percent(5), percent(20), percent(24)), ("0.5%".into(), "2%".into(), "2.4%".into()));
    assert_eq!(fitted(512., 256., st::giftBoxStickerSize.width), (80., 40.));
    assert_eq!(fitted(256., 512., st::giftBoxStickerSize.height), (40., 80.));
    let frame = image::RgbaImage::from_fn(4, 4, |x, y| {
        image::Rgba(match (x, y) {
            (1, 1) => [0, 0, 255, 255],
            (2, 1) => [0, 255, 0, 0],
            (1..=2, 2) => [0, 0, 255, 128],
            _ => [255, 0, 0, 255],
        })
    });
    let image = Arc::new(RenderImage::new([image::Frame::new(frame)]));
    assert_eq!(mark_color(&image, 0.5), Some(gpui::rgb(0xff0000)));
    widgets::bury(image);
    assert_eq!((count_text(12_500), count_text(2_000_000)), ("12K".into(), "2M".into()));
}

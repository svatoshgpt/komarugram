use super::*;
use gpui::{
    App, Entity, ImageCache, ImageCacheError, RenderImage, Resource,
    RetainAllImageCache, img, svg,
};
use komaru_desktop::telegram::Dialog;
use std::collections::VecDeque;

pub(super) const HEADER: f32 = 54.;
pub(super) const ROW: f32 = 62.;
/// The usual radius of messages.
pub(super) const BUBBLE: u8 = 12;

/// The current colors as 0xRRGGBB.
pub(super) mod colors {
    use komaru_style as st;

    macro_rules! colors {
        ($($name:ident = $color:ident;)*) => {
            $(pub fn $name() -> u32 {
                st::$color.rgba() >> 8
            })*
        };
    }

    colors! {
        panel = windowBg;
        back = windowBg;
        field = windowBgOver;
        hover = windowBgOver;
        accent = windowActiveTextFg;
        text = windowFg;
        muted = windowSubTextFg;
        button = activeButtonBg;
        button_over = activeButtonBgOver;
        selection = msgInBgSelected;
        out_bubble = msgOutBg;
    }
}

pub(super) fn apply_theme(preferences: komaru_desktop::preferences::Preferences) {
    original::set_drawing(preferences);
    let theme = preferences.theme();
    theme.set(preferences.accent_of(theme));
}

pub(super) struct Photos {
    images: Entity<RetainAllImageCache>,
    order: VecDeque<Resource>,
}

impl Photos {
    pub(super) fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            images: RetainAllImageCache::new(cx),
            order: VecDeque::new(),
        })
    }
}

impl ImageCache for Photos {
    fn load(
        &mut self,
        path: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        self.order.retain(|r| r != path);
        self.order.push_back(path.clone());
        self.images.update(cx, |images, cx| {
            if self.order.len() > 160
                && let Some(old) = self.order.pop_front()
            {
                images.remove(&old, window, cx);
            }
            images.load(path, window, cx)
        })
    }
}

pub(super) fn icon(name: &'static str, side: f32, color: u32) -> gpui::Svg {
    svg()
        .path(name)
        .size(px(side))
        .flex_shrink_0()
        .text_color(rgb(color))
}

pub(super) fn action(id: &'static str, name: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(px(40.))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(colors::field())))
        .child(icon(name, 22., if name == "send" { colors::accent() } else { colors::muted() }))
}

pub(super) fn avatar(_: i64, chat: &Dialog, size: f32) -> Div {
    avatar_rounded(chat, size, original::userpic_radius(size))
}

pub(super) fn avatar_rounded(chat: &Dialog, size: f32, radius: gpui::Pixels) -> Div {
    if let Some(photo) = &chat.photo {
        div().relative().flex_shrink_0().size(px(size)).overflow_hidden()
            .child(img(photo.clone()).absolute().size(px(size)).rounded(radius).object_fit(gpui::ObjectFit::Fill))
    } else {
        original::empty_userpic(&chat.title, size).rounded(radius)
    }
}

pub(super) fn time(timestamp: i64) -> String {
    local_date(timestamp)
        .split_whitespace()
        .last()
        .unwrap_or_default()
        .to_owned()
}

/// `QLocale::ShortFormat`.
pub(super) fn short_date(timestamp: i64) -> String {
    format!("{} {}", day(timestamp), time(timestamp))
}

pub(super) fn day(timestamp: i64) -> String {
    local_date(timestamp)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The time for names of files.
pub(super) fn local_stamp() -> String {
    let now = unix_now();
    format!("{}_{}-{:02}", day(now), time(now).replace(':', "-"), now.rem_euclid(60))
}

pub(super) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

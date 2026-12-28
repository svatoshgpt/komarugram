//! Themes and accents in the settings, by `settings/sections/settings_chat.cpp`
//! and `window/themes/window_themes_embedded.cpp`.

use super::original::*;
use super::settings::{radio, skip};
use super::visuals::*;
use super::*;
use komaru_style as st;
use st::Theme;

struct Scheme {
    theme: Theme,
    names: [&'static str; 2],
    background: u32,
    sent: u32,
    received: u32,
    radio: u32,
    accents: [u32; 8],
}

const GOOGLE: [u32; 8] =
    [0x8ab4f8, 0x5ad9d2, 0xbec2ff, 0xffaaf3, 0xfab983, 0xffb1bf, 0x8bd888, 0xffb3a5];

const SCHEMES: [Scheme; 4] = [
    Scheme {
        theme: Theme::Day,
        names: ["Дневная", "Day"],
        background: 0xfffcf5,
        sent: 0xdfe6c4,
        received: 0xf3f3e7,
        radio: 0xb9cf7a,
        accents: GOOGLE,
    },
    Scheme {
        theme: Theme::Night,
        names: ["Тёмная", "Tinted"],
        background: 0x1b1c17,
        sent: 0x45483d,
        received: 0x30312b,
        radio: 0xb9cf7a,
        accents: GOOGLE,
    },
    Scheme {
        theme: Theme::Classic,
        names: ["Классика", "Classic"],
        background: 0x9bd494,
        sent: 0xeaffdc,
        received: 0xffffff,
        radio: 0xffffff,
        accents: [0x45bce7, 0x52b440, 0xd46c99, 0xdf8a49, 0x9978c8, 0xc55245, 0x687b98, 0xdea922],
    },
    Scheme {
        theme: Theme::NightGreen,
        names: ["Ночная", "Night"],
        background: 0x485761,
        sent: 0x6b808d,
        received: 0x6b808d,
        radio: 0x75bfb5,
        accents: [0x60a8e7, 0x4e9c57, 0xca7896, 0xcc925c, 0xa58ed2, 0xd27570, 0x7b8799, 0xcbac67],
    },
];

/// The default accents and the chosen one, which replaces the last of them
/// when it is not in the list.
fn accents(scheme: &Scheme, chosen: u32) -> Vec<u32> {
    let mut list = vec![scheme.theme.accent()];
    list.extend(scheme.accents);
    if !list.contains(&chosen) {
        list[8] = chosen;
    }
    list
}

/// Seven dots, for choosing any color.
fn custom(colors: &[u32]) -> Div {
    let size = st::settingsAccentColorSize;
    let dot = size / 4.;
    let place = |x: f32, y: f32, color: u32| {
        div()
            .absolute()
            .left(px(size * (1. + x) / 2. - dot / 2.))
            .top(px(size * (1. + y) / 2. - dot / 2.))
            .size(px(dot))
            .rounded_full()
            .bg(rgb(color))
    };
    div().relative().size(px(size)).child(place(0., 0., colors[0])).children((0..6).map(|i| {
        let angle = i as f32 * std::f32::consts::PI / 3.;
        let far = 1. - dot / size;
        place(angle.cos() * far, angle.sin() * far, colors[i + 1])
    }))
}

impl LiveWindow {
    pub(super) fn theme_options(&self, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let padding = st::settingsButtonNoIcon.padding;
        let current = p.theme();
        let cards = SCHEMES.iter().map(|scheme| {
            let theme = scheme.theme;
            let accent = p.accent_of(theme);
            let paint = |color: u32| rgb(theme.colorize(color, accent));
            let size = st::settingsThemePreviewSize;
            let bubble = st::settingsThemeBubbleSize;
            let place = st::settingsThemeBubblePosition;
            let bubbles = |color: u32| {
                div()
                    .absolute()
                    .w(px(bubble.width))
                    .h(px(bubble.height))
                    .rounded(px(st::settingsThemeBubbleRadius))
                    .bg(paint(color))
            };
            let chosen = theme == current;
            let style = st::settingsTheme;
            div()
                .id(("theme", theme as usize))
                .flex()
                .flex_col()
                .items_center()
                .w(px(size.width))
                .cursor_pointer()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(size.height))
                        .rounded(px(st::roundRadiusLarge))
                        .bg(paint(scheme.background))
                        .child(bubbles(scheme.received).left(px(place.x)).top(px(place.y)))
                        .child(
                            bubbles(scheme.sent)
                                .right(px(place.x))
                                .top(px(place.y + bubble.height + st::settingsThemeBubbleSkip)),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px((size.width - st::defaultRadio.diameter) / 2.))
                                .bottom(px(st::settingsThemeRadioBottom))
                                .child(radio(chosen, paint(scheme.radio), paint(scheme.radio))),
                        ),
                )
                .child(
                    line(style.style.font)
                        .mt(px(style.textPosition.y - size.height))
                        .text_color(color(if chosen { style.textFgActive } else { style.textFg }))
                        .child(p.text(scheme.names[0], scheme.names[1])),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.preferences.choose(theme);
                    apply_theme(v.preferences);
                    v.save_preferences(cx);
                }))
        });
        let mut result = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pl(px(padding.left))
                    .pr(px(padding.right))
                    .children(cards),
            );
        if let Some(scheme) = SCHEMES.iter().find(|scheme| scheme.theme == current) {
            let chosen = p.accent_of(current).unwrap_or(current.accent());
            let list = accents(scheme, chosen);
            let size = st::settingsAccentColorSize;
            let line = st::settingsAccentColorLine;
            let inset = st::settingsAccentColorSkip - line / 2.;
            let buttons = list.clone().into_iter().enumerate().map(|(i, accent)| {
                div()
                    .id(("accent", i))
                    .relative()
                    .size(px(size))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb(accent))
                    .when(accent == chosen, |s| {
                        s.child(
                            div()
                                .absolute()
                                .left(px(inset))
                                .top(px(inset))
                                .size(px(size - 2. * inset))
                                .rounded_full()
                                .border(px(line))
                                .border_color(color(st::boxBg)),
                        )
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.preferences.accents[current as usize] = Some(accent);
                        apply_theme(v.preferences);
                        v.save_preferences(cx);
                    }))
            });
            result = result.child(
                div()
                    .flex()
                    .justify_between()
                    .pl(px(padding.left))
                    .pr(px(padding.right))
                    .pt(px(2. * st::defaultVerticalListSkip))
                    .pb(px(st::defaultVerticalListSkip))
                    .children(buttons)
                    .child(
                        custom(&list)
                            .id("accent-custom")
                            .cursor_pointer()
                            .on_click(cx.listener(move |v, _, _, cx| {
                                let p = v.preferences;
                                let popup = popups::Popup {
                                    title: p.text("Цвет акцента", "Choose accent color").into(),
                                    body: popups::Body::Color(popups::hsl(chosen)),
                                    ok: Some((
                                        p.text("Сохранить", "Save").into(),
                                        std::rc::Rc::new(move |v, answer, cx| {
                                            v.preferences.accents[current as usize] = Some(answer.color);
                                            apply_theme(v.preferences);
                                            v.save_preferences(cx);
                                            true
                                        }),
                                    )),
                                    ..Default::default()
                                };
                                v.show_popup(popup, cx);
                            })),
                    ),
            );
        }
        result.child(skip()).child(skip())
    }
}

/// Checked together with the window.
pub(super) fn check() {
    let night = &SCHEMES[1];
    assert_eq!(accents(night, 0xbec2ff)[3], 0xbec2ff);
    assert_eq!(accents(night, 0x123456)[8], 0x123456);
    assert_eq!(accents(night, 0x123456).len(), 9);
}

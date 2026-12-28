//! The styles of the client: everything here is made from the .style files,
//! the palette and the themes by `build.rs`.

#![allow(non_upper_case_globals, non_snake_case, dead_code)]

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering::Relaxed};

/// A color of the palette, its value depends on the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color(pub u16);

impl Color {
    pub const NONE: Color = Color(u16::MAX);

    pub fn in_theme(self, theme: Theme) -> u32 {
        theme.colors().0.get(usize::from(self.0)).copied().unwrap_or(0)
    }

    /// As 0xRRGGBBAA in the current theme.
    pub fn rgba(self) -> u32 {
        PALETTE.get(usize::from(self.0)).map_or(0, |color| color.load(Relaxed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Theme {
    Classic,
    Day,
    Night,
    NightGreen,
}

static CURRENT: AtomicU8 = AtomicU8::new(Theme::Night as u8);
static PALETTE: [AtomicU32; COUNT] = {
    let mut result = [const { AtomicU32::new(0) }; COUNT];
    let mut i = 0;
    while i < COUNT {
        result[i] = AtomicU32::new(NIGHT[i]);
        i += 1;
    }
    result
};

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Classic, Theme::Day, Theme::Night, Theme::NightGreen];

    fn colors(self) -> (&'static [u32; COUNT], &'static [u16; COUNT]) {
        match self {
            Theme::Classic => (&CLASSIC, &CLASSIC_SOURCES),
            Theme::Day => (&DAY, &DAY_SOURCES),
            Theme::Night => (&NIGHT, &NIGHT_SOURCES),
            Theme::NightGreen => (&NIGHTGREEN, &NIGHTGREEN_SOURCES),
        }
    }

    pub fn current() -> Theme {
        Self::ALL[usize::from(CURRENT.load(Relaxed))]
    }

    pub fn dark(self) -> bool {
        matches!(self, Theme::Night | Theme::NightGreen)
    }

    /// The color, as 0xRRGGBB, all others were made for.
    pub fn accent(self) -> u32 {
        match self {
            Theme::Classic => 0x40a7e3,
            Theme::Day | Theme::Night => 0xb9cf7a,
            Theme::NightGreen => 0x3fc1b0,
        }
    }

    /// As in `ColorizerFrom`: the old accent and the new one.
    fn change(self, accent: u32) -> (Hsv, Hsv) {
        let (min, max) = match self {
            Theme::Classic | Theme::Day => (0, 160),
            Theme::Night => (115, 255),
            Theme::NightGreen => (64, 255),
        };
        (Hsv::from(self.accent()), Hsv::from(limit_lightness(accent, min, max)))
    }

    /// One color of the theme, both are 0xRRGGBB, with the accent.
    pub fn colorize(self, color: u32, accent: Option<u32>) -> u32 {
        accent.map_or(color, |accent| {
            let (was, now) = self.change(accent);
            colorize(color, was, now)
        })
    }

    pub fn set(self, accent: Option<u32>) {
        let (colors, sources) = self.colors();
        let change = accent.map(|accent| self.change(accent));
        for ((to, &color), source) in PALETTE.iter().zip(colors).zip(sources) {
            let color = match change {
                Some((was, now)) if !IGNORED.contains(source) => {
                    let under = CONTRAST.iter().find(|(key, _)| key.0 == *source);
                    let changed = match under.filter(|_| self == Theme::NightGreen) {
                        Some(&(_, under)) => with_contrast(color >> 8, under, was, now),
                        None => colorize(color >> 8, was, now),
                    };
                    changed << 8 | color & 0xff
                }
                _ => color,
            };
            to.store(color, Relaxed);
        }
        CURRENT.store(self as u8, Relaxed);
    }
}

/// With the same ranges as in Qt: up to 359, 255 and 255. The hue of grays
/// is -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hsv {
    hue: i32,
    saturation: i32,
    value: i32,
}

fn channels(color: u32) -> [f64; 3] {
    [color >> 16, color >> 8, color].map(|part| f64::from(part & 0xff))
}

fn hue(color: u32) -> Option<f64> {
    let [r, g, b] = channels(color);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    if delta == 0. {
        return None;
    }
    let sixth = if max == r {
        ((g - b) / delta).rem_euclid(6.)
    } else if max == g {
        (b - r) / delta + 2.
    } else {
        (r - g) / delta + 4.
    };
    Some(sixth * 60.)
}

impl Hsv {
    fn from(color: u32) -> Hsv {
        let [r, g, b] = channels(color);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        Hsv {
            hue: hue(color).map_or(-1, |hue| hue.round() as i32 % 360),
            saturation: if max > 0. { (delta * 255. / max).round() as i32 } else { 0 },
            value: max as i32,
        }
    }

    fn color(self) -> u32 {
        let (saturation, value) = (f64::from(self.saturation) / 255., f64::from(self.value));
        let place = f64::from(self.hue.max(0)) / 60.;
        [5., 3., 1.].into_iter().fold(0, |result, shift| {
            let k: f64 = (shift + place) % 6.;
            let part = value * (1. - saturation * k.min(4. - k).clamp(0., 1.));
            result << 8 | part.round() as u32
        })
    }
}

fn limit_lightness(color: u32, min: i32, max: i32) -> u32 {
    let parts = channels(color);
    let (high, low) = (parts[0].max(parts[1]).max(parts[2]), parts[0].min(parts[1]).min(parts[2]));
    let lightness = (high + low) / 2.;
    let limited = lightness.clamp(f64::from(min), f64::from(max));
    if limited == lightness || lightness == 0. || lightness == 255. {
        return color;
    }
    // The same hue and HSL saturation.
    let room = |lightness: f64| 255. - (2. * lightness - 255.).abs();
    let scale = room(limited) / room(lightness);
    parts.into_iter().fold(0, |result, part| {
        result << 8 | (limited + (part - lightness) * scale).round().clamp(0., 255.) as u32
    })
}

/// What is under some colors of the green theme.
const CONTRAST: [(Color, u32); 3] = [
    (activeButtonFg, 0x2da192),
    (profileVerifiedCheckFg, 0x3fc1b0),
    (overviewCheckFgActive, 0x3fc1b0),
];

/// Takes the background of the window when the new color can't be seen.
fn with_contrast(color: u32, under: u32, was: Hsv, now: Hsv) -> u32 {
    const ENOUGH: i32 = 64;
    let lightness = |color: u32| {
        let hsv = Hsv::from(color);
        hsv.value - hsv.value * hsv.saturation / 511
    };
    let changed = colorize(color, was, now);
    if (lightness(changed) - lightness(colorize(under, was, now))).abs() >= ENOUGH {
        return changed;
    }
    colorize(0x282e33, was, now)
}

/// Moves the colors that are near to the old accent after the new one.
fn colorize(color: u32, was: Hsv, now: Hsv) -> u32 {
    const HUE_THRESHOLD: i32 = 35;
    let own = Hsv::from(color);
    if (own.hue - was.hue).abs() >= HUE_THRESHOLD {
        return color;
    }
    let after = |now: i32, own: i32, was: i32| {
        ((now * (255 - was)) + (own - was) * (255 - now)) / (255 - was)
    };
    let saturation = if own.saturation > was.saturation && now.saturation > was.saturation {
        after(now.saturation, own.saturation, was.saturation)
    } else if own.saturation != was.saturation && was.saturation != 0 {
        own.saturation * now.saturation / was.saturation
    } else {
        now.saturation
    };
    let value = if own.value > was.value {
        after(now.value, own.value, was.value)
    } else if own.value < was.value {
        own.value * now.value / was.value
    } else {
        now.value
    };
    let hue = (own.hue + now.hue - was.hue).rem_euclid(360);
    Hsv { hue, saturation: saturation.min(255), value }.color()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub mono: bool,
}

/// Images over each other, each one of a single color.
#[derive(Clone, Copy, Debug)]
pub struct Icon(pub &'static [Part]);

#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub path: &'static str,
    pub color: Color,
    pub margins: Margins,
}

include!(concat!(env!("OUT_DIR"), "/style.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_original_values() {
        assert_eq!(defaultDialogRow.height, 62.);
        assert_eq!(defaultDialogRow.photoSize, 46.);
        assert_eq!(taggedDialogRow.nameLeft, 68.);
        assert_eq!(taggedDialogRow.textTop, 30.);
        assert_eq!(topBarHeight, 54.);
        assert_eq!(dialogsMenuToggle.icon.0[0].path, "dialogs/dialogs_menu");
        assert_eq!(dialogsMenuToggle.icon.0[0].color, dialogsMenuIconFg);
        assert!(dialogsUnreadFont.bold && dialogsUnreadFont.size == 12.);
        assert!(icon_bytes("dialogs/dialogs_menu", 1).is_some());
        assert!(icon_bytes("unknown", 1).is_none());
    }

    /// The colors are from a screenshot of the original.
    #[test]
    fn follows_the_accent() {
        Theme::Night.set(Some(0xbec2ff));
        assert_eq!(format!("{:08x}", windowBg.rgba()), "1e1f22ff");
        assert_eq!(format!("{:08x}", windowBgActive.rgba()), "bec2ffff");
        assert_eq!(format!("{:08x}", menuIconFg.rgba()), "eaecf7ff");
        assert_eq!(historyPeer1UserpicBg.rgba(), historyPeer1UserpicBg.in_theme(Theme::Night));
        Theme::Night.set(None);
        assert_eq!(windowBg.rgba(), windowBg.in_theme(Theme::Night));
        assert_eq!(Theme::Night.colorize(0xb9cf7a, Some(0xbec2ff)), 0xbec2ff);
        // The own accent changes only the rounding, but in Google Day it gets darker.
        for theme in [Theme::Classic, Theme::Night, Theme::NightGreen] {
            theme.set(Some(theme.accent()));
            let (now, was) = (windowBgActive.rgba() >> 8, windowBgActive.in_theme(theme) >> 8);
            let near = channels(now).into_iter().zip(channels(was)).all(|(a, b)| (a - b).abs() <= 2.);
            assert!(near, "{theme:?} {now:06x} {was:06x}");
        }
        Theme::NightGreen.set(Some(0xfffbe0));
        assert_ne!(activeButtonFg.rgba(), activeButtonFg.in_theme(Theme::NightGreen));
        Theme::Night.set(None);
        for color in [0xb9cf7a, 0x1b1c17, 0x000000, 0xffffff, 0x3366cc] {
            assert_eq!(limit_lightness(color, 0, 255), color);
            let back = channels(Hsv::from(color).color());
            assert!(back.iter().zip(channels(color)).all(|(a, b)| (a - b).abs() <= 3.));
        }
    }

    #[test]
    fn reads_every_theme() {
        assert_eq!(windowBg.in_theme(Theme::Classic), 0xffff_ffff);
        assert_eq!(windowBg.in_theme(Theme::Night), 0x1b1c_17ff);
        assert_eq!(windowBg.in_theme(Theme::NightGreen), 0x282e_33ff);
        assert_eq!(windowFgOver.in_theme(Theme::Day), windowFg.in_theme(Theme::Day));
        assert_eq!(Color::NONE.rgba(), 0);
    }
}

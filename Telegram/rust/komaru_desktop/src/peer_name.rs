use gpui::{
    AssetSource, Context, Div, ElementId, IntoElement, Render, SharedString,
    Window, div, prelude::*, rems, rgb, svg,
};
use komaru_desktop::badges::{Face, List};
use komaru_style as st;
use std::borrow::Cow;

pub struct Art;

macro_rules! glyph {
    ($d:literal) => {
        concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d=""#, $d, r#""/></svg>"#).as_bytes()
    };
}

const IMAGES: &[(&str, &[u8])] = &[
    ("ttl/video_message_icon", include_bytes!("../../../Resources/art/ttl/video_message_icon.svg")),
    ("topic_general", include_bytes!("../../../Resources/art/topic_icons/general.svg")),
    (
        "settings",
        glyph!(
            "M4 6h5m4 0h7M4 18h5m4 0h7M4 12h10m4 0h2M13 6a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM18 12a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM13 18a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z"
        ),
    ),
    ("reply", glyph!("M10 5 3 12l7 7v-4q7 0 11 5-1-11-11-11Z")),
    ("play", glyph!("M7 4v16l13-8Z")),
    ("pause", glyph!("M8 5v14M16 5v14")),
    ("download", glyph!("M12 3v12m-5-5 5 5 5-5M4 17v3h16v-3")),
    (
        "phone",
        glyph!("M4 3h4l2 5-3 2q2 5 7 7l2-3 5 2v4q0 2-4 1Q5 18 3 6q0-3 1-3Z"),
    ),
    ("camera", glyph!("M3 6h12v12H3zM15 10l6-3v10l-6-3")),
    (
        "mic",
        glyph!("M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 10v1a7 7 0 0 0 14 0v-1M12 18v4"),
    ),
    (
        "mic-off",
        glyph!(
            "M3 3l18 18M9 9v2a3 3 0 0 0 4 3M10 3a3 3 0 0 1 5 2v5M5 10v1a7 7 0 0 0 12 5M19 11v1M12 18v4"
        ),
    ),
    ("camera-off", glyph!("M3 3l18 18M3 6v12h12M9 6h6v5l6-4v9")),
    ("country-down", glyph!("M6 9l6 6 6-6")),
    ("country-up", glyph!("M6 15l6-6 6 6")),
    ("menu", glyph!("M3 6h18M3 12h18M3 18h18")),
    ("back", glyph!("M20 12H4m7-7-7 7 7 7")),
    ("close", glyph!("M5 5l14 14M5 19 19 5")),
    (
        "search",
        glyph!("M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0Zm-2 5 6 6"),
    ),
    ("archive", glyph!("M3 4h18v5H3zM5 9v11h14V9M10 13h4")),
    ("send", glyph!("M3 3l18 9-18 9 3-9zM6 12h15")),
    (
        "profile",
        glyph!("M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0ZM12 11v5M12 7.5v.3"),
    ),
    ("saved", glyph!("M7 4h10v16l-5-4.2L7 20z")),
    ("down", glyph!("M5 9l7 7 7-7")),
    ("pin", glyph!("M9 4h10v2l-2 1v5l3 3H8l3-3V7L9 6zM14 15v6")),
    ("check", glyph!("M3 12l5 5L20 5")),
    ("read", glyph!("M2 12l5 5L18 6M11 16l1 1L22 7")),
    ("logout", glyph!("M10 4H4v16h6M8 12h13m-5-5 5 5-5 5")),
    (
        "shield",
        glyph!("M12 3l8 3v5q0 7-8 10-8-3-8-10V6zM8.5 12l2.5 2.5 4.5-5"),
    ),
    ("edit", glyph!("M4 20l1-5L16 4l4 4L9 19zM13 7l4 4")),
    (
        "delete",
        glyph!("M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"),
    ),
    ("copy", glyph!("M8 8h12v13H8zM4 16V3h12")),
    (
        "supporter",
        include_bytes!("../../../Resources/art/ayu/komaru_badge.svg"),
    ),
    (
        "developer",
        include_bytes!("../../../Resources/art/ayu/komaru_dev_face.svg"),
    ),
    (
        "rosette",
        include_bytes!("../../../Resources/art/ayu/komaru_dev_rosette.svg"),
    ),
];

impl AssetSource for Art {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(IMAGES
            .iter()
            .find(|(key, _)| *key == path)
            .map(|(_, data)| *data)
            .or_else(|| komaru_style::icon_bytes(path, 0))
            .map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(IMAGES
            .iter()
            .filter(|(key, _)| key.starts_with(path))
            .map(|(key, _)| (*key).into())
            .collect())
    }
}

struct FullName(SharedString);

impl Render for FullName {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.0.is_empty() {
            return div();
        }
        div()
            .max_w(rems(26.))
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(0x101821))
            .text_color(rgb(0xffffff))
            .text_sm()
            .child(self.0.clone())
    }
}

pub fn label(id: impl Into<ElementId>, name: &str) -> gpui::Stateful<Div> {
    measured_label(id, name).0
}

type Seen = std::rc::Rc<std::cell::RefCell<SharedString>>;

fn measured_label(id: impl Into<ElementId>, name: &str) -> (gpui::Stateful<Div>, Seen) {
    let own = SharedString::from(name.to_owned());
    let (line, seen) = crate::live_window::emoji::usual(name).cut();
    // The whole name is told only when it does not fit.
    let shown = seen.clone();
    let label = line.id(id).hoverable_tooltip_if(move || shown.borrow().ends_with('…') && !own.ends_with('…'), name);
    (label, seen)
}

trait TooltipIf {
    fn hoverable_tooltip_if(self, wanted: impl Fn() -> bool + 'static, name: &str) -> Self;
}

impl TooltipIf for gpui::Stateful<Div> {
    fn hoverable_tooltip_if(self, wanted: impl Fn() -> bool + 'static, name: &str) -> Self {
        let name = SharedString::from(name.to_owned());
        self.tooltip(move |_, cx| {
            let text = if wanted() { name.clone() } else { SharedString::default() };
            cx.new(|_| FullName(text)).into()
        })
    }
}

fn accent() -> u32 {
    komaru_style::windowBgActive.rgba() >> 8
}

fn face(face: Face, developer: bool) -> Div {
    let image = |path: &'static str| {
        svg()
            .path(path)
            .absolute()
            .inset_0()
            .size_full()
            .text_color(rgb(face.color.unwrap_or_else(accent)))
    };
    let side = (st::emojiSize * 1.12).round();
    let share = if developer { 0.94 } else { 0.84 };
    let slot = div()
        .relative()
        .flex_shrink_0()
        .size(crate::live_window::original::px((side * share).round()))
        .opacity(f32::from(face.alpha) / 255.);
    if developer {
        slot.child(image("rosette")).child(image("developer"))
    } else {
        slot.child(image("supporter"))
    }
}

#[derive(Default)]
pub struct Badges {
    pub developers: List,
    pub supporters: List,
    pub hidden: bool,
}

impl Badges {
    pub fn name(&self, id: impl Into<ElementId>, name: &str, peer: Option<i64>) -> Div {
        self.name_with(id, name, peer, None)
    }

    /// `status` stands right after the name.
    pub fn name_with(&self, id: impl Into<ElementId>, name: &str, peer: Option<i64>, status: Option<Div>) -> Div {
        self.row(label(id, name), peer, status)
    }

    pub fn known(&self, peer: i64) -> bool {
        self.developers.contains_key(&peer) || self.supporters.contains_key(&peer)
    }

    fn row(&self, label: gpui::Stateful<Div>, peer: Option<i64>, status: Option<Div>) -> Div {
        let mut row = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(crate::live_window::original::px(st::dialogsPeerStatusSkip))
            .child(crate::live_window::original::at_top(label))
            .children(status);
        if let Some(peer) = peer.filter(|_| !self.hidden) {
            if let Some(&dev) = self.developers.get(&peer) {
                row = row.child(face(dev, true));
            }
            if let Some(&supporter) = self.supporters.get(&peer) {
                row = row.child(face(supporter, false));
            }
        }
        row
    }
}

#[cfg(windows)]
#[derive(Default)]
pub struct NameCheck(Vec<Seen>);

#[cfg(windows)]
impl Render for NameCheck {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let entry = Face {
            color: None,
            alpha: 255,
        };
        let badges = Badges {
            developers: List::from([(1, entry)]),
            supporters: List::from([(1, entry)]),
            hidden: false,
        };
        self.0.clear();
        let mut sample = div().flex().flex_col().w(rems(12.));
        for (i, name) in ["Имя", "Длинное имя пользователя с двумя бейджами"]
            .iter()
            .enumerate()
        {
            let (label, layout) = measured_label(("sample", i), name);
            self.0.push(layout);
            sample = sample.child(badges.row(label, Some(1), None));
        }
        sample
    }
}

#[cfg(windows)]
impl NameCheck {
    pub fn passed(&self) -> bool {
        self.0.len() == 2 && *self.0[0].borrow() == "Имя" && self.0[1].borrow().ends_with('…')
    }
}

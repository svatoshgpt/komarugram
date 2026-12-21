use gpui::{
    AssetSource, Context, Div, ElementId, InteractiveText, IntoElement, Render, SharedString,
    StyledText, Window, div, prelude::*, rems, rgb, svg,
};
use komaru_desktop::badges::{Face, List};
use std::borrow::Cow;

pub struct Art;

const IMAGES: [(&str, &[u8]); 3] = [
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
            .map(|(_, data)| Cow::Borrowed(*data)))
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

pub fn label(id: impl Into<ElementId>, name: &str) -> Div {
    measured_label(id, name).0
}

fn measured_label(id: impl Into<ElementId>, name: &str) -> (Div, gpui::TextLayout) {
    let full = SharedString::from(name.to_owned());
    let text = StyledText::new(full.clone());
    let layout = text.layout().clone();
    let measured = layout.clone();
    let label = div()
        .min_w_0()
        .whitespace_normal()
        .line_clamp(1)
        .text_ellipsis()
        .child(InteractiveText::new(id, text).tooltip(move |_, _, cx| {
            (layout.text() != full.as_ref()).then(|| cx.new(|_| FullName(full.clone())).into())
        }));
    (label, measured)
}

fn face(face: Face, developer: bool) -> Div {
    let image = |path: &'static str| {
        svg()
            .path(path)
            .absolute()
            .inset_0()
            .size_full()
            .text_color(rgb(face.color.unwrap_or(0x78baf1)))
    };
    let slot = div()
        .relative()
        .flex_shrink_0()
        .size(rems(1.25))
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
}

impl Badges {
    pub fn name(&self, id: impl Into<ElementId>, name: &str, peer: Option<i64>) -> Div {
        self.row(label(id, name), peer)
    }

    fn row(&self, label: Div, peer: Option<i64>) -> Div {
        let mut row = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(rems(0.3125))
            .child(label);
        if let Some(peer) = peer {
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
pub struct NameCheck(Vec<gpui::TextLayout>);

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
        };
        self.0.clear();
        let mut sample = div().flex().flex_col().w(rems(12.));
        for (i, name) in ["Имя", "Длинное имя пользователя с двумя бейджами"]
            .iter()
            .enumerate()
        {
            let (label, layout) = measured_label(("sample", i), name);
            self.0.push(layout);
            sample = sample.child(badges.row(label, Some(1)));
        }
        sample
    }
}

#[cfg(windows)]
impl NameCheck {
    pub fn passed(&self) -> bool {
        self.0.len() == 2 && self.0[0].text() == "Имя" && self.0[1].text().ends_with('…')
    }
}

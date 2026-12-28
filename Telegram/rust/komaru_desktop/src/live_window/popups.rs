//! Boxes over the settings and their controls, by `lib_ui/ui/layers/box_content.cpp`
//! and `ui/boxes/single_choice_box.cpp`.

use super::original::*;
use super::settings::radio;
use super::visuals::*;
use super::*;
use gpui::{AnyElement, Bounds, Pixels, SharedString, canvas};
use komaru_core::proxy::{self, Kind, Proxy};
use komaru_style as st;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// The text field of a box, it takes the place of the message field.
#[derive(Default)]
pub(super) struct Field {
    saved: Editor,
    pub hint: SharedString,
    pub secret: bool,
}

impl Field {
    /// The text that is under the box.
    pub fn under(&self) -> &Editor {
        &self.saved
    }
}

/// What was entered in a box.
#[derive(Default)]
pub(super) struct Answer {
    pub values: Vec<String>,
    pub chosen: Vec<i64>,
    pub color: u32,
    pub proxy: Option<Proxy>,
}

/// Tells whether the box can be closed.
type Accept = Rc<dyn Fn(&mut LiveWindow, Answer, &mut Context<LiveWindow>) -> bool>;
pub(super) type Press = Rc<dyn Fn(&mut LiveWindow, &mut Context<LiveWindow>)>;
type Pick = Rc<dyn Fn(&mut LiveWindow, usize, &mut Context<LiveWindow>)>;

#[derive(Default)]
pub(super) enum Body {
    #[default]
    Text,
    Choice { options: Vec<SharedString>, current: Option<usize>, pick: Pick },
    Form { labels: Vec<SharedString>, values: Vec<String>, active: usize, secret: bool },
    /// Chats, or only people by the numbers of their users.
    Chats { chosen: BTreeSet<i64>, people: bool },
    /// Hue, saturation and lightness from 0 to 1.
    Color([f32; 3]),
    Code(String),
    Proxy(ProxyForm),
    Files(composer::Files),
    /// Who has voted in the open poll.
    Voters,
    Calendar(calendar::Calendar),
}

/// The fields are a server, a port, a user, a password and a secret.
#[derive(Default)]
pub(super) struct ProxyForm {
    kind: usize,
    values: [String; 5],
    active: usize,
    wrong: Option<usize>,
}

impl ProxyForm {
    const KINDS: [&'static str; 4] = ["MTPROTO", "SOCKS5", "HTTP", "WEB"];

    pub fn new(proxy: &Proxy) -> Self {
        let mut form = Self::default();
        form.values[0] = proxy.server.clone();
        form.values[1] = proxy.port.to_string();
        form.kind = match &proxy.kind {
            Kind::Mtproto { secret } => {
                form.values[4] = secret.clone();
                0
            }
            kind @ (Kind::Socks5 { user, password } | Kind::Http { user, password }) => {
                form.values[2] = user.clone();
                form.values[3] = password.clone();
                if matches!(kind, Kind::Http { .. }) { 2 } else { 1 }
            }
            Kind::Web { path, secret } => {
                if !path.is_empty() {
                    form.values[0] += &format!("/{path}");
                }
                form.values[1].clear();
                form.values[4] = secret.clone();
                3
            }
        };
        form
    }

    fn fields(&self) -> &'static [usize] {
        match self.kind {
            0 => &[0, 1, 4],
            3 => &[0, 4],
            _ => &[0, 1, 2, 3],
        }
    }

    /// The proxy or a field that is wrong.
    pub fn read(&self) -> Result<Proxy, usize> {
        let [server, port, user, password, secret] = self.values.each_ref().map(|v| v.trim());
        let secret = secret.replace('+', "-").replace('/', "_");
        if server.is_empty() {
            return Err(0);
        }
        if self.kind == 3 {
            // Nothing is wrong with the site when another secret suits it.
            let site = proxy::web(server, &"0".repeat(32)).is_some();
            return proxy::web(server, &secret).ok_or(if site { 4 } else { 0 });
        }
        if port.parse::<u16>().is_ok_and(|port| port == 0) || port.parse::<u16>().is_err() {
            return Err(1);
        }
        let (user, password) = (user.to_owned(), password.to_owned());
        if matches!(self.kind, 1 | 2) && user.is_empty() && !password.is_empty() {
            return Err(2);
        }
        let kind = match self.kind {
            0 => Kind::Mtproto { secret },
            1 => Kind::Socks5 { user, password },
            _ => Kind::Http { user, password },
        };
        let plain = Kind::Http { user: String::new(), password: String::new() };
        let address = proxy::build(server, port, plain).is_some();
        proxy::build(server, port, kind).ok_or(if address { 4 } else { 0 })
    }
}

impl Body {
    /// Values of the fields and the one that is edited.
    fn fields(&mut self) -> Option<(&mut [String], &mut usize)> {
        match self {
            Body::Form { values, active, .. } => Some((values, active)),
            Body::Proxy(form) => Some((&mut form.values, &mut form.active)),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Popup {
    pub title: SharedString,
    pub about: SharedString,
    pub body: Body,
    pub ok: Option<(SharedString, Accept)>,
    pub attention: bool,
    /// One more button in the left corner.
    pub left: Option<(SharedString, Press)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slide {
    Scale,
    Avatars,
    Bubbles,
    Hue,
    Saturation,
    Lightness,
}

/// By `kScaleMin` and `MaxScaleForRatio`.
pub(super) fn scales() -> (f32, f32) {
    (50., (400. / original::real_scale().floor().max(1.)).max(200.))
}

#[derive(Default)]
pub(super) struct Slides {
    places: Rc<RefCell<HashMap<Slide, Bounds<Pixels>>>>,
    /// The one that is moved and where it is.
    pub moving: Option<(Slide, f32)>,
}

pub(super) fn hsl(color: u32) -> [f32; 3] {
    let color = gpui::Hsla::from(rgb(color));
    [color.h, color.s, color.l]
}

fn from_hsl([h, s, l]: [f32; 3]) -> u32 {
    let color = gpui::Rgba::from(gpui::hsla(h, s, l, 1.));
    [color.r, color.g, color.b]
        .into_iter()
        .fold(0, |result, part| result << 8 | (part * 255.).round().clamp(0., 255.) as u32)
}

pub(super) fn check_mark(on: bool) -> Div {
    let style = st::defaultCheck;
    let size = style.diameter;
    let base = div()
        .relative()
        .flex_shrink_0()
        .size(px(size))
        .rounded(px(4.))
        .border(px(style.thickness))
        .border_color(color(if on { style.toggledFg } else { style.untoggledFg }));
    base.when(on, |s| {
        s.bg(color(style.toggledFg)).child(
            div()
                .absolute()
                .left(px(-style.thickness))
                .top(px(-style.thickness))
                .child(glyph(style.icon)),
        )
    })
}

/// The place for a box without its contents.
pub(super) fn box_card(id: &'static str, width: f32, height: f32) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .flex()
        .flex_col()
        .w(px(width))
        .max_w_full()
        .max_h(px(height - 2. * st::infoLayerTopMinimal))
        .rounded(px(st::boxRadius))
        .bg(color(st::boxBg))
        .text_size(px(real_size(st::normalFont.size)))
        .text_color(color(st::windowFg))
}

pub(super) fn box_title(text: impl Into<SharedString>) -> Div {
    let title = st::boxTitle;
    line(title.style.font)
        .flex()
        .flex_shrink_0()
        .h(px(st::boxTitleHeight))
        .pl(px(st::boxTitlePosition.x))
        .pr(px(st::boxTitlePosition.x))
        .pt(px(st::boxTitlePosition.y))
        .text_color(color(title.textFg))
        .child(elided(text))
}

pub(super) fn menu_box(id: &'static str) -> gpui::Stateful<Div> {
    let popup = st::popupMenuWithIcons;
    div()
        .id(id)
        .occlude()
        .flex()
        .flex_col()
        .pt(px(popup.scrollPadding.top))
        .pb(px(popup.scrollPadding.bottom))
        .rounded(px(popup.radius))
        .shadow_lg()
        .overflow_hidden()
        .bg(color(popup.menu.itemBg))
}

pub(super) fn menu_item(
    id: &'static str,
    icon: st::Icon,
    text: &'static str,
    attention: bool,
) -> gpui::Stateful<Div> {
    let menu = st::popupMenuWithIcons.menu;
    let fg = if attention { st::menuWithIconsAttention.itemFg } else { menu.itemFg };
    line(menu.itemStyle.font)
        .id(id)
        .relative()
        .h(px(menu.itemPadding.top + menu.itemPadding.bottom + height(menu.itemStyle.font)))
        .pt(px(menu.itemPadding.top))
        .pl(px(menu.itemPadding.left))
        .pr(px(menu.itemPadding.right))
        .cursor_pointer()
        .text_color(color(fg))
        .hover(|s| s.bg(color(menu.itemBgOver)))
        .child(widgets::ripple(("item", id), 0., menu.ripple.color))
        .child(
            div()
                .absolute()
                .left(px(menu.itemIconPosition.x))
                .top(px(menu.itemIconPosition.y))
                .child(glyph(icon)),
        )
        .child(text)
}

pub(super) fn box_button(id: &'static str, text: SharedString, style: st::RoundButton) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .h(px(style.height))
        .px(px(-style.width / 2.))
        .rounded(px(style.radius))
        .cursor_pointer()
        .text_color(color(style.textFg))
        .hover(|s| s.bg(color(style.textBgOver)))
        .child(widgets::ripple(("box", id), style.radius, style.ripple.color))
        .child(line(style.style.font).child(text))
}

impl LiveWindow {
    /// Whether the field of the message is taken for something else.
    pub(super) fn borrowed(&self) -> bool {
        self.field.is_some()
    }

    /// The own text of the field that is taken by a box over it.
    pub(super) fn covered_input(&self, empty: &'static str) -> Option<Div> {
        let field = self.field.as_ref()?;
        let text = &field.saved.value;
        let muted = text.is_empty();
        Some(
            div()
                .flex_1()
                .min_w_0()
                .py_2()
                .truncate()
                .when(muted, |s| s.text_color(rgb(colors::muted())))
                .child(if muted { empty.to_owned() } else { text.replace('\n', " ") }),
        )
    }

    pub(super) fn open_field(&mut self, hint: impl Into<SharedString>, value: &str, secret: bool) {
        let new = Editor::from_text(value);
        let saved = match self.field.take() {
            Some(field) => field.saved,
            None => std::mem::take(&mut self.editor),
        };
        self.editor = new;
        self.field = Some(Field { saved, hint: hint.into(), secret });
    }

    pub(super) fn close_field(&mut self) {
        if let Some(field) = self.field.take() {
            self.editor = field.saved;
        }
    }

    pub(super) fn show_popup(&mut self, popup: Popup, cx: &mut Context<Self>) {
        self.close_field();
        match &popup.body {
            Body::Files(_) => self.open_field(self.preferences.text("Подпись", "Caption"), "", false),
            Body::Form { values, active, secret, .. } => {
                let (value, secret) = (values[*active].clone(), *secret);
                self.open_field("", &value, secret);
            }
            Body::Proxy(form) => {
                let value = form.values[form.active].clone();
                self.open_field("", &value, false);
            }
            Body::Chats { .. } => {
                let hint = self.preferences.text("Поиск", "Search");
                self.open_field(hint, "", false);
            }
            _ => {}
        }
        self.popup = Some(popup);
        cx.notify();
    }

    pub(super) fn close_popup(&mut self, cx: &mut Context<Self>) {
        if self.popup.take().is_some() {
            self.close_field();
            self.slides.moving = None;
            self.section_field();
            cx.notify();
        }
    }

    pub(super) fn accept_popup(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = &mut self.popup else {
            return;
        };
        if let Body::Files(files) = &popup.body {
            if files.chat == self.session.history.chat && files.topic == self.session.history.topic {
                self.session.send_files(&files.paths(), self.editor.value.trim(), files.documents);
            }
            self.close_popup(cx);
            self.refresh(cx);
            return;
        }
        let mut answer = Answer::default();
        if let Some((values, active)) = popup.body.fields() {
            values[*active] = self.editor.value.clone();
        }
        let mut wrong = None;
        match &mut popup.body {
            Body::Form { values, .. } => answer.values = values.clone(),
            Body::Proxy(form) => match form.read() {
                Ok(proxy) => answer.proxy = Some(proxy),
                Err(field) => {
                    form.wrong = Some(field);
                    wrong = Some(field);
                }
            },
            Body::Chats { chosen, .. } => answer.chosen = chosen.iter().copied().collect(),
            Body::Color(value) => answer.color = from_hsl(*value),
            _ => {}
        }
        if let Some(field) = wrong {
            self.activate_field(field, cx);
            return cx.notify();
        }
        let Some((_, accept)) = popup.ok.clone() else {
            return self.close_popup(cx);
        };
        // The box can show another one instead of itself.
        let popup = self.popup.take();
        if accept(self, answer, cx) {
            if self.popup.is_none() {
                self.popup = popup;
                self.close_popup(cx);
            }
        } else if self.popup.is_none() {
            self.popup = popup;
        }
        self.refresh(cx);
    }

    /// The next field of the form or the previous one.
    pub(super) fn next_field(&mut self, back: bool, cx: &mut Context<Self>) {
        let step = |active: usize, count: usize| (active + if back { count - 1 } else { 1 }) % count;
        let next = match self.popup.as_ref().map(|popup| &popup.body) {
            Some(Body::Form { labels, active, .. }) => step(*active, labels.len()),
            Some(Body::Proxy(form)) => {
                let fields = form.fields();
                let now = fields.iter().position(|field| *field == form.active).unwrap_or(0);
                fields[step(now, fields.len())]
            }
            _ => return,
        };
        self.activate_field(next, cx);
    }

    fn activate_field(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((values, active)) = self.popup.as_mut().and_then(|popup| popup.body.fields())
            && *active != index
        {
            values[*active] = std::mem::take(&mut self.editor).value;
            *active = index;
            self.editor = Editor::from_text(&values[index]);
            cx.notify();
        }
    }

    pub(super) fn proxy_from_form(&mut self) -> Option<Proxy> {
        let Some(Popup { body: Body::Proxy(form), .. }) = &mut self.popup else {
            return None;
        };
        form.values[form.active] = self.editor.value.clone();
        form.read().map_err(|field| form.wrong = Some(field)).ok()
    }

    fn set_proxy_kind(&mut self, kind: usize, cx: &mut Context<Self>) {
        let Some(Popup { body: Body::Proxy(form), .. }) = &mut self.popup else {
            return;
        };
        form.kind = kind;
        form.wrong = None;
        if !form.fields().contains(&form.active) {
            self.activate_field(0, cx);
        }
        cx.notify();
    }

    fn proxy_form(&self, form: &ProxyForm, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let marks = st::defaultRadio;
        let side = st::proxyEditInputPadding.left;
        let field = |i: usize, name: &'static str, secret: bool, cx: &mut Context<Self>| {
            self.form_field(i, name.into(), &form.values[i], i == form.active, form.wrong == Some(i), secret, cx)
        };
        let label = |text: &'static str| {
            let padding = st::proxyEditTitlePadding;
            line(st::proxyEditTitle.style.font)
                .pt(px(padding.top))
                .h(px(padding.top + height(st::proxyEditTitle.style.font)))
                .text_color(color(st::proxyEditTitle.textFg))
                .child(text)
        };
        let server = p.text("Сервер", "Hostname");
        let secret = p.text("Ключ", "Secret");
        let web = form.kind == 3;
        let fields = div().flex().flex_col().px(px(side));
        let fields = if web {
            fields
                .child(label(p.text("WEB-прокси сервер", "Web proxy server")))
                .child(field(0, "proxy.example.com", false, cx))
        } else {
            fields.child(label(p.text("Адрес сервера", "Socket address"))).child(
                div()
                    .flex()
                    .gap(px(st::proxyEditSkip))
                    .child(div().flex_1().min_w_0().child(field(0, server, false, cx)))
                    .child(
                        div()
                            .w(px(st::connectionPortInputField.width.max(72.)))
                            .child(field(1, p.text("Порт", "Port"), false, cx)),
                    ),
            )
        };
        let fields = if matches!(form.kind, 1 | 2) {
            fields
                .child(label(p.text("Учётные данные (необязательно)", "Credentials (optional)")))
                .child(field(2, p.text("Имя пользователя", "Username"), false, cx))
                .child(field(3, p.text("Пароль", "Password"), true, cx))
        } else {
            fields.child(label(p.text("Учётные данные", "Credentials"))).child(field(4, secret, false, cx))
        };
        div()
            .id("popup-proxy")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .children(ProxyForm::KINDS.into_iter().enumerate().map(|(i, name)| {
                let mark = radio(form.kind == i, color(marks.toggledFg), color(marks.untoggledFg));
                super::proxy::labeled(("proxy-kind", i), mark, name, st::proxyEditTypePadding)
                    .on_click(cx.listener(move |v, _, _, cx| v.set_proxy_kind(i, cx)))
            }))
            .when(matches!(form.kind, 0 | 3), |s| {
                s.child(super::proxy::about(if web {
                    p.text(
                        "WEB-прокси показывает страницу своего владельца. Подключайтесь, только если доверяете ему. Прокси может показывать спонсорский канал в списке чатов. Содержимое Вашего трафика в Telegram ему недоступно.",
                        "Only use a WEB proxy if you trust its provider. It may also display a sponsored channel in your chat list. This doesn't reveal any of your Telegram traffic.",
                    )
                } else {
                    p.text(
                        "Этот прокси может показывать спонсорский канал в Вашем списке чатов. Это не раскрывает содержимое Вашего трафика в Telegram.",
                        "This proxy may display a sponsored channel in your chat list. This doesn't reveal any of your Telegram traffic.",
                    )
                }))
            })
            .child(fields)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn form_field(
        &self,
        i: usize,
        label: SharedString,
        value: &str,
        now: bool,
        wrong: bool,
        secret: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let shown = match (now, secret) {
            (true, _) => self.input(cx).into_any_element(),
            (false, true) => "•".repeat(value.chars().count()).into_any_element(),
            (false, false) => value.to_owned().into_any_element(),
        };
        let text = if now { st::windowActiveTextFg } else { st::windowSubTextFg };
        let border = if now { st::activeLineFg } else { st::inputBorderFg };
        div()
            .id(("popup-field", i))
            .flex()
            .flex_col()
            .pt(px(8.))
            .cursor_text()
            .child(
                line(st::normalFont)
                    .text_color(color(if wrong { st::boxTextFgError } else { text }))
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(34.))
                    .overflow_hidden()
                    .border_b(px(if now { 2. } else { 1. }))
                    .border_color(color(if wrong { st::activeLineFgError } else { border }))
                    .child(shown),
            )
            .on_click(cx.listener(move |v, _, _, cx| v.activate_field(i, cx)))
    }

    pub(super) fn confirm(
        &mut self,
        text: impl Into<SharedString>,
        button: &'static str,
        accept: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let popup = Popup {
            about: text.into(),
            ok: Some((
                button.into(),
                Rc::new(move |v, _, cx| {
                    accept(v, cx);
                    true
                }),
            )),
            attention: true,
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    /// A question, by `ui/boxes/confirm_box.cpp`.
    pub(super) fn ask(
        &mut self,
        text: impl Into<SharedString>,
        button: &'static str,
        accept: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.confirm(text, button, accept, cx);
        if let Some(popup) = &mut self.popup {
            popup.attention = false;
        }
    }

    pub(super) fn choose(
        &mut self,
        title: &'static str,
        options: Vec<SharedString>,
        current: Option<usize>,
        pick: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let popup = Popup {
            title: title.into(),
            body: Body::Choice { options, current, pick: Rc::new(pick) },
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    pub(super) fn choose_chats(
        &mut self,
        title: &'static str,
        chosen: Vec<i64>,
        people: bool,
        accept: impl Fn(&mut Self, Vec<i64>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let popup = Popup {
            title: title.into(),
            body: Body::Chats { chosen: chosen.into_iter().collect(), people },
            ok: Some((
                self.preferences.text("Сохранить", "Save").into(),
                Rc::new(move |v, answer, cx| {
                    accept(v, answer.chosen, cx);
                    true
                }),
            )),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    pub(super) fn slider(&self, kind: Slide, value: f32, cx: &mut Context<Self>) -> Div {
        let slider = st::settingsScale;
        let seek = slider.seekSize;
        let value = match self.slides.moving {
            Some((moving, value)) if moving == kind => value,
            _ => value.clamp(0., 1.),
        };
        let track = |fg: st::Color| {
            div()
                .absolute()
                .left_0()
                .top(px((seek.height - slider.width) / 2.))
                .h(px(slider.width))
                .rounded_full()
                .bg(color(fg))
        };
        let places = self.slides.places.clone();
        let view = cx.entity();
        div()
            .relative()
            .flex_1()
            .h(px(seek.height))
            .cursor_pointer()
            .child(track(slider.inactiveFg).right_0())
            .child(track(slider.activeFg).w(gpui::relative(value)))
            .child(
                div().absolute().left_0().right(px(seek.width)).h_full().child(
                    div()
                        .absolute()
                        .left(gpui::relative(value))
                        .size(px(seek.width))
                        .rounded_full()
                        .bg(color(slider.activeFg)),
                ),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        places.borrow_mut().insert(kind, bounds);
                    },
                    // The panels cover each other, so the whole window is listened to.
                    move |_, _, window, _| {
                        let released = view.clone();
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture {
                                return;
                            }
                            view.update(cx, |v, cx| match v.slides.moving {
                                Some((moving, _)) if moving != kind => {}
                                Some(_) if event.dragging() => v.slide(event.position, cx),
                                _ => v.end_slide(cx),
                            });
                        });
                        window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                released.update(cx, |v, cx| v.end_slide(cx));
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |v, event: &gpui::MouseDownEvent, _, cx| {
                    v.slides.moving = Some((kind, 0.));
                    v.slide(event.position, cx);
                }),
            )
    }

    pub(super) fn slide(&mut self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let Some((kind, _)) = self.slides.moving else {
            return;
        };
        let Some(place) = self.slides.places.borrow().get(&kind).copied() else {
            return;
        };
        let seek = px(st::settingsScale.seekSize.width);
        let full = (place.size.width - seek).max(px(1.));
        let value = ((position.x - place.left() - seek / 2.) / full).clamp(0., 1.);
        self.slides.moving = Some((kind, value));
        match kind {
            Slide::Avatars => self.preferences.avatars = Some((value * 23.).round() as u8),
            Slide::Bubbles => self.preferences.bubbles = Some((value * 16.).round() as u8),
            Slide::Hue | Slide::Saturation | Slide::Lightness => {
                if let Some(Popup { body: Body::Color(parts), .. }) = &mut self.popup {
                    parts[kind as usize - Slide::Hue as usize] = value;
                }
            }
            // The window would move under the pointer.
            Slide::Scale => {}
        }
        apply_theme(self.preferences);
        cx.notify();
    }

    pub(super) fn end_slide(&mut self, cx: &mut Context<Self>) {
        let Some((kind, value)) = self.slides.moving.take() else {
            return;
        };
        match kind {
            Slide::Scale => {
                let (min, max) = scales();
                let scale = min + value * (max - min);
                self.set_ui_scale((scale / 5.).round() as u16 * 5, cx);
            }
            Slide::Avatars | Slide::Bubbles => self.save_preferences(cx),
            _ => {}
        }
        cx.notify();
    }

    /// The scale in percents, 0 for the scale of the screen.
    pub(super) fn set_ui_scale(&mut self, scale: u16, cx: &mut Context<Self>) {
        self.preferences.scale = scale;
        apply_theme(self.preferences);
        self.chats.reset(self.chats.item_count());
        self.messages.reset(self.visible.len());
        self.save_preferences(cx);
    }

    fn popup_people(&self, chosen: &BTreeSet<i64>, people: bool) -> Vec<(i64, i64)> {
        let query = self.editor.value.trim().to_lowercase();
        let mut list: Vec<_> = self
            .session
            .dialogs
            .iter()
            .filter(|(_, d)| !people || (d.private && d.peer_id != Some(self.session.my_user())))
            .filter(|(_, d)| query.is_empty() || d.title.to_lowercase().contains(&query))
            .filter_map(|(&chat, d)| Some((chat, if people { d.peer_id? } else { chat }, d)))
            .collect();
        list.sort_by_key(|(chat, id, d)| {
            (!chosen.contains(id), std::cmp::Reverse(d.last_date), *chat)
        });
        list.into_iter().map(|(chat, id, _)| (chat, id)).take(200).collect()
    }

    fn popup_body(&self, body: &Body, cx: &mut Context<Self>) -> AnyElement {
        let p = self.preferences;
        let side = st::boxRowPadding.left;
        let text = st::boxLabel;
        match body {
            Body::Files(files) => self.file_panel(files, cx).into_any_element(),
            Body::Voters => self.voters_body(cx),
            Body::Calendar(calendar) => self.calendar_body(calendar, cx),
            Body::Text => div().into_any_element(),
            Body::Choice { options, current, .. } => div()
                .id("popup-options")
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .children(options.iter().enumerate().map(|(i, option)| {
                    let marks = st::defaultRadio;
                    div()
                        .id(("popup-option", i))
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .px(px(side))
                        .py(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(color(st::windowBgOver)))
                        .child(radio(*current == Some(i), color(marks.toggledFg), color(marks.untoggledFg)))
                        .child(
                            line(text.style.font)
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .ml(px(st::defaultBoxCheckbox.textPosition.x))
                                .child(elided(option.clone())),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Popup { body: Body::Choice { pick, .. }, .. }) = v.popup.take() {
                                pick(v, i, cx);
                                v.refresh(cx);
                            }
                        }))
                }))
                .into_any_element(),
            Body::Form { labels, values, active, secret } => div()
                .flex()
                .flex_col()
                .px(px(side))
                .children(labels.iter().enumerate().map(|(i, label)| {
                    self.form_field(i, label.clone(), &values[i], i == *active, false, *secret, cx)
                }))
                .into_any_element(),
            Body::Chats { chosen, people } => {
                let list = self.popup_people(chosen, *people);
                let empty = list.is_empty();
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .h(px(42.))
                            .px(px(side))
                            .border_b(px(1.))
                            .border_color(color(st::shadowFg))
                            .child(self.input(cx)),
                    )
                    .child(
                        div()
                            .id("popup-chats")
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .h(px(340.))
                            .overflow_y_scroll()
                            .when(empty, |s| {
                                s.child(
                                    div()
                                        .flex()
                                        .justify_center()
                                        .pt(px(24.))
                                        .text_color(color(st::windowSubTextFg))
                                        .child(p.text("Ничего не найдено", "No results")),
                                )
                            })
                            .children(list.into_iter().map(|(chat, id)| {
                                let dialog = &self.session.dialogs[&chat];
                                div()
                                    .id(("popup-chat", chat as u64))
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap(px(12.))
                                    .h(px(48.))
                                    .px(px(side))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(color(st::windowBgOver)))
                                    .child(avatar(chat, dialog, 34.))
                                    .child(
                                        line(st::semiboldFont)
                                            .flex()
                                            .flex_1()
                                            .min_w_0()
                                            .child(elided(dialog.title.clone())),
                                    )
                                    .child(check_mark(chosen.contains(&id)))
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        if let Some(Popup { body: Body::Chats { chosen, .. }, .. }) = &mut v.popup
                                            && !chosen.remove(&id)
                                        {
                                            chosen.insert(id);
                                        }
                                        cx.notify();
                                    }))
                            })),
                    )
                    .into_any_element()
            }
            Body::Color(parts) => {
                let names = [
                    (Slide::Hue, p.text("Оттенок", "Hue")),
                    (Slide::Saturation, p.text("Насыщенность", "Saturation")),
                    (Slide::Lightness, p.text("Яркость", "Lightness")),
                ];
                let shown = from_hsl(*parts);
                div()
                    .flex()
                    .flex_col()
                    .px(px(side))
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(div().size(px(48.)).rounded_full().bg(rgb(shown)))
                            .child(line(text.style.font).child(format!("#{shown:06x}"))),
                    )
                    .children(names.into_iter().zip(parts).map(|((slide, name), value)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(line(st::normalFont).text_color(color(st::windowSubTextFg)).child(name))
                            .child(div().flex().child(self.slider(slide, *value, cx)))
                    }))
                    .into_any_element()
            }
            Body::Proxy(form) => self.proxy_form(form, cx),
            Body::Code(link) => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .px(px(side))
                .child(qr_code(Some(link), p))
                .child(line(st::semiboldFont).text_color(color(st::windowActiveTextFg)).child(link.clone()))
                .into_any_element(),
        }
    }

    pub(super) fn popup_layer(&self, height: f32, cx: &mut Context<Self>) -> Option<Div> {
        let popup = self.popup.as_ref()?;
        let p = self.preferences;
        let label = st::boxLabel;
        let buttons = st::defaultBox.buttonPadding;
        let done = match (&popup.ok, &popup.body) {
            (Some((text, _)), _) => text.clone(),
            (None, Body::Files(_)) => p.text("Отправить", "Send").into(),
            (None, Body::Code(_)) => p.text("Скопировать", "Copy").into(),
            _ => "OK".into(),
        };
        let choice = matches!(popup.body, Body::Choice { .. });
        let style = if popup.attention { st::attentionBoxButton } else { st::defaultBoxButton };
        let wide = matches!(popup.body, Body::Proxy(_) | Body::Files(_) | Body::Voters | Body::Calendar(_));
        let calendar = matches!(popup.body, Body::Calendar(_));
        let card = box_card("popup", if wide { st::boxWideWidth } else { st::boxWidth }, height)
            .when(!popup.title.is_empty(), |s| s.child(box_title(popup.title.clone())))
            .when(!popup.about.is_empty(), |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .px(px(st::boxPadding.left))
                        .when(popup.title.is_empty(), |s| s.pt(px(st::boxPadding.top + 6.)))
                        .pb(px(st::boxPadding.bottom))
                        .text_size(px(real_size(label.style.font.size)))
                        .line_height(px(label.style.lineHeight))
                        .child(popup.about.clone()),
                )
            })
            .child(self.popup_body(&popup.body, cx))
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .justify_end()
                    .gap(px(buttons.left))
                    .pl(px(buttons.left))
                    .pr(px(buttons.right))
                    .pt(px(buttons.top))
                    .pb(px(buttons.bottom))
                    .when_some(popup.left.clone(), |s, (text, press)| {
                        s.child(
                            box_button("popup-left", text, st::defaultBoxButton)
                                .on_click(cx.listener(move |v, _, _, cx| press(v, cx))),
                        )
                        .child(div().flex_1())
                    })
                    .child(
                        box_button("popup-cancel", if calendar { p.text("Закрыть", "Close") } else { p.text("Отмена", "Cancel") }.into(), st::defaultBoxButton)
                            .on_click(cx.listener(|v, _, _, cx| v.close_popup(cx))),
                    )
                    .when(!choice && !calendar, |s| {
                        s.child(box_button("popup-ok", done, style).on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Popup { body: Body::Code(link), .. }) = &v.popup {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
                            }
                            v.accept_popup(cx);
                        })))
                    }),
            );
        Some(
            div().absolute().inset_0().child(
                div()
                    .id("popup-fade")
                    .occlude()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(color(st::layerBg))
                    .on_click(cx.listener(|v, _, _, cx| v.close_popup(cx)))
                    .child(card)
                    // By `LayerStackWidget`.
                    .opacity(widgets::shown("popup-show", st::boxDuration, widgets::circ)),
            ),
        )
    }
}

/// Checked together with the window.
pub(super) fn check() {
    for color in [0xbec2ff, 0x000000, 0xffffff, 0x12ab34] {
        assert_eq!(from_hsl(hsl(color)), color, "{color:06x}");
    }
}

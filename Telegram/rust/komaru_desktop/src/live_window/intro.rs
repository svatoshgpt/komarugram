//! Signing in, by `intro/intro_widget.cpp` and the steps next to it.

use super::original::*;
use super::popups::box_button;
use super::*;
use gpui::{AnyElement, Bounds, Hsla, Rgba, canvas, point, size, svg};
use komaru_style as st;

/// The other one of the two fields of a phone number.
#[derive(Default)]
pub(super) struct Phone {
    other: Editor,
    /// The code of the country is edited, not the rest of the number.
    code_active: bool,
    /// The code was shown once, after that it is up to the user.
    qr_offered: bool,
}

impl Phone {
    /// Nothing is entered, the QR code is not offered again.
    pub fn reset(&mut self) {
        *self = Self { qr_offered: self.qr_offered, ..Self::default() };
    }
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

fn mix(a: Rgba, b: Rgba, part: f32) -> Rgba {
    let of = |a: f32, b: f32| a + (b - a) * part;
    Rgba { r: of(a.r, b.r), g: of(a.g, b.g), b: of(a.b, b.b), a: of(a.a, b.a) }
}

/// By `ComputeLoginQrPalette`.
struct QrColors {
    accent: Rgba,
    card: Rgba,
    surface: Rgba,
    dot: Rgba,
    border: Rgba,
    inner_border: Rgba,
}

fn qr_colors() -> QrColors {
    let back = color(st::windowBg);
    let dark = Hsla::from(back).l < 0.5;
    let mut accent = Hsla::from(color(st::windowBgActive));
    if dark && accent.l < 148. / 255. {
        (accent.s, accent.l) = ((accent.s * 1.15).min(1.), 168. / 255.);
    } else if !dark && accent.l > 125. / 255. {
        (accent.s, accent.l) = ((accent.s * 1.1).min(1.), 105. / 255.);
    }
    let accent = Rgba::from(accent);
    let line = |light: u32, black: u32| gpui::rgba(if dark { 0xffff_ff00 | light } else { black });
    let darker = |part: f32| part / 1.22;
    QrColors {
        accent,
        card: mix(back, accent, if dark { 0.2 } else { 0.14 }),
        surface: if dark {
            Rgba { r: darker(back.r), g: darker(back.g), b: darker(back.b), a: 1. }
        } else {
            rgb(0xffffff)
        },
        dot: if dark { mix(rgb(0xffffff), accent, 0.14) } else { mix(rgb(0x112424), accent, 0.16) },
        border: line(30, 22),
        inner_border: line(20, 14),
    }
}

/// How many modules in the middle are for the picture.
fn blank_modules(count: usize) -> usize {
    let blank = count / 3;
    if (count - blank).is_multiple_of(2) { blank } else { blank + 1 }
}

/// The code with round dots and the cat, by `PrepareQrWidget`.
fn login_code(link: Option<&str>) -> Div {
    let colors = qr_colors();
    let code = link.and_then(|link| {
        qrcode::QrCode::with_error_correction_level(link, qrcode::EcLevel::Q).ok()
    });
    let count = code.as_ref().map_or(41, qrcode::QrCode::width);
    let max = st::introQrMaxSize;
    let module = (max / count as f32).floor().max(1.);
    let side = module * count as f32;
    let skip = st::introQrBackgroundSkip;
    let radius = st::introQrBackgroundRadius.max(20.);
    let inner_pad = (skip / 2.).max(6.);
    let center = st::introQrCenterSize;
    let pad = (center / 10.).floor().max(3.);
    let full = side + 2. * skip;
    let ready = code.is_some();
    let dots = code.map(|code| {
        let (accent, dot) = (colors.accent, colors.dot);
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let cell = bounds.size.width / count as f32;
                let at = |x: f32, y: f32| bounds.origin + point(cell * x, cell * y);
                let mut quad = |x: f32, y: f32, width: f32, radius: f32, fill: Hsla, line: f32| {
                    window.paint_quad(gpui::quad(
                        Bounds::new(at(x, y), size(cell * width, cell * width)),
                        cell * radius,
                        fill,
                        cell * line,
                        accent,
                        gpui::BorderStyle::Solid,
                    ));
                };
                let far = (count - 7) as f32;
                for (x, y) in [(0., 0.), (far, 0.), (0., far)] {
                    quad(x, y, 7., 2.05, gpui::transparent_black(), 1.);
                    quad(x + 2., y + 2., 3., 0.85, accent.into(), 0.);
                }
                let blank = blank_modules(count);
                let from = (count - blank) / 2;
                let middle = from..from + blank;
                for y in 0..count {
                    for x in 0..count {
                        let finder = (y < 7 && (x < 7 || x >= count - 7)) || (y >= count - 7 && x < 7);
                        let hidden = middle.contains(&x) && middle.contains(&y);
                        if finder || hidden || code[(x, y)] != qrcode::Color::Dark {
                            continue;
                        }
                        quad(x as f32 + 0.09, y as f32 + 0.09, 0.82, 0.41, dot.into(), 0.);
                    }
                }
            },
        )
        .absolute()
        .left(px(skip))
        .top(px(skip))
        .size(px(side))
    });
    let gradient = gpui::linear_gradient(
        225.,
        gpui::linear_color_stop(colors.card, 0.),
        gpui::linear_color_stop(color(st::windowBg), 1.),
    );
    let middle = |size: f32| div().absolute().left(px((full - size) / 2.)).top(px((full - size) / 2.)).size(px(size));
    let inset = center * 0.08;
    div()
        .relative()
        .size(px(full))
        .child(
            div()
                .absolute()
                .size_full()
                .rounded(px(radius))
                .bg(colors.border)
                .child(div().absolute().inset(px(st::lineWidth)).rounded(px(radius - st::lineWidth)).bg(gradient)),
        )
        .child(
            middle(full - 2. * (skip - inner_pad))
                .rounded(px((radius - (skip - inner_pad)).max(12.)))
                .bg(colors.inner_border)
                .child(div().absolute().inset(px(st::lineWidth))
                    .rounded(px((radius - (skip - inner_pad)).max(12.) - st::lineWidth)).bg(colors.surface)),
        )
        .children(dots)
        .child(middle(center + 2. * pad).rounded(px((center + 2. * pad) * 0.28)).bg(colors.surface))
        .child(middle(center).p(px(inset)).child(
            svg().path("supporter").size(px(center - 2. * inset)).text_color(colors.accent),
        ))
        .when(!ready, |s| {
            let line = st::radialLine;
            let style = st::InfiniteRadialAnimation {
                color: st::windowBgActive,
                thickness: line,
                ..st::defaultInfiniteRadialAnimation
            };
            let size = center + 2. * line;
            s.child(middle(size).child(spinner(style, size)))
        })
}

/// A link in the middle of the window or at the left.
fn link(id: &'static str, text: impl Into<gpui::SharedString>) -> gpui::Stateful<Div> {
    let style = st::introLink;
    line(style.font)
        .id(id)
        .flex_shrink_0()
        .cursor_pointer()
        .text_color(color(style.color))
        .child(underlined(text))
}

fn several(label: st::FlatLabel) -> Div {
    let font = label.style.font;
    let line_height = if label.style.lineHeight > 0. { label.style.lineHeight } else { height(font) };
    div()
        .text_size(px(real_size(font.size)))
        .line_height(px(line_height))
        .text_color(color(label.textFg))
}

impl LiveWindow {
    /// What is in the field of a step, also when something else is edited.
    fn intro_editor(&self) -> &Editor {
        match (&self.field, &self.saved_phone) {
            (Some(field), _) => field.under(),
            (None, Some(phone)) => phone,
            (None, None) => &self.editor,
        }
    }

    fn phone_part(&self, code: bool) -> String {
        let active = code == self.phone.code_active;
        let editor = if active { self.intro_editor() } else { &self.phone.other };
        if code { digits(&editor.value) } else { editor.value.clone() }
    }

    fn phone_digits(&self) -> String {
        self.phone_part(true) + &digits(&self.phone_part(false))
    }

    fn set_phone(&mut self, code: &str, rest: &str) {
        self.phone.code_active = false;
        self.phone.other = Editor::from_text(code);
        self.editor = Editor::from_text(rest);
    }

    fn activate_phone(&mut self, code: bool, cx: &mut Context<Self>) {
        if self.phone.code_active != code && self.saved_phone.is_none() && !self.borrowed() {
            self.phone.code_active = code;
            std::mem::swap(&mut self.editor, &mut self.phone.other);
            cx.notify();
        }
    }

    pub(super) fn phone_field(&self) -> bool {
        self.session.stage == Stage::Phone && self.saved_phone.is_none() && !self.borrowed()
    }

    pub(super) fn code_field(&self) -> bool {
        self.phone_field() && self.phone.code_active
    }

    pub(super) fn phone_country(&self) -> Option<&Country> {
        Country::resolve(&self.session.countries, &self.phone_digits(), self.selected_country)
    }

    pub(super) fn choose_country(&mut self, i: usize, cx: &mut Context<Self>) {
        let (Some(country), Some(active)) = (self.session.countries.get(i), self.saved_phone.take()) else {
            return;
        };
        let code = country.code.clone();
        let rest = if self.phone.code_active { &self.phone.other } else { &active }.value.clone();
        self.selected_country = Some(i);
        self.set_phone(&code, &rest);
        self.session.error = None;
        self.phone_changed(cx);
        cx.notify();
    }

    /// Takes a whole number too.
    pub(super) fn insert_phone(&mut self, range: Option<std::ops::Range<usize>>, text: &str) {
        let number = digits(text);
        let whole = text.trim_start().starts_with('+') && number.len() >= 3;
        let local = !whole
            && !self.phone.code_active
            && self.phone_part(true) == "7"
            && number.len() == 11
            && number.starts_with(['7', '8']);
        self.session.error = None;
        if local {
            self.selected_country = None;
            return self.set_phone("7", &number[1..]);
        }
        if whole || self.phone.code_active {
            let all = if whole {
                number
            } else {
                self.editor.replace(range, &number, false);
                digits(&self.editor.value)
            };
            self.selected_country = None;
            let list = &self.session.countries;
            let known = Country::prefix(list, &all).map(str::to_owned);
            let longer = list.iter().any(|country| country.code.starts_with(&*all));
            match known {
                Some(code) if whole || (!longer && code.len() < all.len()) => {
                    let rest = all[code.len()..].to_owned();
                    let after = if whole { String::new() } else { self.phone.other.value.clone() };
                    self.set_phone(&code, &(rest + &after));
                }
                _ if whole => self.set_phone("", &all),
                _ => {
                    let end = all.len().min(4);
                    self.editor = Editor::from_text(&all[..end]);
                }
            }
            return;
        }
        let text: String = text.chars().filter(|c| c.is_ascii_digit() || *c == ' ').collect();
        self.editor.replace(range, &text, false);
    }

    /// Goes to the code from the start of the number.
    pub(super) fn erase_to_code(&mut self, cx: &mut Context<Self>) -> bool {
        let start = self.phone_field() && !self.phone.code_active && self.editor.at_start();
        if start {
            self.activate_phone(true, cx);
            let end = self.editor.value.len();
            self.editor = Editor::from_text(&self.editor.value[..end.saturating_sub(1)]);
        }
        start
    }

    pub(super) fn phone_changed(&mut self, cx: &mut Context<Self>) {
        if self.phone_field() {
            let number = self.phone_digits();
            if !number.is_empty() {
                self.session.format_phone(&number);
                self.flush_requests(cx);
            }
        }
    }

    /// What Telegram told after the last events.
    pub(super) fn sync_intro(&mut self, cx: &mut Context<Self>) {
        if self.session.stage != Stage::Phone {
            return;
        }
        if !std::mem::replace(&mut self.phone.qr_offered, true) && self.connection.is_some() {
            self.session.qr_login();
        }
        if !self.phone_field() {
            return;
        }
        if self.phone_digits().is_empty()
            && !self.phone.code_active
            && let Some(iso) = &self.session.country
            && let Some(i) = self.session.countries.iter().position(|country| country.is(iso))
        {
            let code = self.session.countries[i].code.clone();
            self.selected_country = Some(i);
            self.set_phone(&code, "");
            cx.notify();
        }
        if let Some((number, shown)) = self.session.shown_phone.take()
            && !self.phone.code_active
            && number == self.phone_digits()
        {
            let shown = shown.trim_end_matches(|c: char| !c.is_ascii_digit());
            if digits(shown) == digits(&self.editor.value) {
                self.editor.reformat(shown);
                cx.notify();
            }
        }
    }

    pub(super) fn submit_phone(&mut self, cx: &mut Context<Self>) {
        if self.phone.code_active && self.phone.other.value.is_empty() {
            return self.activate_phone(false, cx);
        }
        let number = format!("+{}", self.phone_digits());
        self.session.submit(&number);
        self.refresh(cx);
    }

    /// Enters the code when all of its digits are there.
    pub(super) fn code_changed(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.session.stage, Stage::Code | Stage::EmailCode) || self.borrowed() {
            return;
        }
        let length = self.code_length();
        let code: String = digits(&self.editor.value).chars().take(length).collect();
        if code != self.editor.value {
            self.editor = Editor::from_text(&code);
        }
        self.session.error = None;
        if code.len() == length {
            self.submit(cx);
        }
    }

    fn code_length(&self) -> usize {
        match self.session.details.length {
            0 => 5,
            length => length,
        }
    }

    /// The field with its text, or only the text when it is not edited.
    fn intro_input(&self, active: bool, text: String, cx: &mut Context<Self>) -> AnyElement {
        if active && self.saved_phone.is_none() && !self.borrowed() {
            self.input(cx).into_any_element()
        } else {
            div().truncate().child(text).into_any_element()
        }
    }

    fn intro_field(
        &self,
        id: &'static str,
        style: st::InputField,
        active: bool,
        label: Option<&'static str>,
        content: AnyElement,
    ) -> gpui::Stateful<Div> {
        let margins = style.textMargins;
        let wrong = active && self.session.error.is_some();
        let (width, border) = if active { (style.borderActive, style.borderFgActive) } else { (style.border, style.borderFg) };
        let border = if wrong { style.borderFgError } else { border };
        let scale = style.placeholderScale as f32;
        let small = st::Font { size: style.placeholderFont.size * scale, ..style.placeholderFont };
        div()
            .id(id)
            .relative()
            .w(px(style.width))
            .h(px(style.heightMin))
            .cursor_text()
            .children(label.map(|label| {
                let fg = if active { style.placeholderFgActive } else { style.placeholderFg };
                line(small)
                    .absolute()
                    .left(px(margins.left))
                    .top(px(margins.top + style.placeholderShift))
                    .text_color(color(if wrong { style.placeholderFgError } else { fg }))
                    .child(label)
            }))
            .child(
                line(style.style.font)
                    .absolute()
                    .left(px(margins.left))
                    .right(px(margins.right))
                    .top(px(margins.top))
                    .when(style.textAlign == "top", |s| s.flex().justify_center())
                    .text_color(color(style.textFg))
                    .child(content),
            )
            .child(div().absolute().left_0().right_0().bottom_0().h(px(width)).bg(color(border)))
    }

    /// A box for every digit, by `intro/intro_code_input.cpp`.
    fn code_boxes(&self, cx: &mut Context<Self>) -> Div {
        let side = st::introCodeDigitHeight;
        let code: Vec<char> = self.intro_editor().value.chars().collect();
        let wrong = self.session.error.is_some();
        let active = !self.borrowed();
        div()
            .relative()
            .flex()
            .gap(px(st::introCodeDigitSkip))
            .children((0..self.code_length()).map(|i| {
                let border = if wrong && code.is_empty() {
                    st::activeLineFgError
                } else if i == code.len() && active {
                    st::windowActiveTextFg
                } else {
                    st::windowBgRipple
                };
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .w(px(side * 0.8))
                    .h(px(side))
                    .rounded(px(st::boxRadius))
                    // Only a half of the line is inside of the shape.
                    .relative()
                    .bg(color(border))
                    .child(div().absolute().inset(px(st::introCodeDigitBorderWidth / 2.))
                        .rounded(px(st::boxRadius - st::introCodeDigitBorderWidth / 2.))
                        .bg(color(st::windowBgOver)))
                    .child(
                        line(st::introCodeDigitFont)
                            .text_color(color(st::windowFg))
                            .children(code.get(i).map(char::to_string)),
                    )
            }))
            .when(active, |s| s.child(self.input_only(cx)))
    }

    pub(super) fn intro(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.preferences;
        let stage = self.session.stage;
        let details = &self.session.details;
        let busy = self.session.busy;
        let code_shown = stage == Stage::Qr || (stage == Stage::Phone && self.session.qr_pending);
        let width = unscaled(window.viewport_size().width);
        let full = unscaled(window.viewport_size().height) - title::title_height(window);
        let top = ((full - st::introHeight) / 2.).floor().max(st::introStepTopMin);
        let left = ((width - st::introNextButton.width) / 2.).floor().max(0.);
        let text_left = left + st::buttonRadius;
        let at = |left: f32, down: f32| div().absolute().left(px(left)).top(px(top + down));
        let across = |down: f32| {
            div().absolute().left_0().right_0().top(px(top + down)).flex().justify_center()
        };
        let mut screen = div().relative().size_full().overflow_hidden().bg(color(st::windowBg));

        let steps = matches!(stage, Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password);
        let title = match stage {
            _ if code_shown => String::new(),
            Stage::Phone => p.text("Ваш номер телефона", "Your Phone Number").to_owned(),
            Stage::Code if !details.phone.is_empty() => format!("+{}", details.phone.trim_start_matches('+')),
            Stage::Code | Stage::EmailCode => p.text("Код входа", "Login code").to_owned(),
            Stage::Email => p.text("Адрес электронной почты", "Choose a login email").to_owned(),
            Stage::Password => p.text("Проверка облачного пароля", "Cloud password check").to_owned(),
            _ => "KomaruGram".to_owned(),
        };
        let about = match stage {
            _ if code_shown => String::new(),
            Stage::Phone => p
                .text(
                    "Проверьте код страны и введите\nсвой номер телефона.",
                    "Please confirm your country code\nand enter your phone number.",
                )
                .to_owned(),
            Stage::Code if details.by_telegram => p
                .text(
                    "Код отправлен через Telegram на другие\nВаши устройства, если они подключены.",
                    "A code was sent via Telegram to your other\ndevices, if you have any connected.",
                )
                .to_owned(),
            Stage::Code => p
                .text(
                    "Мы отправили код на Ваш телефон.\nПожалуйста, введите его ниже.",
                    "We've sent an activation code to your phone.\nPlease enter it below.",
                )
                .to_owned(),
            Stage::EmailCode => {
                format!("{} {}", p.text("Введите код из письма на", "Enter the code sent to"), details.email)
            }
            Stage::Email => p
                .text(
                    "На этот адрес будут приходить коды для входа в аккаунт.",
                    "This email address will be used every time you log in to your Telegram account.",
                )
                .to_owned(),
            Stage::Password if details.recovering => {
                format!("{} {}", p.text("Введите код из письма на", "Please enter the code from the email"), details.email)
            }
            Stage::Password => p
                .text("Введите облачный пароль.", "Please enter your cloud password.")
                .to_owned(),
            _ => stage.prompt(p.english).to_owned(),
        };
        if code_shown {
            screen = screen.children(self.qr_step(top, left, cx));
        } else {
            let known = steps || stage == Stage::Phone;
            let label = line(st::introTitle.style.font).text_color(color(st::introTitle.textFg)).child(title);
            let lines = several(st::introDescription).w(px(st::introDescription.minWidth)).child(about);
            screen = if known {
                screen
                    .child(at(text_left, st::introTitleTop).child(label))
                    .child(at(text_left, st::introDescriptionTop).child(lines))
            } else {
                screen
                    .child(across(st::introStepFieldTop).child(label))
                    .child(across(st::introStepFieldTop + 33.).child(lines.text_center()))
            };
        }
        let field = st::introStepFieldTop;
        if stage == Stage::Phone && !code_shown {
            let name = self.phone_country().map(|country| country.name.clone());
            let name = name.unwrap_or_else(|| p.text("Выберите страну", "Choose a country").to_owned());
            let place = st::introCountryIconPosition;
            let phone_top = field + st::introCountry.heightMin + st::introPhoneTop;
            let code_active = self.phone.code_active;
            let code = self.intro_input(code_active, format!("+{}", self.phone_part(true)), cx);
            let rest = self.intro_input(!code_active, self.phone_part(false), cx);
            screen = screen
                .child(
                    at(left, field).child(
                        self.intro_field("country", st::introCountry, false, None, elided(name).into_any_element())
                            .cursor_pointer()
                            .child(
                                div()
                                    .absolute()
                                    .right(px(place.x))
                                    .top(px(place.y))
                                    .child(glyph(st::introCountryIcon)),
                            )
                            .on_click(cx.listener(|v, _, window, cx| {
                                if !v.session.busy && v.saved_phone.is_none() && !v.session.countries.is_empty() {
                                    v.focus.focus(window);
                                    v.saved_phone = Some(std::mem::take(&mut v.editor));
                                    cx.notify();
                                }
                            })),
                    ),
                )
                .child(
                    at(left, phone_top).child(
                        self.intro_field("phone-code", st::introCountryCode, code_active, None, code)
                            .on_click(cx.listener(|v, _, _, cx| v.activate_phone(true, cx))),
                    ),
                )
                .child(
                    at(left + st::introCountry.width - st::introPhone.width, phone_top).child(
                        self.intro_field("phone", st::introPhone, !code_active, None, rest)
                            .on_click(cx.listener(|v, _, _, cx| v.activate_phone(false, cx))),
                    ),
                )
                .child(
                    across(st::introQrLoginLinkTop).child(
                        link("qr", p.text("Быстрый вход по QR-коду", "Quick log in using QR code")).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.session.qr_login();
                                v.refresh(cx);
                            }),
                        ),
                    ),
                );
        }
        let link_top = field + st::introPassword.heightMin + st::introLinkTop;
        if matches!(stage, Stage::Code | Stage::EmailCode) {
            screen = screen.child(at(left, field + 3. * st::introPhoneTop).child(self.code_boxes(cx)));
            if self.session.resend_at.is_some() {
                let code_link = field + 3. * st::introPhoneTop + st::introCodeDigitHeight + st::introLinkTop;
                let text = if details.by_telegram {
                    p.text("Отправить код по SMS", "Send code via SMS")
                } else {
                    p.text("Отправить код ещё раз", "Resend code")
                };
                screen = screen.child(at(text_left, code_link).child(link("resend", text).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.session.resend();
                        v.refresh(cx);
                    }),
                )));
            }
        }
        if matches!(stage, Stage::Email | Stage::Password) {
            let value = &self.intro_editor().value;
            let (text, label) = match stage {
                Stage::Email => (value.clone(), p.text("Электронная почта", "Email")),
                _ if details.recovering => (value.clone(), p.text("Код из письма", "Code from the email")),
                _ => ("•".repeat(value.chars().count()), p.text("Облачный пароль", "Your cloud password")),
            };
            let input = self.intro_input(true, text, cx);
            let down = if details.recovering { field } else { st::introPasswordTop };
            screen = screen
                .child(at(left, down).child(self.intro_field("password", st::introPassword, true, Some(label), input)));
            if !details.hint.is_empty() && !details.recovering {
                let hint = format!("{} {}", p.text("Подсказка:", "Hint:"), details.hint);
                screen = screen.child(
                    at(text_left, st::introPasswordHintTop)
                        .child(several(st::introPasswordHint).w(px(300.)).truncate().child(hint)),
                );
            }
            if stage == Stage::Password && !details.recovering {
                screen = screen.child(at(text_left, link_top).child(
                    link("recover", p.text("Забыли пароль?", "Forgot password?")).on_click(cx.listener(
                        |v, _, _, cx| {
                            if v.session.details.can_recover {
                                v.session.recover_password();
                                v.refresh(cx);
                            } else {
                                v.no_recovery(cx);
                            }
                        },
                    )),
                ));
            }
        }
        if let Some(error) = &self.session.error {
            let down = match stage {
                _ if code_shown => st::introQrErrorTop,
                Stage::Phone => st::introErrorTop,
                _ if steps => st::introErrorBelowLinkTop,
                _ => st::introNextTop,
            };
            let text = several(st::introError).px(px(20.)).text_center().child(error.clone());
            // The phone has its message in the middle, the other steps at the left.
            screen = screen.child(if steps {
                at(text_left, down).w(px(300.)).child(text.px_0().text_left())
            } else {
                across(down).child(text)
            });
        }
        if (steps || stage == Stage::Phone) && !code_shown {
            let next = st::introNextButton;
            screen = screen.child(
                across(st::introNextTop).child(
                    div()
                        .id("submit")
                        .flex()
                        .justify_center()
                        .w(px(next.width))
                        .h(px(next.height))
                        .pt(px(next.textTop))
                        .rounded(px(next.radius))
                        .bg(color(next.textBg))
                        .text_color(color(next.textFg))
                        .when(busy, |s| s.opacity(0.7))
                        .when(!busy, |s| {
                            s.cursor_pointer()
                                .hover(|s| s.bg(color(next.textBgOver)))
                                .on_click(cx.listener(|v, _, _, cx| v.submit(cx)))
                        })
                        .child(line(next.style.font).child(if stage == Stage::Password {
                            p.text("Вход", "Submit")
                        } else {
                            p.text("Продолжить", "Next")
                        })),
                ),
            );
        }
        let back = steps || (stage == Stage::Phone && !code_shown) || (p.second_profile && !busy);
        let version = st::introFooter;
        let skip = st::introSettingsSkip;
        screen
            .when(back, |s| {
                s.child(
                    icon_button("intro-back", st::introBackButton)
                        .absolute()
                        .left_0()
                        .top_0()
                        .on_click(cx.listener(|v, _, window, cx| v.intro_back(window, cx))),
                )
            })
            .child(
                box_button(
                    "intro-settings",
                    p.text("НАСТРОЙКИ", "SETTINGS").into(),
                    st::defaultBoxButton,
                )
                .absolute()
                .right(px(skip))
                .top(px(skip))
                .on_click(cx.listener(|v, _, _, cx| v.open_settings(cx))),
            )
            .child(
                several(version)
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(6. * st::lineWidth))
                    .text_center()
                    .child(format!("KomaruGram v{} x64", settings::VERSION)),
            )
            .when(self.saved_phone.is_some(), |s| {
                s.child(
                    div()
                        .id("countries-fade")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_4()
                        .bg(color(st::layerBg))
                        .on_click(cx.listener(|v, _, _, cx| v.back(cx)))
                        .child(self.countries(cx)),
                )
            })
    }

    fn qr_step(&self, top: f32, left: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.preferences;
        let across = |down: f32| {
            div().absolute().left_0().right_0().top(px(top + down)).flex().justify_center()
        };
        let steps = [
            p.text("Запустите Telegram на телефоне", "Open Telegram on your phone"),
            p.text(
                "Откройте Настройки > Устройства > Подключить устройство",
                "Go to Settings > Devices > Link Desktop Device",
            ),
            p.text("Сканируйте этот код для авторизации", "Scan this image to Log In"),
        ];
        let margins = st::introQrStepMargins;
        let label = st::introQrStep;
        let title = st::introQrTitle;
        let list = steps.into_iter().enumerate().map(|(i, text)| {
            div()
                .relative()
                .pl(px(margins.left))
                .pt(px(margins.top))
                .child(
                    line(st::semiboldFont)
                        .absolute()
                        .left(px(4.))
                        .top(px(margins.top))
                        .text_color(color(label.textFg))
                        .child(format!("{}.", i + 1)),
                )
                .child(several(label).child(text))
        });
        let skip = st::introQrSkipTop;
        vec![
            across(st::introQrTop)
                // The code is in the middle of the place for the largest one.
                .h(px(st::introQrMaxSize + 2. * st::introQrBackgroundSkip))
                .items_center()
                .child(login_code(self.session.qr_link.as_deref()))
                .into_any_element(),
            across(st::introQrTitleTop)
                .child(
                    line(title.style.font)
                        .text_color(color(title.textFg))
                        .child(p.text("Сканируйте с телефона", "Scan From Mobile Telegram")),
                )
                .into_any_element(),
            div()
                .absolute()
                .left(px(left))
                .top(px(top + st::introQrStepsTop))
                .w(px(st::introQrLabelsWidth))
                .children(list)
                .into_any_element(),
            across(skip)
                .child(
                    link("phone", p.text("Вход по номеру телефона", "Log in using phone number"))
                        .on_click(cx.listener(|v, _, _, cx| v.back(cx))),
                )
                .into_any_element(),
            across(skip + 1.5 * height(st::normalFont))
                .child(
                    link("passkey", p.text("Вход с ключом доступа", "Log in using passkey"))
                        .opacity(st::defaultCheckbox.disabledOpacity as f32)
                        .on_click(cx.listener(|v, _, _, cx| v.missing(cx))),
                )
                .into_any_element(),
        ]
    }

    fn intro_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.session.stage {
            Stage::Phone if !self.session.qr_pending => {
                self.session.qr_login();
                self.refresh(cx);
            }
            Stage::Code | Stage::Email | Stage::EmailCode | Stage::Password => self.back(cx),
            _ => self.switch_profile(window, cx),
        }
    }

    fn no_recovery(&mut self, cx: &mut Context<Self>) {
        let popup = popups::Popup {
            about: self
                .preferences
                .text(
                    "Вы не указали почту для восстановления, поэтому остаётся вспомнить пароль или сбросить аккаунт на телефоне.",
                    "Since you didn't provide a recovery email when setting up your password, your remaining options are either to remember your password or to reset your account.",
                )
                .into(),
            ..Default::default()
        };
        self.show_popup(popup, cx);
    }

    #[cfg(debug_assertions)]
    pub(super) fn check_phone(&mut self, cx: &mut Context<Self>) {
        self.set_phone("7", "");
        assert!(self.phone_country().is_none());
        self.saved_phone = Some(std::mem::take(&mut self.editor));
        self.editor = Editor::from_text("+7");
        self.submit(cx);
        assert!(self.saved_phone.is_some());
        self.editor = Editor::from_text("Россия");
        self.submit(cx);
        assert_eq!(self.phone_digits(), "7");
        self.insert_field_text(None, "8 (900) 000-00-00");
        assert_eq!((self.phone_part(true), self.phone_part(false)), ("7".into(), "9000000000".into()));
        self.session.shown_phone = Some(("79000000000".into(), "900 000 0000".into()));
        self.sync_intro(cx);
        assert_eq!(self.editor.value, "900 000 0000");
        self.insert_field_text(None, "+7 701 000 00 00");
        assert_eq!(self.phone_digits(), "77010000000");
        assert_eq!(self.phone_country().unwrap().name, "Kazakhstan");
        self.set_phone("7", "");
        assert!(self.erase_to_code(cx) && self.code_field() && self.phone_digits().is_empty());
        self.insert_field_text(None, "7");
        self.insert_field_text(None, "9");
        assert_eq!((self.phone_part(true), self.phone_part(false)), ("7".into(), "9".into()));
        assert!(!self.code_field());
        self.set_phone("7", "701 000 0000");
    }
}

/// Checked together with the window.
pub(super) fn check() {
    // As in the original, the picture takes 13 of 41 modules.
    assert_eq!(blank_modules(41), 13);
    for count in (21..=177).step_by(4) {
        assert_eq!((count - blank_modules(count)) % 2, 0, "{count}");
    }
}

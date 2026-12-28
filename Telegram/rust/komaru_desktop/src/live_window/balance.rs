use super::my_profile::{FULL, LEAST, faded, mix, packed, rgb_of};
use super::original::*;
use super::*;
use gpui::Rgba;
use komaru_style as st;

fn currency(tint: Rgba) -> Div {
    const SOURCE: &str = include_str!("../../../../SourceFiles/info/channel_statistics/earn/earn_icons.cpp");
    let path = |name: &str, fg: Rgba| {
        let data = SOURCE.split_once(name)
            .and_then(|(_, s)| s.split_once("R\"("))
            .and_then(|(_, s)| s.split_once(")\""))
            .map_or("", |(path, _)| path);
        let bgr = packed(fg).swap_bytes() & 0xffffff;
        format!(r##"<path fill="#{bgr:06x}" d="{data}"/>"##)
    };
    let body = path("kCurrencyBody", tint);
    let shine = path("kCurrencyShine", color(st::windowFgActive));
    let source = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="72" height="72" viewBox="0 0 72 72">{body}{shine}</svg>"#);
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, source.into_bytes());
    div().size(px(st::infoProfileBalancePillIconSize)).child(gpui::img(Arc::new(image)).size_full())
}

impl LiveWindow {
    pub(super) fn profile_height(&self) -> f32 {
        FULL + if self.session.profile.balance > 0 { st::infoProfileTopBarPillsReserve } else { 0. }
    }

    pub(super) fn with_balance(&self, height: f32, layer: bool, head: impl FnOnce(f32) -> Div) -> Div {
        let Some((whole, fraction)) = self.session.profile.balance_parts(self.preferences.english) else {
            return head(height);
        };
        let middle = LEAST + st::infoProfileTopBarActionButtonsHeight;
        let progress = ((height - middle) / (self.profile_height() - middle)).clamp(0., 1.);
        let bar = height - st::infoProfileTopBarPillsReserve * progress;
        let padding = st::infoProfileTopBarActionButtonsPadding;
        let top = bar.round() - padding.bottom + st::infoProfileTopBarPillsSkip;
        let opacity = st::infoProfileTopBarActionButtonBgOpacity as f32;
        let edge = self.session.profile_backdrop(st::Theme::current().dark()).map(|bg| rgb_of(bg.edge));
        let (bg, fg, label, tint) = if let Some(edge) = edge {
            let black = gpui::rgb(0);
            let light = edge.r * 0.2126 + edge.g * 0.7152 + edge.b * 0.0722 > 0.72;
            let fg = if light { black } else { color(st::groupCallMembersFg) };
            let sub = color(st::groupCallVideoSubTextFg);
            let label = if light { faded(black, sub.a) } else { sub };
            let tint = mix(edge, fg, st::infoProfileBalancePillColoredIconTint as f32);
            (mix(edge, black, opacity), fg, label, tint)
        } else {
            (faded(color(st::boxBg), 1. - opacity), color(st::windowBoldFg), color(st::windowSubTextFg), color(st::currencyFg))
        };
        let pad = st::infoProfileBalancePillPadding;
        let high = st::infoProfileBalancePillHeight;
        let amount = st::infoProfileBalancePillAmountFont;
        let figure = real_size(amount.size) - descent(amount);
        let baseline = ((high + figure) / 2.).round();
        let text = |font| line(font).mt(px(baseline - ascent(font)));
        let arrow = st::infoProfileBalancePillArrow;
        let align = |size: f32| px((baseline - (figure + size) / 2.).round());
        let pill = div().flex().rounded_full().bg(bg).h(px(high)).pl(px(pad.left)).pr(px(pad.right)).text_color(fg)
            .child(text(st::infoProfileBalancePillLabelFont).text_color(label)
                .mr(px(st::infoProfileBalancePillLabelSkip)).child(self.preferences.text("Баланс:", "Balance:")))
            .child(currency(tint).mt(align(st::infoProfileBalancePillIconSize)).mr(px(st::infoProfileBalancePillIconSkip)))
            .child(text(amount).child(whole))
            .child(text(st::infoProfileBalancePillFractionFont).child(fraction))
            .child(glyph_of(arrow, packed(fg)).ml(px(st::infoProfileBalancePillArrowSkip)).mt(align(icon_size(arrow).1)));
        div().absolute().top_0().left_0().right_0().h(px(height)).overflow_hidden()
            .when(layer, |s| s.rounded_t(px(st::boxRadius)))
            .bg(edge.unwrap_or(color(st::boxDividerBg)))
            .child(head(bar))
            .child(div().absolute().left(px(padding.left)).right(px(padding.right)).top(px(top))
                .flex().justify_center().opacity(((progress - 0.6) / 0.4).clamp(0., 1.)).child(pill))
    }
}

//! The title of the window instead of the one from Windows, by
//! `lib_ui/ui/platform/win/ui_window_title_win.cpp`.

use super::original::*;
use super::*;
use gpui::WindowControlArea;
use komaru_style as st;

/// Nothing is shown over the title, a full screen window has none.
pub(super) fn title_height(window: &Window) -> f32 {
    if window.is_fullscreen() { 0. } else { st::defaultWindowTitle.height }
}

struct Paint {
    icon: st::Icon,
    over: st::Icon,
    bg: st::Color,
    bg_over: st::Color,
}

fn control(id: &'static str, area: WindowControlArea, paint: Paint) -> gpui::Stateful<Div> {
    let button = st::defaultWindowTitle.minimize;
    let shown = |icon| div().absolute().left_0().top_0().child(glyph(icon));
    div()
        .id(id)
        .group(id)
        .occlude()
        .window_control_area(area)
        .relative()
        .flex_shrink_0()
        .w(px(button.width))
        .h(px(button.height))
        .bg(color(paint.bg))
        .hover(|s| s.bg(color(paint.bg_over)))
        .child(shown(paint.icon).group_hover(id, |s| s.invisible()))
        .child(shown(paint.over).invisible().group_hover(id, |s| s.visible()))
}

pub(super) fn title(window: &Window) -> Option<Div> {
    if window.is_fullscreen() {
        return None;
    }
    let style = st::defaultWindowTitle;
    let active = window.is_window_active();
    fn pick<T>(active: bool, usual: T, now: T) -> T {
        if active { now } else { usual }
    }
    let bg = pick(active, st::titleButtonBg, st::titleButtonBgActive);
    let bg_over = pick(active, st::titleButtonBgOver, st::titleButtonBgActiveOver);
    let maximized = window.is_maximized();
    let (maximize, maximize_over) = if maximized {
        (
            pick(active, style.restoreIcon, style.restoreIconActive),
            pick(active, style.restoreIconOver, style.restoreIconActiveOver),
        )
    } else {
        (
            pick(active, style.maximize.icon, style.maximizeIconActive),
            pick(active, style.maximize.iconOver, style.maximizeIconActiveOver),
        )
    };
    // The upper edge is for changing the size.
    let edge = if maximized { 0. } else { 4. };
    Some(
        div()
            .relative()
            .flex()
            .flex_shrink_0()
            .justify_end()
            .h(px(style.height))
            .bg(color(if active { style.bgActive } else { style.bg }))
            .child(
                div()
                    .id("title-drag")
                    .window_control_area(WindowControlArea::Drag)
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(edge))
                    .bottom_0(),
            )
            .child(control(
                "title-minimize",
                WindowControlArea::Min,
                Paint {
                    icon: pick(active, style.minimize.icon, style.minimizeIconActive),
                    over: pick(active, style.minimize.iconOver, style.minimizeIconActiveOver),
                    bg,
                    bg_over,
                },
            ))
            .child(control(
                "title-maximize",
                WindowControlArea::Max,
                Paint { icon: maximize, over: maximize_over, bg, bg_over },
            ))
            .child(control(
                "title-close",
                WindowControlArea::Close,
                Paint {
                    icon: pick(active, style.close.icon, style.closeIconActive),
                    over: pick(active, style.close.iconOver, style.closeIconActiveOver),
                    bg: pick(active, st::titleButtonCloseBg, st::titleButtonCloseBgActive),
                    bg_over: pick(active, st::titleButtonCloseBgOver, st::titleButtonCloseBgActiveOver),
                },
            ))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(st::lineWidth))
                    .bg(color(st::titleShadow)),
            ),
    )
}

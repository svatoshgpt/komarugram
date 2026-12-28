use super::*;
use super::super::original::*;
use komaru_style as st;
use std::hash::{BuildHasher, RandomState};

#[derive(Default, Clone, Copy, PartialEq)]
enum Order {
    #[default]
    Normal,
    Reverse,
    Shuffle,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Cycle {
    #[default]
    None,
    One,
    All,
}

pub(super) struct Music {
    pub(super) position: Option<Duration>,
    pub(super) rate: f32,
    pub(super) volume: f32,
    pub(super) panel: bool,
    order: Order,
    repeat: Cycle,
    shuffle: RandomState,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            position: None, rate: 1., volume: 1., panel: false,
            order: Order::Normal, repeat: Cycle::None, shuffle: RandomState::new(),
        }
    }
}

impl Music {
    fn next(&self, count: usize, current: usize, forward: bool, ended: bool) -> Option<usize> {
        if current >= count { return None; }
        if ended && self.repeat == Cycle::One { return Some(current); }
        let mut order: Vec<_> = (0..count).collect();
        match self.order {
            Order::Normal => (),
            Order::Reverse => order.reverse(),
            Order::Shuffle => order.sort_by_key(|i| self.shuffle.hash_one(i)),
        }
        let index = order.iter().position(|&i| i == current)?;
        let next = if forward { index + 1 } else { index.checked_sub(1).unwrap_or(count - 1) };
        if self.repeat != Cycle::All && (next == count || !forward && index == 0) { return None; }
        Some(order[next % count])
    }
}

impl LiveWindow {
    fn song_index(&self, forward: bool, ended: bool) -> Option<usize> {
        let a = &self.session.attachments;
        let current = a.songs.iter().position(|(id, song)| a.playing(song.id, *id))?;
        self.viewer.music.next(a.songs.len(), current, forward, ended)
    }

    fn start_song(&mut self, index: usize, cx: &mut Context<Self>) {
        self.viewer.clear(cx);
        self.session.play_song(index);
        self.refresh(cx);
    }

    pub(super) fn song_step(&mut self, forward: bool, ended: bool, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.song_index(forward, ended) else { return false };
        self.start_song(index, cx);
        true
    }

    fn song_slider(&self, volume: bool, value: f32, length: i64, cx: &mut Context<Self>) -> Div {
        let track = st::mediaPlayerPlayback;
        let view = cx.weak_entity();
        let bounds = Rc::new(Cell::new(gpui::Bounds::<gpui::Pixels>::default()));
        let place = bounds.clone();
        let change = move |x: gpui::Pixels, cx: &mut gpui::App| {
            let b = bounds.get();
            let part = (f32::from(x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 1.);
            let _ = view.update(cx, |v, cx| {
                if volume {
                    v.viewer.music.volume = part;
                    if let Some(player) = &v.viewer.player { player.volume(part); }
                } else if let Some(player) = &v.viewer.player {
                    player.seek(Duration::from_secs_f32(part * length.max(0) as f32));
                }
                cx.notify();
            });
        };
        let drag = change.clone();
        div().relative().flex_shrink_0().cursor_pointer()
            .h(px(track.fullWidth))
            .when(volume, |s| s.w(px(st::mediaPlayerPanelVolumeWidth)))
            .when(!volume, |s| s.absolute().bottom_0().left_0().right_0())
            .child(div().absolute().left_0().right_0().bottom_0().h(px(track.lineWidth))
                .bg(color(track.inactiveFg))
                .child(div().h_full().w(gpui::relative(value.clamp(0., 1.))).bg(color(track.activeFg))))
            .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| ()).absolute().inset_0())
            .on_mouse_down(gpui::MouseButton::Left, move |e, _, cx| change(e.position.x, cx))
            .on_mouse_move(move |e, _, cx| if e.dragging() { drag(e.position.x, cx); })
    }

    pub(super) fn music_bar(&self, file: &Media, width: f32, cx: &mut Context<Self>) -> Div {
        let music = &self.viewer.music;
        let a = &self.session.attachments;
        let elapsed = self.viewer.played().as_secs_f32();
        let wide = width >= st::mediaPlayerWideWidth;
        let order = match music.order {
            Order::Normal => st::mediaPlayerReverseDisabledIcon,
            Order::Reverse => st::mediaPlayerReverseIcon,
            Order::Shuffle => st::mediaPlayerShuffleIcon,
        };
        let repeat = match music.repeat {
            Cycle::None => st::mediaPlayerRepeatDisabledIcon,
            Cycle::One => st::mediaPlayerRepeatOneIcon,
            Cycle::All => st::mediaPlayerRepeatButton.icon,
        };
        let step = |forward: bool, cx: &mut Context<Self>| {
            let (id, mut button, disabled) = if forward {
                ("song-next", st::mediaPlayerNextButton, st::mediaPlayerNextDisabledIcon)
            } else {
                ("song-prev", st::mediaPlayerPreviousButton, st::mediaPlayerPreviousDisabledIcon)
            };
            if self.song_index(forward, false).is_none() { button.icon = disabled; }
            icon_button(id, button).on_click(cx.listener(move |v, _, _, cx| { v.song_step(forward, false, cx); }))
        };
        let play = st::mediaPlayerPlayButton;
        let paused = !self.viewer.has_player() || self.viewer.paused();
        let speed = st::mediaPlayerSpeedButton;
        let title = if self.viewer.failed {
            self.preferences.text("Формат не поддерживается", "Unsupported format").to_owned()
        } else { file.title.clone() };
        let bar = div().relative().flex().flex_shrink_0().items_center()
            .h(px(st::mediaPlayerHeight + st::lineWidth)).pl(px(st::mediaPlayerPlayLeft))
            .pb(px(st::mediaPlayerPlayback.lineWidth)).gap(px(st::mediaPlayerPlaySkip))
            .bg(color(st::mediaPlayerBg))
            .child(step(false, cx))
            .child(div().id("song-play").cursor_pointer().flex_shrink_0()
                .w(px(play.size.width)).h(px(play.size.height)).flex().items_center().justify_center()
                .child(glyph_of(if paused { st::overviewSongPlay } else { st::overviewSongPause },
                    st::mediaPlayerActiveFg.rgba()))
                .on_click(cx.listener(|v, _, _, cx| {
                    if v.viewer.failed && let Some(i) = v.session.attachments.songs.iter().position(|(id, _)| Some(*id) == v.session.attachments.origin) {
                        return v.start_song(i, cx);
                    }
                    v.viewer.toggle();
                    cx.notify();
                })))
            .child(step(true, cx))
            .child(div().id("song-list").ml(px(st::mediaPlayerPadding)).flex().flex_1().min_w_0().cursor_pointer()
                .child(line(st::mediaPlayerName.style.font).flex().min_w_0().text_color(color(st::windowFg)).child(elided(title)))
                .on_click(cx.listener(|v, _, _, cx| {
                    v.viewer.music.panel = !v.viewer.music.panel;
                    cx.notify();
                })))
            .when(wide, |s| s.child(line(st::mediaPlayerTime.font).text_color(color(st::mediaPlayerTime.textFg))
                .child(message::duration(elapsed as i64))))
            .child(icon_button("song-volume", st::IconButton {
                icon: if music.volume == 0. { st::mediaPlayerVolumeIcon0 } else if music.volume < 0.5 {
                    st::mediaPlayerVolumeIcon1
                } else { st::mediaPlayerVolumeToggle.icon }, ..st::mediaPlayerVolumeToggle
            }).on_click(cx.listener(|v, _, _, cx| {
                let volume = if v.viewer.music.volume > 0. { 0. } else { 1. };
                v.viewer.music.volume = volume;
                if let Some(player) = &v.viewer.player { player.volume(volume); }
                cx.notify();
            })))
            .when(wide, |s| s.child(self.song_slider(true, music.volume, 0, cx)))
            .child(div().id("song-rate").cursor_pointer().flex_shrink_0().flex().items_center().justify_center()
                .w(px(speed.size.width)).h(px(speed.size.height)).text_color(color(speed.activeFg))
                .child(line(speed.font).child(format!("{}×", music.rate)))
                .on_click(cx.listener(|v, _, _, cx| {
                    let rate = [0.5, 1., 1.2, 1.5, 1.7, 2.].into_iter().find(|&r| r > v.viewer.music.rate + 0.01).unwrap_or(0.5);
                    v.viewer.music.rate = rate;
                    if let Some(player) = &v.viewer.player { player.rate(rate); }
                    cx.notify();
                })))
            .child(icon_button("song-order", st::IconButton { icon: order, ..st::mediaPlayerOrderButton })
                .on_click(cx.listener(|v, _, _, cx| {
                    let music = &mut v.viewer.music;
                    music.order = match music.order {
                        Order::Normal => Order::Reverse,
                        Order::Reverse => { music.shuffle = RandomState::new(); Order::Shuffle }
                        Order::Shuffle => Order::Normal,
                    };
                    cx.notify();
                })))
            .child(icon_button("song-repeat", st::IconButton { icon: repeat, ..st::mediaPlayerRepeatButton })
                .on_click(cx.listener(|v, _, _, cx| {
                    v.viewer.music.repeat = match v.viewer.music.repeat {
                        Cycle::None => Cycle::One, Cycle::One => Cycle::All, Cycle::All => Cycle::None,
                    };
                    cx.notify();
                })))
            .child(icon_button("song-close", st::mediaPlayerClose).on_click(cx.listener(|v, _, _, cx| v.close_media(cx))))
            .child(self.song_slider(false, elapsed / file.duration.max(1) as f32, file.duration, cx));
        if !music.panel || a.songs.is_empty() { return bar; }
        let look = st::mediaPlayerFileLayout;
        let size = look.songThumbSize;
        let list = div().id("songs").occlude().bg(color(st::mediaPlayerBg)).shadow_lg()
            .w(px(st::mediaPlayerPanelWidth.min(width))).max_h(px(st::mediaPlayerListHeightMax)).overflow_y_scroll()
            .children(a.songs.iter().enumerate().map(|(i, (id, song))| {
                let selected = a.playing(song.id, *id);
                div().id(("play-song", i)).cursor_pointer().flex().items_center()
                    .gap(px(look.songPadding.right)).px(px(look.songPadding.left))
                    .h(px(size + look.songPadding.top + look.songPadding.bottom))
                    .when(selected, |s| s.bg(color(st::windowBgOver)))
                    .hover(|s| s.bg(color(st::windowBgOver)))
                    .child(div().relative().size(px(size)).rounded_full().flex_shrink_0().bg(color(look.songIconBg))
                        .flex().items_center().justify_center()
                        .when(song.thumb.is_some() || song.mini.is_some(), |s| s.child(div().absolute().inset_0()
                            .child(self.viewer.picture(song.thumb.unwrap_or(-song.id), song.mini.clone(), [size / 2.; 4], false)))
                            .child(div().absolute().inset_0().rounded_full().bg(color(st::msgDateImgBg))))
                        .child(glyph(if selected && !paused { st::overviewSongPause } else { st::overviewSongPlay })))
                    .child(div().min_w_0().flex_1().text_color(color(st::windowFg))
                        .child(line(st::semiboldFont).flex().child(elided(song.title.clone())))
                        .child(line(st::normalFont).text_color(color(st::windowSubTextFg)).child(message::duration(song.duration))))
                    .on_click(cx.listener(move |v, _, _, cx| v.start_song(i, cx)))
            }));
        bar.child(div().absolute().top(px(st::mediaPlayerHeight)).left_0().child(gpui::deferred(list)))
    }
}

pub(in crate::live_window) fn check_order() {
    let mut m = Music::default();
    assert_eq!(m.next(4, 3, true, true), None);
    m.repeat = Cycle::One;
    assert_eq!(m.next(4, 2, true, true), Some(2));
    assert_eq!(m.next(4, 2, true, false), Some(3));
    m.repeat = Cycle::All;
    m.order = Order::Reverse;
    assert_eq!(m.next(4, 0, true, true), Some(3));
    m.order = Order::Shuffle;
    for i in 0..4 {
        let j = m.next(4, i, true, true).unwrap();
        assert_ne!(i, j);
        assert_eq!(m.next(4, j, false, false), Some(i));
    }
}

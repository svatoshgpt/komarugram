use super::visuals::*;
mod music;
pub(super) use music::check_order;
use super::*;
use gpui::{ObjectFit, RenderImage, canvas, img};
use komaru_desktop::playback::{self as player, Event, Player, Repeat};
use komaru_desktop::telegram::{Kind, Media};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

fn rounded(image: gpui::Img, corners: [f32; 4]) -> gpui::Img {
    image
        .size_full()
        .object_fit(ObjectFit::Cover)
        .rounded_tl(px(corners[0]))
        .rounded_tr(px(corners[1]))
        .rounded_br(px(corners[2]))
        .rounded_bl(px(corners[3]))
}

type Tile = (i64, Option<Arc<str>>);
const BLURRED: i64 = 1 << 33;

fn tile_file(key: i64) -> i64 {
    if key > i32::MAX as i64 { key - BLURRED } else { key }
}

#[derive(Default)]
pub(super) struct Viewer {
    #[cfg(debug_assertions)]
    pub(super) fixtures: Vec<std::path::PathBuf>,
    pub(super) reveals: super::spoiler::Reveals,
    memory: player::Memory,
    sampling: bool,
    panel: player::PanelUsage,
    panel_open: bool,
    monitor: Option<gpui::Task<()>>,
    painted: Rc<RefCell<Vec<Tile>>>,
    emoji: emoji::Motion,
    cache: HashMap<i64, Option<Arc<RenderImage>>>,
    decoding: HashMap<i64, Arc<AtomicBool>>,
    animation_visible: Rc<Cell<bool>>,
    player: Option<Player>,
    music: music::Music,
    frame: Option<Arc<RenderImage>>,
    token: u64,
    playing: Option<i64>,
    failed: bool,
    /// Pictures of messages in their real sizes.
    sharp: HashMap<Exact, Option<Arc<RenderImage>>>,
    sharp_wanted: Rc<RefCell<Vec<Exact>>>,
    /// GIFs that are played where they stand, by their files.
    loops: HashMap<i64, Loop>,
    loop_serial: u64,
    moving: Rc<RefCell<Vec<Moving>>>,
    /// They stand still, the window is not active.
    pub(super) quiet: bool,
}

/// A file and a size in real pixels.
type Exact = (i64, u32, u32);

/// What has to move now.
#[derive(Clone, Copy)]
struct Moving {
    id: i64,
    side: u32,
    lottie: bool,
    webm: bool,
    times: Repeat,
}

struct Loop {
    serial: u64,
    side: u32,
    times: Repeat,
    player: Option<Player>,
    frame: Option<Arc<RenderImage>>,
}

/// As many pictures are kept for the screen.
const VISIBLE: usize = 160;
/// As many are played at once, stickers are much lighter than videos.
const LOOPS: usize = 24;
const STICKERS: usize = 90;

impl Viewer {
    pub(super) fn clear(&mut self, _: &mut Context<LiveWindow>) {
        self.player = None;
        self.music.position = None;
        self.music.panel = false;
        self.playing = None;
        self.failed = false;
        self.token += 1;
        if let Some(frame) = self.frame.take() {
            widgets::bury(frame);
        }
    }

    pub(super) fn reset(&mut self, cx: &mut Context<LiveWindow>) {
        self.clear(cx);
        self.reveals = Default::default();
        self.monitor = None;
        self.panel = Default::default();
        self.painted = Default::default();
        self.emoji = Default::default();
        for own in self.sharp.drain().filter_map(|(_, own)| own) {
            widgets::bury(own);
        }
        for own in self.loops.drain().filter_map(|(_, own)| own.frame) {
            widgets::bury(own);
        }
        for cancel in self.decoding.values() {
            cancel.store(true, Ordering::Relaxed);
        }
        for (_, frame) in self.cache.drain() {
            if let Some(frame) = frame {
                widgets::bury(frame);
            }
        }
    }

    pub(super) fn usage(&self, english: bool) -> String {
        let buffers = self.cache.values().flatten().chain(self.frame.iter());
        let bytes = buffers
            .clone()
            .filter_map(|image| image.as_bytes(0))
            .map(|data| data.len())
            .sum::<usize>();
        let count = buffers.count();
        let mib = bytes as f64 / 1048576.;
        let pending = self.decoding.len();
        let stats = player::usage();
        let (gifs, players, queued) = (stats.gifs, stats.video_players, usize::from(stats.queued));
        let media = if english {
            format!(
                "Frames in memory: {count} · {mib:.1} MiB\nThumbnail decoding tasks: {pending}\nGIF decoders: {gifs} · Video players: {players} · Queued: {queued}"
            )
        } else {
            format!(
                "Кадры в памяти: {count} · {mib:.1} МБ\nЗадачи декодирования миниатюр: {pending}\nGIF-декодеры: {gifs} · Видеоплееры: {players} · В очереди: {queued}"
            )
        };
        [media, self.memory.label(english), self.panel.label(english)]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(super) fn current_frame(&self) -> Option<&Arc<RenderImage>> {
        self.frame.as_ref()
    }

    pub(super) fn has_player(&self) -> bool {
        self.player.is_some()
    }

    pub(super) fn paused(&self) -> bool {
        self.player.as_ref().is_some_and(|player| player.paused)
    }

    /// How long the open file is played.
    pub(super) fn played(&self) -> Duration {
        self.music.position.unwrap_or_else(|| self.player.as_ref().map_or(Duration::ZERO, Player::played))
    }

    pub(super) fn toggle(&mut self) {
        if let Some(player) = &mut self.player {
            player.pause();
        }
    }

    /// A GIF that plays by itself over its picture, large files wait for a click.
    pub(super) fn looped(
        &self,
        media: &Media,
        corners: [f32; 4],
        preferences: komaru_desktop::preferences::Preferences,
    ) -> Option<Div> {
        const MOST: i64 = 10 * 1024 * 1024;
        let fits = media.kind == Kind::Animation || media.note && media.kind == Kind::Video;
        if !fits || media.bytes > MOST || preferences.no_animations {
            return None;
        }
        self.moving_part(media, corners, Repeat::Forever)
    }

    /// A sticker, it moves over its first picture.
    pub(super) fn sticker(&self, media: &Media, times: Repeat, preferences: komaru_desktop::preferences::Preferences) -> Div {
        if times == Repeat::Once && !media.lottie {
            let id = media.thumb.unwrap_or(-media.id);
            if let Some(picture) = emoji::panel_picture(id) {
                return picture;
            }
            let image = self.image(id);
            let painted = self.painted.clone();
            let mini = media.mini.clone();
            return div().size_full().child(canvas(|_, _, _| (), move |bounds, _, window, _| {
                if bounds.intersects(&window.content_mask().bounds) {
                    painted.borrow_mut().push((id, mini));
                    if let Some(image) = image {
                        let _ = window.paint_image(bounds, Default::default(), image, 0, false);
                    }
                }
            }).size_full());
        }
        let times = if preferences.no_animations { Repeat::Never } else { times };
        let own = media.lottie.then(|| self.moving_part(media, [0.; 4], times)).flatten();
        let base = div().size_full().relative();
        // They are not solid, both can not be shown.
        let first = (own.is_none() || !self.loop_shown(media.id))
            .then(|| self.picture(media.thumb.unwrap_or(-media.id), media.mini.clone(), [0.; 4], false));
        base.children(first).children(own)
    }

    /// What a sticker looks like now.
    pub(super) fn shown(&self, media: &Media) -> Option<Arc<RenderImage>> {
        let moving = self.loops.get(&media.id).and_then(|own| own.frame.clone());
        moving.or_else(|| self.image(media.thumb.unwrap_or(-media.id)))
    }

    /// Plays it once more when it has stopped.
    pub(super) fn again(&mut self, id: i64) {
        if let Some(own) = self.loops.get_mut(&id).filter(|own| own.player.is_some() && own.times == Repeat::Once) {
            own.side = 0;
            widgets::again();
        }
    }

    fn moving_part(&self, media: &Media, corners: [f32; 4], times: Repeat) -> Option<Div> {
        let own = self.loops.get(&media.id);
        if own.is_some_and(|own| own.player.is_none()) {
            return None;
        }
        let (id, lottie, webm, moving) = (media.id, media.lottie, media.webm, self.moving.clone());
        let frame = own.and_then(|own| own.frame.clone());
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            if bounds.intersects(&window.content_mask().bounds) {
                                let side = f32::from(bounds.size.width.max(bounds.size.height));
                                let side = (side * window.scale_factor()) as u32;
                                moving.borrow_mut().push(Moving { id, side: side.clamp(16, 960), lottie, webm, times });
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .children(frame.map(|frame| rounded(img(frame), corners))),
        )
    }

    #[cfg(debug_assertions)]
    pub(super) fn loops_shown(&self) -> usize {
        self.loops.values().filter(|own| own.frame.is_some()).count()
    }

    #[cfg(debug_assertions)]
    pub(super) fn moving_files(&self) -> Vec<(i64, bool)> {
        self.moving.borrow().iter().map(|own| (own.id, own.lottie)).collect()
    }

    pub(super) fn loop_shown(&self, id: i64) -> bool {
        self.loops.get(&id).is_some_and(|own| own.frame.is_some())
    }

    /// What is played now over its picture.
    pub(super) fn playing_frame(&self, corners: [f32; 4]) -> Option<gpui::AnyElement> {
        let mark = self.mark_animation();
        let frame = self.frame.clone().map(|frame| rounded(img(frame), corners));
        Some(div().absolute().inset_0().overflow_hidden().child(mark).children(frame).into_any_element())
    }

    pub(super) fn concealed(&self, media: &Media, corners: [f32; 4], reveal: Option<super::spoiler::Reveal>) -> Div {
        let key = BLURRED + media.thumb.unwrap_or(-media.id);
        let painted = self.painted.clone();
        let mini = media.mini.clone();
        div().absolute().inset_0()
            .child(canvas(|_, _, _| (), move |bounds, _, window, _| {
                if bounds.intersects(&window.content_mask().bounds) {
                    painted.borrow_mut().push((key, mini.clone()));
                }
            }).absolute().inset_0())
            .child(super::spoiler::overlay(self.image(key), corners, reveal, self.quiet))
    }

    /// A small picture of a file, it is loaded when it is on the screen.
    pub(super) fn picture(
        &self,
        id: i64,
        mini: Option<Arc<str>>,
        corners: [f32; 4],
        back: bool,
    ) -> Div {
        if !back && corners == [0.; 4] && let Some(picture) = emoji::panel_picture(id) {
            return picture;
        }
        let painted = self.painted.clone();
        let image = self.cache.get(&id).cloned().flatten();
        let base = div().size_full().relative().overflow_hidden();
        let base = base.when(back && image.is_none(), |s| {
            s.bg(original::color(komaru_style::windowBgOver))
                .rounded_tl(px(corners[0]))
                .rounded_tr(px(corners[1]))
                .rounded_br(px(corners[2]))
                .rounded_bl(px(corners[3]))
        });
        base.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    if bounds.intersects(&window.content_mask().bounds) {
                        painted.borrow_mut().push((id, mini.clone()));
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .children(image.map(|image| rounded(img(image), corners)))
    }

    /// A picture that is drawn pixel by pixel, over the one that is loaded first.
    pub(super) fn sharp(&self, media: &Media, size: (f32, f32), corners: [f32; 4]) -> Option<Div> {
        let file = media.view.or(media.thumb)?;
        let real = |side: f32| (side * original::ui_scale() * original::real_scale()).round().max(1.) as u32;
        let key = (file, real(size.0), real(size.1));
        let wanted = self.sharp_wanted.clone();
        let image = self.sharp.get(&key).cloned().flatten();
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            if bounds.intersects(&window.content_mask().bounds) {
                                wanted.borrow_mut().push(key);
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
                .children(image.map(|image| rounded(img(image), corners))),
        )
    }

    pub(super) fn image(&self, id: i64) -> Option<Arc<RenderImage>> {
        self.cache.get(&id).cloned().flatten()
    }

    fn mark_animation(&self) -> impl IntoElement {
        let visible = self.animation_visible.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                if bounds.intersects(&window.content_mask().bounds) {
                    visible.set(true);
                }
            },
        )
        .absolute()
        .size_full()
    }
}

impl LiveWindow {
    pub(super) fn sample_memory(&mut self, cx: &mut Context<Self>) {
        if self.viewer.sampling {
            return;
        }
        self.viewer.sampling = true;
        cx.spawn(async move |view, cx| {
            loop {
                let sample = cx
                    .background_executor()
                    .spawn(async { player::Memory::sample() })
                    .await;
                if view
                    .update(cx, |v, cx| {
                        if !v.settings || v.section != settings::Section::Advanced {
                            v.viewer.sampling = false;
                            return false;
                        }
                        v.viewer.memory = sample;
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    pub(super) fn observe_tiles(&mut self, cx: &mut Context<Self>) {
        let painted = Rc::new(RefCell::new(Vec::new()));
        self.viewer.painted = painted.clone();
        let moving = Rc::new(RefCell::new(Vec::new()));
        self.viewer.moving = moving.clone();
        let wanted = Rc::new(RefCell::new(Vec::new()));
        self.viewer.sharp_wanted = wanted.clone();
        self.viewer.animation_visible = Rc::default();
        let token = self.viewer.token;
        let weak = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = weak.update(cx, |v, cx| {
                if Rc::ptr_eq(&v.viewer.painted, &painted) {
                    if v.viewer.token == token
                        && v.session
                            .stop_hidden_animation(v.viewer.animation_visible.get())
                    {
                        v.viewer.clear(cx);
                        cx.notify();
                    }
                    v.sync_tiles(&painted.borrow(), &moving.borrow(), &wanted.borrow(), cx);
                    let still = v.preferences.no_animations || v.viewer.quiet;
                    v.viewer.emoji.sync(&v.session, still, cx);
                    v.sync_sharp(&wanted.borrow(), cx);
                    v.sync_loops(&moving.borrow(), cx);
                }
            });
        });
    }

    /// Plays GIFs that are on the screen and stops others.
    fn sync_loops(&mut self, moving: &[Moving], cx: &mut Context<Self>) {
        let mut wanted: HashMap<i64, Moving> = HashMap::new();
        let mut counts = [0, 0];
        for part in moving {
            if let Some(own) = wanted.get_mut(&part.id) {
                own.side = own.side.max(part.side);
                if part.times == Repeat::Forever {
                    own.times = part.times;
                }
            } else {
                let light = usize::from(part.lottie && !part.webm);
                if counts[light] < [LOOPS, STICKERS][light] {
                    counts[light] += 1;
                    wanted.insert(part.id, *part);
                }
            }
        }
        self.viewer.loops.retain(|id, own| {
            if wanted.contains_key(id) {
                return true;
            }
            if let Some(frame) = own.frame.take() {
                widgets::bury(frame);
            }
            // The ones that can not be played are remembered.
            own.player.is_none()
        });
        let quiet = self.viewer.quiet || self.over_window().is_some();
        for own in self.viewer.loops.values_mut() {
            if let Some(player) = own.player.as_mut().filter(|player| player.paused != quiet) {
                player.pause();
            }
        }
        if quiet {
            return;
        }
        for (id, Moving { side, lottie, times, .. }) in wanted {
            let Some(Some(path)) = self.session.attachments.previews.get(&id) else {
                continue;
            };
            // Lines are drawn anew for a larger place.
            let old = self.viewer.loops.get_mut(&id);
            if old.as_ref().is_some_and(|old| old.player.is_none() || !lottie || old.side >= side && old.times == times) {
                continue;
            }
            let frame = old.and_then(|old| old.frame.take());
            self.viewer.loop_serial += 1;
            let serial = self.viewer.loop_serial;
            let (player, events) = Player::repeated(path.clone(), side, times);
            self.viewer.loops.insert(id, Loop { serial, side, times, player: Some(player), frame });
            cx.spawn(async move |view, cx| {
                while let Ok(event) = events.recv().await {
                    let going = view.update(cx, |v, _| {
                        let Some(own) = v.viewer.loops.get_mut(&id).filter(|own| own.serial == serial) else {
                            return false;
                        };
                        let going = if let Event::Frame(frame) = event {
                            let frame = Arc::new(RenderImage::new([frame]));
                            if let Some(old) = own.frame.replace(frame) {
                                widgets::bury(old);
                            }
                            true
                        } else {
                            own.player = None;
                            false
                        };
                        widgets::again();
                        going
                    });
                    if going.ok() != Some(true) {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    /// Prepares pictures of messages that are on the screen.
    fn sync_sharp(&mut self, wanted: &[Exact], cx: &mut Context<Self>) {
        self.viewer.sharp.retain(|key, image| {
            // Another size of it can take its place soon.
            if wanted.contains(key) {
                return true;
            }
            if let Some(image) = image.take() {
                widgets::bury(image);
            }
            false
        });
        for key @ (id, width, height) in wanted.iter().copied() {
            let Some(Some(path)) = self.session.attachments.previews.get(&id) else {
                continue;
            };
            if self.viewer.sharp.contains_key(&key) {
                continue;
            }
            self.viewer.sharp.insert(key, None);
            let path = path.clone();
            cx.spawn(async move |view, cx| {
                let image =
                    cx.background_executor().spawn(async move { player::exact(&path, width, height) }).await;
                let _ = view.update(cx, |v, cx| {
                    if let (Some(own), Some(image)) = (v.viewer.sharp.get_mut(&key), image) {
                        *own = Some(Arc::new(RenderImage::new([image])));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn sync_tiles(&mut self, tiles: &[Tile], moving: &[Moving], sharp: &[Exact], cx: &mut Context<Self>) {
        // One picture can stand in many places.
        let mut known = HashSet::new();
        let tiles: Vec<Tile> = tiles.iter().filter(|tile| known.insert(tile.0)).cloned().collect();
        let ids = tiles.iter().take(VISIBLE).map(|t| t.0).collect::<HashSet<_>>();
        for (id, cancel) in &self.viewer.decoding {
            if !ids.contains(id) {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        self.viewer.cache.retain(|id, image| {
            if ids.contains(id) {
                return true;
            }
            if let Some(frame) = image.take() {
                widgets::bury(frame);
            }
            false
        });
        let animations = self.viewer.emoji.files();
        if self.connection.is_none() {
            #[cfg(debug_assertions)]
            if !self.viewer.fixtures.is_empty() {
                let gifs = moving.iter().map(|own| own.id);
                self.load_fixture_previews(tiles.iter().take(VISIBLE).map(|t| tile_file(t.0))
                    .chain(animations).chain(sharp.iter().map(|key| key.0)).chain(gifs));
            } else {
                return;
            }
            #[cfg(not(debug_assertions))]
            return;
        } else {
            self.session.previews(
                &tiles
                    .iter()
                    .take(VISIBLE)
                    .map(|t| tile_file(t.0))
                    .filter(|id| *id > 0)
                    .chain(animations)
                    .chain(sharp.iter().map(|key| key.0))
                    .chain(moving.iter().map(|own| own.id))
                    .collect::<Vec<_>>(),
            );
            self.flush_requests(cx);
        }
        for (id, mini) in tiles.iter().take(VISIBLE) {
            let id = *id;
            if self.viewer.decoding.len() >= 6 {
                break;
            }
            let file = tile_file(id);
            let path = if file < 0 {
                None
            } else if let Some(path) = self.session.attachments.previews.get(&file) {
                path.clone()
            } else {
                continue;
            };
            if self.viewer.cache.contains_key(&id) || self.viewer.decoding.contains_key(&id) {
                continue;
            }
            let cancel = Arc::new(AtomicBool::new(false));
            self.viewer.decoding.insert(id, cancel.clone());
            let check = cancel.clone();
            let mini = mini.clone();
            let poster = emoji::needs_poster(id).then(|| {
                (komaru_style::largeEmojiSize * original::ui_scale() * original::real_scale()).ceil() as u32
            });
            cx.spawn(async move |view, cx| {
                let image = cx
                    .background_executor()
                    .spawn(async move {
                        if check.load(Ordering::Relaxed) {
                            return None;
                        }
                        path.as_ref()
                            .and_then(|p| match poster {
                                Some(side) => emoji::first(p, side),
                                None => player::photo(p, true),
                            })
                            .or_else(|| player::mini(mini.as_deref()?))
                            .map(|frame| if file == id { frame } else { super::spoiler::blur(frame) })
                    })
                    .await;
                let _ = view.update(cx, |v, cx| {
                    v.viewer.decoding.remove(&id);
                    if !cancel.load(Ordering::Relaxed)
                        && v.viewer.painted.borrow().iter().any(|t| t.0 == id)
                    {
                        v.viewer
                            .cache
                            .insert(id, image.map(|f| Arc::new(RenderImage::new([f]))));
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn close_media(&mut self, cx: &mut Context<Self>) {
        self.viewer.clear(cx);
        self.session.stop_media();
        self.refresh(cx);
    }

    fn monitor_panel(&mut self, open: bool, cx: &mut Context<Self>) {
        if open {
            self.viewer.panel = Default::default();
        }
        self.viewer.monitor = Some(cx.spawn(async move |view, cx| {
            if !open {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
            }
            loop {
                let sample = cx
                    .background_executor()
                    .spawn(async { player::Memory::sample() })
                    .await;
                if view
                    .update(cx, |v, cx| {
                        if open {
                            let stats = player::usage();
                            v.viewer.panel.record(
                                sample,
                                v.viewer.decoding.len(),
                                stats.gifs + stats.video_players,
                            );
                        } else {
                            v.viewer.panel.finish(sample);
                        }
                        if v.settings {
                            cx.notify();
                        }
                    })
                    .is_err()
                    || !open
                {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }));
    }

    pub(super) fn update_player(&mut self, cx: &mut Context<Self>) {
        let open = self.session.attachments.open;
        if self.connection.is_some() && open != self.viewer.panel_open {
            self.viewer.panel_open = open;
            self.monitor_panel(open, cx);
        }
        let a = &self.session.attachments;
        let Some(media) = a.active.as_ref() else {
            if self.viewer.playing.is_some() {
                self.viewer.clear(cx);
            }
            return;
        };
        let path = a.ready.clone();
        #[cfg(debug_assertions)]
        let path = path.or_else(|| {
            (self.connection.is_none() && media.kind == Kind::Audio && !media.note
                && std::env::args().any(|arg| arg == "--music"))
                .then(|| std::env::var_os("KOMARU_MUSIC").map(std::path::PathBuf::from)).flatten()
        });
        let Some(path) = path else { return };
        if self.viewer.playing == Some(media.id) {
            return;
        }
        self.viewer.playing = Some(media.id);
        let token = self.viewer.token;
        if matches!(media.kind, Kind::Document | Kind::Sticker) {
            return;
        }
        let (player, events) = Player::start(path, media.kind);
        if media.kind == Kind::Audio && !media.note {
            player.volume(self.viewer.music.volume);
            player.rate(self.viewer.music.rate);
        }
        self.viewer.player = Some(player);
        cx.spawn(async move |view, cx| {
            while let Ok(event) = events.recv().await {
                if view
                    .update(cx, |v, cx| {
                        if v.viewer.token != token {
                            return false;
                        }
                        match event {
                            Event::Frame(frame) => {
                                if let Some(old) =
                                    v.viewer.frame.replace(Arc::new(RenderImage::new([frame])))
                                {
                                    widgets::bury(old);
                                }
                                // As often as everything that moves.
                                widgets::again();
                                return true;
                            }
                            Event::Position(at, rate) => {
                                v.viewer.music.position = Some(at);
                                if v.session.attachments.active.as_ref().is_some_and(|m| !m.note) {
                                    v.viewer.music.rate = rate;
                                }
                            }
                            Event::End => {
                                v.viewer.player = None;
                                if v.song_step(true, true, cx) {
                                    return false;
                                }
                                let active = v.session.attachments.active.as_ref();
                                if active.is_some_and(|media| media.note || media.kind == Kind::Audio) {
                                    v.close_media(cx);
                                    return false;
                                }
                            }
                            Event::Error => {
                                v.viewer.failed = true;
                                v.viewer.player = None;
                            }
                        }
                        cx.notify();
                        true
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Music, voice messages and files, by `media/player`.
    pub(super) fn player_bar(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let a = &self.session.attachments;
        let file = a.active.as_ref()?;
        if file.kind == Kind::Audio && !file.note {
            return Some(self.music_bar(file, width, cx));
        }
        if !matches!(file.kind, Kind::Audio | Kind::Document) {
            return None;
        }
        let p = self.preferences;
        let label = if a.ready.is_none() {
            p.text("Загрузка…", "Loading…").to_owned()
        } else if self.viewer.failed {
            p.text("Формат не поддерживается", "Unsupported format").to_owned()
        } else if !file.title.is_empty() {
            file.title.clone()
        } else if file.kind == Kind::Audio {
            p.text("Голосовое сообщение", "Voice message").to_owned()
        } else {
            p.text("Файл", "File").to_owned()
        };
        let mut strip = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(px(36.))
            .px_2()
            .gap_2()
            .bg(original::color(komaru_style::mediaPlayerBg))
            .border_b(px(komaru_style::lineWidth))
            .border_color(original::color(komaru_style::shadowFg));
        if let Some(player) = &self.viewer.player {
            strip = strip.child(
                action("pause", if player.paused { "play" } else { "pause" }).on_click(cx.listener(|v, _, _, cx| {
                    v.viewer.toggle();
                    cx.notify();
                })),
            );
        }
        strip = strip.child(div().flex_1().min_w_0().truncate().child(label));
        if let Some(path) = a.ready.clone() {
            strip = strip.child(
                auth_link("reveal-file", p.text("В папке", "Show in folder"))
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
        Some(strip.child(
            original::icon_button("stop-media", komaru_style::mediaPlayerClose).on_click(cx.listener(|v, _, _, cx| v.close_media(cx))),
        ))
    }

    /// Tells the texts about emoji with their own images.
    pub(super) fn show_custom(&self) {
        let known = self.session.custom.iter().filter_map(|(id, emoji)| Some((*id, (*emoji)?)));
        emoji::set_custom(known, &self.viewer.emoji, self.viewer.cache.clone(), self.viewer.painted.clone());
    }

    /// What is shown over the whole window.
    pub(super) fn over_window(&self) -> Option<&Media> {
        self.session.attachments.active.as_ref().filter(|media| {
            matches!(media.kind, Kind::Photo | Kind::Video | Kind::Animation) && !media.note
        })
    }

    /// Goes to another photo of the chat.
    fn media_step(&mut self, newer: bool, cx: &mut Context<Self>) {
        let before = self.session.attachments.origin;
        self.session.gallery_step(newer);
        if self.session.attachments.origin != before {
            self.viewer.clear(cx);
        }
        self.refresh(cx);
    }

    fn media_pause(&mut self, cx: &mut Context<Self>) {
        if self.over_window().is_none_or(|media| media.kind == Kind::Photo) {
            return;
        }
        if self.viewer.has_player() {
            self.viewer.toggle();
            cx.notify();
        } else if !self.viewer.failed && self.session.attachments.ready.is_some() {
            // It has ended, once more.
            self.viewer.clear(cx);
            self.refresh(cx);
        }
    }

    /// Keys of the viewer, others do nothing under it.
    pub(super) fn media_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        if self.over_window().is_none() {
            return false;
        }
        match key.key.as_str() {
            "escape" => self.close_media(cx),
            "left" => self.media_step(false, cx),
            "right" => self.media_step(true, cx),
            "space" => self.media_pause(cx),
            _ => return false,
        }
        true
    }

    fn save_media(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        let secret = self.session.attachments.active.as_ref().is_some_and(|own| own.secret);
        let Some(from) = self.session.attachments.ready.clone().filter(|_| !secret) else {
            return;
        };
        let folder = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
        let Some(folder) = folder.map(|home| home.join("Downloads/Telegram Desktop")) else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            std::fs::create_dir_all(&folder).ok()?;
            let stem = from.file_stem()?.to_string_lossy().into_owned();
            let extension = from.extension().map(|part| format!(".{}", part.to_string_lossy())).unwrap_or_default();
            let names = (0..1000).map(|i| match i {
                0 => format!("{stem}{extension}"),
                i => format!("{stem} ({i}){extension}"),
            });
            let to = names.map(|name| folder.join(name)).find(|to| !to.exists())?;
            std::fs::copy(&from, &to).ok()?;
            Some(())
        });
        cx.spawn(async move |view, cx| {
            let done = task.await.is_some();
            let _ = view.update(cx, |v, cx| {
                let text = if done {
                    p.text("Сохранено в «Загрузки»", "Saved to Downloads")
                } else {
                    p.text("Не удалось сохранить файл", "Could not save the file")
                };
                v.show_toast(text, cx);
            });
        })
        .detach();
    }

    /// A photo, a GIF or a video over the whole window, by
    /// `media/view/media_view_overlay_widget.cpp`.
    pub(super) fn media_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        use komaru_style as st;
        use original::{color, glyph, height, line};
        let a = &self.session.attachments;
        let file = self.over_window()?;
        let p = self.preferences;
        let photo = file.kind == Kind::Photo;
        let thumb = file.thumb.and_then(|id| self.viewer.cache.get(&id).cloned().flatten());
        let shown = self.viewer.frame.clone().or(thumb);
        let stopped = !photo && self.viewer.frame.is_some() && (self.viewer.paused() || !self.viewer.has_player());
        let fg = color(st::mediaviewControlFg);
        let row = self.session.gallery_row();

        let header = match (self.session.gallery_place(), photo) {
            (Some((n, total)), _) if self.session.showing_story() => {
                format!("{} {n} {} {total}", p.text("История", "Story"), p.text("из", "of"))
            }
            (Some((n, total)), _) if p.english => format!("Photo {n} of {total}"),
            (Some((n, total)), _) => format!("Фотография {n} из {total}"),
            (None, true) => p.text("Фотография", "Photo").to_owned(),
            (None, false) if file.kind == Kind::Animation => "GIF".to_owned(),
            (None, false) => p.text("Видео", "Video").to_owned(),
        };
        let about = row.map(|row| {
            let author = super::message::sender(row).map(|peer| self.session.peer_name(peer)).unwrap_or_default();
            let (day, today) = (super::visuals::day(row.timestamp), super::visuals::day(super::visuals::unix_now()));
            let time = super::visuals::time(row.timestamp);
            let date = if day == today {
                format!("{} {time}", p.text("сегодня в", "today at"))
            } else {
                format!("{day} {} {time}", p.text("в", "at"))
            };
            if author.is_empty() { date } else { format!("{author} • {date}") }
        });
        let caption = row.filter(|row| !row.label && !row.body.is_empty()).map(|row| row.body.clone());

        let side = |id: &'static str, newer: bool| {
            let icon = if newer { st::mediaviewRight } else { st::mediaviewLeft };
            div()
                .id(id)
                .group(id)
                .occlude()
                .absolute()
                .top(px(st::mediaviewHeaderTop))
                .bottom(px(st::mediaviewHeaderTop))
                .w(px(st::mediaviewControlSize))
                .map(|s| if newer { s.right_0() } else { s.left_0() })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(st::mediaviewIconOver))
                        .rounded_full()
                        .group_hover(id, |s| s.bg(gpui::Hsla::from(fg).opacity(0.15)))
                        .child(glyph(icon)),
                )
        };
        let small = |id: &'static str, icon: st::Icon| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .w(px(st::mediaviewIconSize.width))
                .h(px(st::mediaviewIconSize.height))
                .cursor_pointer()
                .opacity(0.8)
                .hover(|s| s.opacity(1.))
                .child(glyph(icon))
        };
        let path = a.ready.clone();
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("media-view")
                        .occlude()
                        .relative()
                        .size_full()
                        .bg(color(st::mediaviewBg))
                        .on_click(cx.listener(|v, _, _, cx| v.close_media(cx)))
                        .child(self.viewer.mark_animation())
                        .children(shown.map(|frame| {
                            // It keeps its size until the best picture is loaded.
                            let (wide, high) = (file.width.max(1) as f32, file.height.max(1) as f32);
                            let picture = div().absolute().inset_0().flex().items_center().justify_center().child(
                                img(frame)
                                    .id("media-picture")
                                    .w(gpui::px(wide / original::real_scale()))
                                    .max_w_full()
                                    .max_h_full()
                                    .map(|mut s| {
                                        s.style().aspect_ratio = Some(wide / high);
                                        s
                                    })
                                    .object_fit(ObjectFit::Contain)
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        cx.stop_propagation();
                                        if v.over_window().is_some_and(|media| media.kind == Kind::Photo) {
                                            v.close_media(cx);
                                        } else {
                                            v.media_pause(cx);
                                        }
                                    })),
                            );
                            picture
                        }))
                        .when(self.viewer.frame.is_none() && !self.viewer.failed, |s| {
                            let style = st::InfiniteRadialAnimation {
                                color: st::mediaviewControlFg,
                                thickness: 3.,
                                ..st::defaultInfiniteRadialAnimation
                            };
                            s.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(original::spinner(style, 44.)),
                            )
                        })
                        .when(stopped, |s| {
                            s.child(
                                div().absolute().inset_0().flex().items_center().justify_center().child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(px(st::msgFileLayout.thumbSize))
                                        .rounded_full()
                                        .bg(color(st::msgDateImgBg))
                                        .child(glyph(st::historyFileThumbPlay)),
                                ),
                            )
                        }),
                )
                .children(caption.map(|text| {
                    div()
                        .absolute()
                        .left(px(st::mediaviewControlSize))
                        .right(px(st::mediaviewControlSize))
                        .bottom(px(st::mediaviewHeaderTop + 8.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(600.))
                                .px(px(16.))
                                .py(px(8.))
                                .rounded(px(9.))
                                .bg(color(st::mediaviewCaptionBg))
                                .text_color(color(st::mediaviewCaptionFg))
                                .line_clamp(6)
                                .text_ellipsis()
                                .child(text),
                        )
                }))
                .when(self.session.gallery_side(false), |s| {
                    s.child(side("media-older", false).on_click(cx.listener(|v, _, _, cx| v.media_step(false, cx))))
                })
                .when(self.session.gallery_side(true), |s| {
                    s.child(side("media-newer", true).on_click(cx.listener(|v, _, _, cx| v.media_step(true, cx))))
                })
                .child(
                    div()
                        .absolute()
                        .left(px(st::mediaviewTextLeft))
                        .bottom(px(st::mediaviewTextTop - height(st::mediaviewFont)))
                        .text_color(fg)
                        .opacity(0.8)
                        .child(line(st::mediaviewThickFont).child(header))
                        .child(line(st::mediaviewFont).mt(px(3.)).children(about)),
                )
                .child(
                    div()
                        .absolute()
                        .right_0()
                        .bottom_0()
                        .flex()
                        .child(small("media-save", st::mediaviewSave).on_click(cx.listener(|v, _, _, cx| v.save_media(cx)))),
                )
                .child(
                    div()
                        .absolute()
                        .right_2()
                        .top_2()
                        .flex()
                        .items_center()
                        .gap_4()
                        .text_color(fg)
                        .children(path.map(|path| {
                            div()
                                .id("media-folder")
                                .occlude()
                                .cursor_pointer()
                                .child(p.text("Показать в папке", "Show in folder"))
                                .on_click(move |_, _, cx| cx.reveal_path(&path))
                        }))
                        .child(
                            div()
                                .id("media-close")
                                .occlude()
                                .p_2()
                                .cursor_pointer()
                                .child(glyph(st::mediaviewTitleClose))
                                .on_click(cx.listener(|v, _, _, cx| v.close_media(cx))),
                        ),
                ),
        )
    }
}

#[cfg(debug_assertions)]
impl LiveWindow {
    pub(super) fn preview_counts(&self) -> (usize, usize, i64) {
        (
            self.viewer.cache.values().flatten().count(),
            self.viewer.decoding.len(),
            self.viewer.cache.keys().max().copied().unwrap_or_default(),
        )
    }
}

//! Recording of voice messages, by `history_view_voice_record_bar.cpp`
//! and `history_view_voice_record_button.cpp`.

use super::blobs::Blobs;
use super::listen_bar::Listen;
use super::listen_math::Trim;
use super::original::*;
use super::*;
use gpui::{Bounds, DispatchPhase, MouseButton, Pixels, Point, canvas, point, size};
use komaru_desktop::playback::{Event, Player};
use komaru_desktop::voice::{self, Recording, Sound};
use komaru_style as st;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// `kMinSamples`, a shorter press only tells what to do.
const TIP: Duration = Duration::from_millis(st::universalDuration as u64 + 500);
/// `kLockArcAngle`.
const ARC: f32 = 15.;
/// `kAudioVoiceUpdateView`, the first moments do not move the lock.
const SETTLE: u64 = voice::RATE / 5;

/// Something that goes from 0 to 1 and back.
#[derive(Clone, Copy, Default)]
struct Slide {
    on: bool,
    since: Option<Instant>,
}

impl Slide {
    fn turn(&mut self, on: bool) {
        if self.on != on {
            *self = Self { on, since: Some(Instant::now()) };
        }
    }

    fn part(&self, time: i32) -> f32 {
        let part = match self.since {
            Some(since) if !widgets::still() => (since.elapsed().as_secs_f32() * 1000. / time.max(1) as f32).min(1.),
            _ => 1.,
        };
        if part < 1. {
            widgets::again();
        }
        if self.on { part } else { 1. - part }
    }
}

#[derive(Default)]
pub(super) struct Voice {
    /// When the button was pressed and the number of this press.
    press: Option<(Instant, u64)>,
    count: u64,
    recording: Option<Recording>,
    chat: (i64, i64),
    locked: bool,
    /// How close the mouse is to the lock.
    near: f32,
    shown: Slide,
    inside: Slide,
    lock: Slide,
    /// The lock becomes a button.
    stop: Slide,
    clock: String,
    since: Option<Instant>,
    blobs: Option<Rc<RefCell<Blobs>>>,
    drawn: Rc<Cell<Option<Instant>>>,
    place: Rc<Cell<Bounds<Pixels>>>,
    /// A paused one, it can be heard.
    listen: Option<Listen>,
    sound: Option<Sound>,
    paused: Slide,
    /// Another moment is chosen with the mouse.
    seeking: bool,
    /// It is going to be paused.
    pausing: bool,
    /// The part that is played: its start, its length and the file.
    player: Option<(Player, f32, f32, voice::Note)>,
    /// A picture of it without a microphone.
    demo: bool,
}

impl Voice {
    pub fn on(&self) -> bool {
        self.recording.is_some() || self.listen.is_some() || self.pausing || self.demo
    }
}

fn mix(from: st::Color, to: st::Color, part: f32) -> gpui::Rgba {
    let (a, b) = (color(from), color(to));
    let own = |a: f32, b: f32| a + (b - a) * part;
    gpui::Rgba { r: own(a.r, b.r), g: own(a.g, b.g), b: own(a.b, b.b), a: own(a.a, b.a) }
}

fn between(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// Files of messages that were sent long ago are not needed any more.
fn new_file() -> PathBuf {
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    let dir = std::env::temp_dir();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|name| name.starts_with("komarugram-voice-") && name.ends_with(".ogg"));
        let old = || entry.metadata().ok()?.modified().ok()?.elapsed().ok();
        if ours && old().is_some_and(|age| age > DAY) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    dir.join(format!("komarugram-voice-{}-{}.ogg", std::process::id(), now.as_millis()))
}

impl LiveWindow {
    fn voice_tip(&mut self, cx: &mut Context<Self>) {
        self.show_toast(
            self.preferences.text(
                "Удерживайте кнопку мыши, чтобы записать голосовое сообщение.",
                "Please hold the mouse button pressed to record a voice message.",
            ),
            cx,
        );
    }

    pub(super) fn press_voice(&mut self, cx: &mut Context<Self>) {
        if self.voice.on() || self.voice.press.is_some() || self.connection.is_none() {
            return;
        }
        if !self.session.can_send_voice() {
            let text = self.preferences.text(
                "В этой группе нельзя отправлять голосовые сообщения.",
                "Voice messages are not allowed in this group.",
            );
            return self.show_toast(text, cx);
        }
        self.voice.count += 1;
        let count = self.voice.count;
        self.voice.press = Some((Instant::now(), count));
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(Duration::from_millis(st::universalDuration as u64)).await;
            let _ = view.update(cx, |v, cx| {
                if v.voice.press.is_some_and(|(_, own)| own == count) {
                    v.start_voice(cx);
                }
            });
        })
        .detach();
    }

    fn start_voice(&mut self, cx: &mut Context<Self>) {
        let recording = match Recording::start(None) {
            Ok(recording) => recording,
            Err(_) => return self.voice_failed(cx),
        };
        self.session.stop_media();
        let voice = &mut self.voice;
        voice.recording = Some(recording);
        voice.chat = (self.session.history.chat, self.session.history.topic);
        self.show_voice();
        cx.notify();
    }

    fn show_voice(&mut self) {
        let voice = &mut self.voice;
        (voice.locked, voice.near, voice.stop) = (false, 0., Slide::default());
        (voice.listen, voice.sound, voice.player, voice.paused) = (None, None, None, Slide::default());
        voice.since = Some(Instant::now());
        voice.shown.turn(true);
        voice.inside = Slide { on: true, since: None };
        voice.lock = Slide { on: true, since: Some(Instant::now()) };
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        voice.blobs = Some(Rc::new(RefCell::new(Blobs::new(seed.as_nanos() as u64))));
        voice.drawn.set(None);
    }

    fn voice_failed(&mut self, cx: &mut Context<Self>) {
        self.stop_voice(false, cx);
        self.show_toast(
            self.preferences.text("Не удалось открыть микрофон.", "Could not open the microphone."),
            cx,
        );
    }

    /// Ends it, a sent one waits for its file in another thread.
    pub(super) fn stop_voice(&mut self, send: bool, cx: &mut Context<Self>) {
        let voice = &mut self.voice;
        voice.press = None;
        voice.demo = false;
        voice.count += 1;
        voice.shown.turn(false);
        voice.lock.turn(false);
        voice.pausing = false;
        voice.player = None;
        let (listen, sound) = (voice.listen.take(), voice.sound.take());
        cx.notify();
        let recording = voice.recording.take();
        if !send {
            return;
        }
        if let (Some(listen), Some(mut sound)) = (listen, sound) {
            if !listen.trim.is_full() {
                sound.cut(listen.trim.samples(sound.samples()));
            }
            return self.send_sound(sound, cx);
        }
        let Some(recording) = recording else { return };
        let place = voice.chat;
        let sound = cx.background_executor().spawn(async move { recording.finish(true) });
        cx.spawn(async move |view, cx| {
            let sound = sound.await;
            let _ = view.update(cx, |v, cx| match sound {
                Ok(sound) if (v.session.history.chat, v.session.history.topic) == place => v.send_sound(sound, cx),
                Ok(_) => {}
                Err(_) => v.voice_failed(cx),
            });
        })
        .detach();
    }

    fn send_sound(&mut self, sound: Sound, cx: &mut Context<Self>) {
        match sound.save(new_file(), 0..u64::MAX) {
            Ok(Some(note)) => {
                use base64::Engine;
                let (path, duration, waveform) = note.keep();
                let waveform = base64::engine::general_purpose::STANDARD.encode(voice::pack(&waveform));
                self.session.send_voice(&path, duration, &waveform);
                self.refresh(cx);
            }
            Ok(None) => self.voice_tip(cx),
            Err(error) => self.show_toast(error.to_string(), cx),
        }
    }

    /// The button over the send one: a pause and going on after it.
    fn press_lock(&mut self, cx: &mut Context<Self>) {
        let voice = &mut self.voice;
        if !voice.locked || voice.pausing || voice.stop.part(st::universalDuration) < 1. {
            return;
        }
        if let (Some(listen), Some(mut sound)) = (voice.listen.take(), voice.sound.take()) {
            voice.player = None;
            if !listen.trim.is_full() {
                sound.cut(listen.trim.samples(sound.samples()));
            }
            voice.paused.turn(false);
            voice.since = Some(Instant::now());
            match Recording::start(Some(sound)) {
                Ok(recording) => voice.recording = Some(recording),
                Err(_) => return self.voice_failed(cx),
            }
            return cx.notify();
        }
        let Some(recording) = voice.recording.take() else { return };
        voice.pausing = true;
        let count = voice.count;
        let sound = cx.background_executor().spawn(async move { recording.finish(false) });
        cx.spawn(async move |view, cx| {
            let sound = sound.await;
            let _ = view.update(cx, |v, cx| {
                if v.voice.count != count {
                    // It was cancelled meanwhile.
                    return;
                }
                v.voice.pausing = false;
                let Ok(sound) = sound else { return v.voice_failed(cx) };
                let waveform = sound.waveform();
                if waveform.is_empty() {
                    v.stop_voice(false, cx);
                    return v.voice_tip(cx);
                }
                v.voice.listen = Some(Listen {
                    waveform,
                    duration: sound.samples() * 1000 / voice::RATE,
                    trim: Trim::full(),
                    progress: 0.,
                    playing: false,
                    moving: None,
                    place: Default::default(),
                });
                v.voice.sound = Some(sound);
                v.voice.paused.turn(true);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn delete_note(&mut self, cx: &mut Context<Self>) {
        self.stop_voice(false, cx);
    }

    fn play_from(&mut self, from: f32, cx: &mut Context<Self>) {
        self.session.stop_media();
        let voice = &mut self.voice;
        voice.player = None;
        let (Some(listen), Some(sound)) = (&mut voice.listen, &voice.sound) else { return };
        let total = sound.samples();
        let till = listen.trim.right;
        // The file starts at the edge of a packet and has at least a second.
        let second = voice::RATE as f32 * 1.05 / total.max(1) as f32;
        let from = from.clamp(listen.trim.left, till.max(listen.trim.left)).min((till - second).max(0.));
        let part = Trim { left: from, right: till }.samples(total);
        let Ok(Some(note)) = sound.save(new_file(), part) else { return };
        let (player, events) = Player::start(note.path.clone(), komaru_desktop::telegram::Kind::Audio);
        listen.playing = true;
        listen.progress = from;
        voice.count += 1;
        let count = voice.count;
        voice.player = Some((player, from, till - from, note));
        cx.spawn(async move |view, cx| {
            while let Ok(event) = events.recv().await {
                if matches!(event, Event::End | Event::Error) {
                    break;
                }
            }
            let _ = view.update(cx, |v, cx| {
                if v.voice.count == count && v.voice.player.take().is_some() {
                    if let Some(listen) = &mut v.voice.listen {
                        (listen.playing, listen.progress) = (false, listen.trim.left);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn play_note(&mut self, cx: &mut Context<Self>) {
        let Some(listen) = &mut self.voice.listen else { return };
        if let Some((player, ..)) = &mut self.voice.player {
            player.pause();
            listen.playing = !player.paused;
            return cx.notify();
        }
        let from = listen.progress;
        self.play_from(from, cx);
    }

    pub(super) fn note_started(&self) -> bool {
        self.voice.player.is_some()
    }

    /// The sound goes on from there when the mouse is released.
    pub(super) fn seek_note(&mut self, part: f32, done: bool, cx: &mut Context<Self>) {
        let voice = &mut self.voice;
        voice.seeking = !done && voice.player.is_some();
        let (Some(listen), true) = (&mut voice.listen, voice.player.is_some()) else { return };
        let part = part.clamp(listen.trim.left, listen.trim.right);
        listen.progress = part;
        if done {
            if listen.playing {
                return self.play_from(part, cx);
            }
            voice.player = None;
        }
        cx.notify();
    }

    pub(super) fn trim_note(&mut self, left_edge: bool, part: f32, cx: &mut Context<Self>) {
        let Some(listen) = &mut self.voice.listen else { return };
        listen.moving = Some(left_edge);
        listen.trim = listen.trim.moved(left_edge, part, listen.duration);
        listen.progress = listen.progress.clamp(listen.trim.left, listen.trim.right);
        listen.playing = false;
        self.voice.player = None;
        cx.notify();
    }

    pub(super) fn trim_ended(&mut self, cx: &mut Context<Self>) {
        if let Some(listen) = &mut self.voice.listen {
            listen.moving = None;
            listen.progress = listen.trim.left;
            cx.notify();
        }
    }

    /// Called when something is changed in the window.
    pub(super) fn check_voice(&mut self, cx: &mut Context<Self>) {
        let place = (self.session.history.chat, self.session.history.topic);
        if self.voice.on() && !self.voice.demo && (self.voice.chat != place || self.session.stage != Stage::Ready) {
            self.stop_voice(false, cx);
        }
    }

    fn move_voice(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let voice = &mut self.voice;
        if voice.locked || !voice.on() {
            return;
        }
        let bar = voice.place.get();
        let (x, y) = (unscaled(at.x - bar.right()), unscaled(at.y - bar.top()));
        let center = (-st::historySendRight - st::historySendSize.width / 2., st::historySendSize.height / 2.);
        let far = (x - center.0).hypot(y - center.1);
        voice.inside.turn(bar.contains(&at) || far <= st::historyRecordMainBlobMaxRadius);
        let ready = voice.demo || voice.recording.as_ref().is_some_and(|own| own.samples() > SETTLE);
        if ready && voice.lock.part(st::historyRecordLockShowDuration) == 1. {
            voice.near = (-y / st::historyRecordLockSize.height).clamp(0., 1.);
            if voice.near == 1. {
                voice.locked = true;
                voice.press = None;
                voice.inside.turn(true);
                voice.stop = Slide { on: true, since: Some(Instant::now()) };
            }
        }
        cx.notify();
    }

    fn release_voice(&mut self, cx: &mut Context<Self>) {
        let Some((since, _)) = self.voice.press.take() else { return };
        if self.voice.locked {
            return;
        }
        let short = since.elapsed() < TIP;
        if self.voice.recording.is_some() {
            let send = self.voice.inside.on && !short;
            self.stop_voice(send, cx);
        }
        if short {
            self.voice_tip(cx);
        }
    }

    /// Keys while it is recorded.
    pub(super) fn voice_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        if !self.voice.on() {
            return false;
        }
        match key.key.as_str() {
            "enter" if self.voice.locked => self.stop_voice(true, cx),
            "escape" if self.voice.locked => self.ask_stop_voice(cx),
            "escape" => self.stop_voice(false, cx),
            _ => {}
        }
        true
    }

    fn ask_stop_voice(&mut self, cx: &mut Context<Self>) {
        let p = self.preferences;
        self.show_popup(
            popups::Popup {
                about: p.text(
                    "Остановить запись и удалить голосовое сообщение?",
                    "Do you want to stop recording and discard your voice message?",
                )
                .into(),
                ok: Some((
                    p.text("Удалить", "Discard").into(),
                    Rc::new(|v, _, cx| {
                        v.stop_voice(false, cx);
                        true
                    }),
                )),
                attention: true,
                ..Default::default()
            },
            cx,
        );
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_voice(&mut self, mode: &str) {
        let locked = mode != "hold";
        self.voice.demo = true;
        self.voice.clock = "0:07,4".into();
        self.show_voice();
        if locked {
            (self.voice.locked, self.voice.near) = (true, 1.);
            self.voice.stop.turn(true);
        }
        if matches!(mode, "paused" | "trimmed" | "playing") {
            let cut = mode == "trimmed";
            self.voice.listen = Some(Listen {
                waveform: (0..100u32).map(|i| ((i * 7 + i * i) % 32) as u8).collect(),
                duration: 75_000,
                trim: if cut { Trim { left: 0.2, right: 0.7 } } else { Trim::full() },
                progress: if cut { 0.2 } else if mode == "playing" { 0.6 } else { 0. },
                playing: mode == "playing",
                moving: None,
                place: Default::default(),
            });
            self.voice.paused.turn(true);
        }
    }

    /// Listens to the mouse after the button was pressed.
    pub(super) fn voice_mouse(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (view, place) = (cx.entity(), self.voice.place.clone());
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                place.set(bounds);
                let moves = view.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                    let voice = &moves.read(cx).voice;
                    if phase == DispatchPhase::Capture && voice.on() && !voice.locked {
                        moves.update(cx, |v, cx| {
                            if event.dragging() || v.voice.demo {
                                v.move_voice(event.position, cx);
                            } else {
                                // It was released out of the window.
                                v.voice.inside.turn(false);
                                v.release_voice(cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left && view.read(cx).voice.press.is_some() {
                        view.update(cx, |v, cx| v.release_voice(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// Called for each frame.
    pub(super) fn tick_voice(&mut self, cx: &mut Context<Self>) {
        if let (Some((player, from, length, _)), Some(listen)) = (&self.voice.player, &mut self.voice.listen) {
            let played = player.played().as_secs_f32() * 1000. / listen.duration.max(1) as f32;
            if !self.voice.seeking {
                listen.progress = (from + played.min(*length)).min(1.);
            }
            if listen.playing {
                widgets::again();
            }
        }
        let Some(recording) = &self.voice.recording else { return };
        self.voice.clock = voice::clock(recording.samples(), self.preferences.english);
        if recording.failed() {
            self.voice_failed(cx);
        } else if recording.samples() >= voice::LONGEST {
            let send = self.voice.locked || self.voice.inside.on;
            self.stop_voice(send, cx);
        } else {
            self.session.acting("chatActionRecordingVoiceNote");
        }
    }

    /// Everything that is drawn over the field, from the lowest one.
    pub(super) fn voice_layer(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let voice = &self.voice;
        let shown = voice.shown.since.map_or(0., |_| voice.shown.part(st::universalDuration));
        if shown == 0. && !voice.shown.on {
            return Vec::new();
        }
        if voice.recording.is_some() || voice.demo {
            widgets::again();
        }
        let level = match &voice.recording {
            Some(recording) => recording.level(),
            None if voice.demo => 1400.,
            None => 0.,
        };
        let paused = if voice.paused.on || voice.listen.is_some() { voice.paused.part(st::universalDuration) } else { 0. };
        let mut layers = vec![self.voice_strip(shown, cx).into_any_element()];
        if let Some(listen) = &voice.listen {
            let bar = div()
                .absolute()
                .left_0()
                .right(px(st::historySendRight + st::historySendSize.width))
                .bottom_0()
                .h(px(st::historySendSize.height))
                .opacity(shown)
                .child(self.listen_bar(listen, paused, cx));
            layers.push(bar.into_any_element());
        }
        layers.push(self.voice_lock(shown, paused, cx).into_any_element());
        layers.push(self.voice_button(shown, paused, level, cx).into_any_element());
        layers
    }

    /// By `VoiceRecordBar::paintEvent`.
    fn voice_strip(&self, shown: f32, cx: &mut Context<Self>) -> Div {
        let voice = &self.voice;
        let p = self.preferences;
        let bar = st::defaultRecordBar;
        let full = st::historySendSize.height;
        let radius = st::historyRecordSignalRadius;
        let time = voice.since.map_or(0., |since| since.elapsed().as_secs_f32() * 1000.);
        let blink = if widgets::still() { 0. } else { (time / 400.).sin().abs() };
        let locked = if voice.locked { voice.stop.part(st::universalDuration) } else { 0. };
        let inside = voice.inside.part(st::universalDuration);
        let left = full / 2. + radius + st::historyRecordDurationSkip;
        // The place for the longest time.
        let duration = 48.;
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top_0()
            .occlude()
            .opacity(shown)
            .bg(color(bar.bg))
            .child(
                div()
                    .absolute()
                    .left(px(full / 2. - radius))
                    .bottom(px(full / 2. - radius))
                    .size(px(2. * radius))
                    .rounded_full()
                    .opacity(1. - blink)
                    .bg(color(st::historyRecordVoiceFgInactive)),
            )
            .child(
                div().absolute().left(px(left)).bottom_0().h(px(full)).flex().items_center().child(
                    line(st::historyRecordFont).text_color(color(bar.durationFg)).child(voice.clock.clone()),
                ),
            )
            .when(locked < 1., |s| {
                s.child(
                    div()
                        .absolute()
                        .left(px(left + duration + st::historyRecordTextLeft))
                        .right(px(st::historySendSize.width + st::historySendRight + st::historyRecordTextRight))
                        .bottom_0()
                        .h(px(full))
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(1. - locked)
                        .child(
                            line(st::historyRecordFont)
                                .flex()
                                .min_w_0()
                                .text_color(mix(bar.cancel, bar.cancelActive, 1. - inside))
                                .child(elided(p.text(
                                    "Для отмены отпустите курсор вне поля",
                                    "Release outside this field to cancel",
                                ))),
                        ),
                )
            })
            .when(locked > 0., |s| {
                let width = st::historyRecordCancelButtonWidth;
                s.child(
                    div().absolute().left_0().right_0().bottom_0().h(px(full)).flex().justify_center().overflow_hidden().child(
                        div()
                            .id("voice-cancel")
                            .relative()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(width))
                            .h(px(full))
                            .opacity(locked)
                            .cursor_pointer()
                            .text_color(color(bar.cancelActive))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px((full - width) / 2.))
                                    .size(px(width))
                                    .child(widgets::ripple("voice-cancel", width / 2., bar.cancelRipple.color)),
                            )
                            .child(line(st::semiboldFont).child(p.text("Отмена", "Cancel")))
                            .on_click(cx.listener(|v, _, _, cx| v.stop_voice(false, cx))),
                    ),
                )
            })
    }

    /// By `DrawLockCircle` and `RecordLock::drawProgress`.
    fn voice_lock(&self, shown: f32, paused: f32, cx: &mut Context<Self>) -> Div {
        let voice = &self.voice;
        let lock = st::defaultRecordBarLock;
        let (width, high) = icon_size(lock.shadowTop);
        let full = st::historyRecordLockSize.height;
        let slide = voice.lock.part(st::historyRecordLockShowDuration).min(shown);
        let near = if voice.locked { 1. } else { voice.near };
        let stop = if voice.locked { voice.stop.part(st::universalDuration) } else { 0. };
        let (_, low) = icon_size(lock.shadowBottom);
        let margins = st::historyRecordLockMargin;
        let top = between((full / 4.).floor(), 0., near).round();
        let bottom = between(0., full - high - low, near).round();
        // It goes down when it becomes a button.
        let down = between(0., full - 2. * high, stop).round();
        let (body_top, body) = (top + high, (full - top - bottom - high - low).max(0.));
        let (inner_top, inner_high) = (top + margins.top, full - top - bottom - margins.top - margins.bottom);
        let (origin_top, origin_bottom) = (icon_size(lock.originTop).1, icon_size(lock.originBottom).1);
        let inner_width = width - margins.left - margins.right;
        let content = (inner_high - origin_top - origin_bottom).max(0.);
        let at = |x: f32, y: f32, element: Div| element.absolute().left(px(x)).top(px(y + down));
        let arrow = icon_size(lock.arrow);
        let fg = color(lock.fg);
        let position = st::historyRecordLockPosition;
        div()
            .absolute()
            .right(px(between(-width, position.x, slide)))
            .bottom(px(st::historySendSize.height + position.y))
            .w(px(width))
            .h(px(full))
            .child(at(0., top, glyph(lock.shadowTop)))
            .when(body > 0., |s| s.child(at(0., body_top, stretched(lock.shadowBody, width, body))))
            .child(at(0., body_top + body, glyph(lock.shadowBottom)))
            .child(at(margins.left, inner_top, glyph(lock.originTop)))
            .when(content > 0., |s| {
                s.child(at(margins.left, inner_top + origin_top, stretched(lock.originBody, inner_width, content)))
            })
            .child(at(margins.left, inner_top + origin_top + content, glyph(lock.originBottom)))
            .when(near < 1., |s| {
                s.child(
                    at(
                        margins.left + (inner_width - arrow.0) / 2.,
                        inner_top + origin_top + content - (arrow.1 / 2.).floor(),
                        glyph(lock.arrow),
                    )
                    .opacity(1. - near),
                )
            })
            .child(
                canvas(|_, _, _| (), move |bounds, _, window, _| {
                    let origin = bounds.origin + point(px(margins.left), px(inner_top + down));
                    draw_lock(origin, (inner_width, origin_top), near, stop, gpui::Rgba { a: fg.a * (1. - paused), ..fg }, window);
                })
                .absolute()
                .inset_0(),
            )
            .when(stop >= 1., |s| {
                let side = high * 2.;
                let icon = icon_size(st::historyRecordLockInput);
                s.child(
                    div()
                        .id("voice-lock")
                        .absolute()
                        .left_0()
                        .top(px(down))
                        .w(px(width))
                        .h(px(side))
                        .occlude()
                        .cursor_pointer()
                        .when(paused > 0., |s| {
                            s.child(
                                glyph(st::historyRecordLockInput)
                                    .absolute()
                                    .left(px((width - icon.0) / 2.))
                                    .top(px((side - icon.1) / 2.))
                                    .opacity(paused),
                            )
                        })
                        .on_click(cx.listener(|v, _, _, cx| v.press_lock(cx))),
                )
            })
    }

    /// By `VoiceRecordButton::init` and `PaintRecordBubble`.
    fn voice_button(&self, shown: f32, paused: f32, level: f32, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let voice = &self.voice;
        // A usual send button is under it when it is paused.
        let full = shown;
        let shown = shown * (1. - paused);
        let side = 2. * st::historyRecordMajorBlobMaxRadius;
        let center = (st::historySendRight + st::historySendSize.width / 2., st::historySendSize.height / 2.);
        let fg = mix(st::historyRecordVoiceFgInactive, st::historyRecordVoiceFgActive, voice.inside.part(st::universalDuration));
        let (blobs, drawn) = (voice.blobs.clone(), voice.drawn.clone());
        let still = widgets::still();
        let draw = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
            let Some(blobs) = &blobs else { return };
            let mut blobs = blobs.borrow_mut();
            let now = Instant::now();
            let passed = drawn.replace(Some(now)).map_or(0, |last| (now - last).as_millis() as u64);
            blobs.set_level(if still { 0. } else { level });
            blobs.step(passed);
            let middle = bounds.center();
            let at = |[x, y]: [f32; 2]| middle + point(px(x), px(y));
            for outline in blobs.outlines(if still { 0. } else { shown }) {
                let mut path = gpui::PathBuilder::fill();
                path.move_to(at(outline.start));
                for [first, second, end] in outline.curves {
                    path.cubic_bezier_to(at(end), at(first), at(second));
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, gpui::Hsla::from(fg).opacity(outline.alpha));
                }
            }
            let (min, max) = (st::historyRecordMainBlobMinRadius, st::historyRecordMainBlobMaxRadius);
            let radius = between(min, max, blobs.level()) * shown;
            let place = Bounds::new(middle - point(px(radius), px(radius)), size(px(2. * radius), px(2. * radius)));
            window.paint_quad(gpui::fill(place, fg).corner_radii(px(radius)));
        };
        let locked = voice.locked;
        let white = st::historyRecordVoiceFgActiveIcon.rgba();
        let icon = if locked {
            let shift = st::historyRecordSendIconPosition;
            glyph_of(st::historySendIcon, white).ml(px(2. * shift.x)).mt(px(2. * shift.y))
        } else {
            glyph_of(RECORD, white)
        };
        div()
            .id("voice-button")
            .absolute()
            .right(px(center.0 - side / 2.))
            .bottom(px(center.1 - side / 2.))
            .size(px(side))
            .flex()
            .items_center()
            .justify_center()
            .child(canvas(|_, _, _| (), draw).absolute().inset_0())
            .child(
                div()
                    .id("voice-send")
                    .relative()
                    .size(px(2. * st::historyRecordMainBlobMinRadius))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().absolute().inset_0().flex().items_center().justify_center().opacity(shown).child(icon))
                    .when(paused > 0., |s| {
                        s.child(div().opacity(full * paused).child(glyph(st::historySendIcon)))
                    })
                    .when(locked, |s| {
                        s.occlude().cursor_pointer().on_click(cx.listener(|v, _, _, cx| v.stop_voice(true, cx)))
                    }),
            )
    }
}

pub(super) const RECORD: st::Icon = st::Icon(
    const {
        &[st::Part {
            path: "chat/input_record",
            color: st::historyRecordVoiceFg,
            margins: st::Margins { left: 0., top: 0., right: 0., bottom: 0. },
        }]
    },
);

/// The lock itself, `near` is how far it is closed and `stop` how far it is a pause sign.
fn draw_lock(origin: Point<Pixels>, inner: (f32, f32), near: f32, stop: f32, fg: gpui::Rgba, window: &mut Window) {
    let skip = st::historyRecordLockIconLineSkip;
    let own = st::historyRecordLockIconSize;
    let stop_size = st::historyRecordStopIconWidth;
    let line = st::historyRecordLockIconLineWidth;
    let origin = origin + point(px((inner.0 - own.width) / 2.), px((inner.1 * 2. - own.height) / 2.));
    let block = (between(own.width, stop_size, stop), between(st::historyRecordLockIconBottomHeight, stop_size, stop));
    let top = between(own.height - st::historyRecordLockIconBottomHeight, ((own.height - block.1) / 2.).round(), stop);
    let left = (own.width - block.0) / 2.;
    let gap = between(0., block.0 / 2. + line, stop);
    let radius = between(2., 3., stop);
    for (x, width) in [(left, block.0 - gap), (left + gap, block.0 - gap)] {
        let place = Bounds::new(origin + point(px(x), px(top)), size(px(width), px(block.1)));
        window.paint_quad(gpui::fill(place, fg).corner_radii(px(radius.min(width / 2.))));
        if gap == 0. {
            break;
        }
    }
    if stop >= 1. {
        return;
    }
    let (arc_width, arc_height) = (own.width - 2. * skip, st::historyRecordLockIconArcHeight);
    let long = st::historyRecordLockIconLineHeight;
    let base = point(own.width - skip, top + stop * (long + arc_height + 2. * line));
    let (sin, cos) = if near < 1. { (ARC * near).to_radians().sin_cos() } else { (0., 1.) };
    let at = |x: f32, y: f32| origin + point(px(base.x + x * cos - y * sin), px(base.y + x * sin + y * cos));
    let mut path = gpui::PathBuilder::stroke(px(line * (1. - stop)));
    path.move_to(at(0., 0.));
    path.line_to(at(0., -long));
    let center = -long - line;
    for i in 0..=12 {
        let (y, x) = (std::f32::consts::PI * i as f32 / 12.).sin_cos();
        path.line_to(at(-arc_width / 2. + x * arc_width / 2., center - y * arc_height));
    }
    if near >= 1. {
        path.line_to(at(-arc_width, -long * stop));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, fg);
    }
}

mod memory;
mod sticker;
pub mod story;
mod video;
mod webm;
use crate::telegram::Kind;
use image::{AnimationDecoder, Frame, ImageDecoder, ImageFormat, ImageReader, Limits};
pub use memory::{Memory, PanelUsage};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

enum Command {
    Pause(bool),
    Seek(Duration),
    Volume(f32),
    Rate(f32),
}

pub enum Event {
    Position(Duration, f32),
    Frame(Frame),
    Error,
    End,
}

pub struct Player {
    pub paused: bool,
    /// What was played before the last pause and when it went on.
    clock: (Duration, Option<Instant>),
    control: mpsc::Sender<Command>,
    cancel: async_channel::Receiver<Event>,
}

fn frame(mut data: Frame) -> Frame {
    for pixel in data.buffer_mut().pixels_mut() {
        pixel.0.swap(0, 2);
    }
    data
}

fn limits(side: u32, bytes: u64) -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(bytes);
    limits
}

pub fn mini(data: &str) -> Option<Frame> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), ImageFormat::Jpeg);
    reader.limits(limits(128, 1 << 20));
    Some(frame(Frame::new(reader.decode().ok()?.into_rgba8())))
}

pub fn photo(path: &Path, small: bool) -> Option<Frame> {
    reduced(path, small, if small { 480 } else { 1920 })
}

/// A picture of a file, for a video also its width, height and length in seconds.
pub fn attachment_preview(path: &Path, video: bool, side: u32) -> Option<(Frame, Option<[i64; 3]>)> {
    if !video {
        return Some((reduced(path, false, side)?, None));
    }
    let mut header = [0; 12];
    std::fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    if &header[4..8] != b"ftyp" { return None; }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?; }
    let result = (|| {
        let _started = video::Started::new()?;
        let mut reader = video::Reader::open(path, side)?;
        let facts = reader.facts();
        loop {
            match reader.read(|_| true)? {
                video::Sample::Nothing => continue,
                video::Sample::End => return None,
                video::Sample::Frame(_, frame) => return Some((frame?, Some(facts))),
            }
        }
    })();
    unsafe { CoUninitialize(); }
    result
}

pub fn resize_transparent(mut pixels: image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    if pixels.dimensions() == (width, height) { return pixels; }
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let mut result = image::imageops::resize(&pixels, width, height, image::imageops::FilterType::Triangle);
    for pixel in result.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 || alpha == 255 { continue; }
        for channel in &mut pixel.0[..3] {
            *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    result
}

fn reduced(path: &Path, small: bool, max: u32) -> Option<Frame> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > if small { 512 * 1024 } else { 32 * 1024 * 1024 } {
        return None;
    }
    let mut reader = ImageReader::new(BufReader::new(file))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
    ) {
        return None;
    }
    reader.limits(if small {
        limits(1280, 16 << 20)
    } else {
        limits(8192, 96 << 20)
    });
    let image = reader.decode().ok()?;
    let longest = image.width().max(image.height());
    let resized = if longest > max && image.color().has_alpha() {
        let width = (image.width() * max / longest).max(1);
        let height = (image.height() * max / longest).max(1);
        image::DynamicImage::ImageRgba8(resize_transparent(image.into_rgba8(), width, height))
    } else if longest > max {
        image.thumbnail(max, max)
    } else {
        image
    };
    Some(frame(Frame::new(resized.into_rgba8())))
}

/// A picture that fills a place of this size in real pixels.
pub fn exact(path: &Path, width: u32, height: u32) -> Option<Frame> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 32 * 1024 * 1024 || width == 0 || height == 0 {
        return None;
    }
    let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)) {
        return None;
    }
    reader.limits(limits(8192, 96 << 20));
    let image = reader.decode().ok()?;
    let image = image.resize_to_fill(width.min(4096), height.min(4096), image::imageops::FilterType::CatmullRom);
    Some(frame(Frame::new(image.into_rgba8())))
}

/// The longest side of videos that are opened.
const SIDE: u32 = 1280;

struct Job {
    path: PathBuf,
    kind: Kind,
    commands: mpsc::Receiver<Command>,
    tx: async_channel::Sender<Event>,
}

#[derive(Default)]
struct Queue {
    running: bool,
    pending: Option<Job>,
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    running: false,
    pending: None,
});
static GIF: AtomicUsize = AtomicUsize::new(0);
static VIDEO: AtomicUsize = AtomicUsize::new(0);
struct Active(&'static AtomicUsize);
impl Active {
    fn new(counter: &'static AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self(counter)
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}
fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Usage {
    pub gifs: usize,
    pub video_players: usize,
    pub queued: bool,
}
pub fn usage() -> Usage {
    Usage {
        gifs: GIF.load(Ordering::Relaxed),
        video_players: VIDEO.load(Ordering::Relaxed),
        queued: queue()
            .pending
            .as_ref()
            .is_some_and(|job| !job.tx.is_closed()),
    }
}
fn enqueue(job: Job) {
    let mut q = queue();
    q.pending = Some(job);
    if q.running {
        return;
    }
    q.running = true;
    if std::thread::Builder::new()
        .name("media-playback".into())
        .spawn(worker)
        .is_err()
    {
        q.running = false;
        if let Some(job) = q.pending.take() {
            let _ = job.tx.try_send(Event::Error);
        }
    }
}

fn worker() {
    loop {
        let job = {
            let mut q = queue();
            let Some(job) = q.pending.take() else {
                q.running = false;
                return;
            };
            job
        };
        if job.tx.is_closed() {
            continue;
        }
        let Job {
            path,
            kind,
            commands,
            tx,
        } = job;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if kind == Kind::Photo {
                photo(&path, false).and_then(|image| tx.send_blocking(Event::Frame(image)).ok())
            } else {
                play(&path, kind, SIDE, &commands, &tx)
            }
        }))
        .ok()
        .flatten();
        let _ = tx.send_blocking(if result.is_some() {
            Event::End
        } else {
            Event::Error
        });
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.cancel.close();
        let mut q = queue();
        if q.pending.as_ref().is_some_and(|job| job.tx.is_closed()) {
            q.pending = None;
        }
    }
}

impl Player {
    pub fn pause(&mut self) {
        self.paused = !self.paused;
        self.clock = (self.played(), (!self.paused).then(Instant::now));
        let _ = self.control.send(Command::Pause(self.paused));
    }

    pub fn seek(&self, time: Duration) {
        let _ = self.control.send(Command::Seek(time));
    }

    pub fn volume(&self, value: f32) {
        let _ = self.control.send(Command::Volume(value.clamp(0., 1.)));
    }

    pub fn rate(&self, value: f32) {
        let _ = self.control.send(Command::Rate(value.clamp(0.5, 2.)));
    }

    pub fn played(&self) -> Duration {
        self.clock.0 + self.clock.1.map_or(Duration::ZERO, |since| since.elapsed())
    }

    /// Plays a GIF or a sticker without a sound until it is dropped, many can do it at once.
    pub fn repeated(path: PathBuf, side: u32, times: Repeat) -> (Self, async_channel::Receiver<Event>) {
        let (control, commands) = mpsc::channel();
        let (tx, rx) = async_channel::bounded(1);
        let sender = tx.clone();
        let started = std::thread::Builder::new().name("gif".into()).spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                match std::fs::read(&path).ok().filter(|_| lottie(&path) || matroska(&path)) {
                    Some(data) if data[0] == 0x1f => play_lottie(&data, side, times, &commands, &tx),
                    Some(data) if webm::read(&data).is_some() => sticker::play(&data, side, times, &commands, &tx),
                    _ => play(&path, Kind::Animation, side, &commands, &tx),
                }
            }));
            if result.ok().flatten().is_none() {
                let _ = tx.send_blocking(Event::Error);
            }
        });
        if started.is_err() {
            let _ = sender.try_send(Event::Error);
        }
        (Self { paused: false, clock: (Duration::ZERO, Some(Instant::now())), control, cancel: rx.clone() }, rx)
    }

    pub fn start(path: PathBuf, kind: Kind) -> (Self, async_channel::Receiver<Event>) {
        let (control, commands) = mpsc::channel();
        let (tx, rx) = async_channel::bounded(1);
        enqueue(Job {
            path,
            kind,
            commands,
            tx,
        });
        (
            Self {
                paused: false,
                clock: (Duration::ZERO, Some(Instant::now())),
                control,
                cancel: rx.clone(),
            },
            rx,
        )
    }
}

/// How long a sticker moves, a GIF does it all the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Forever,
    /// It stays on the last frame.
    Once,
    /// Only the first frame.
    Never,
}

/// Whether it is a sticker of lines, they are clear in any size.
pub fn lottie(path: &Path) -> bool {
    let mut header = [0; 2];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut header)).is_ok() && header == [0x1f, 0x8b]
}

pub struct Clip {
    pub frames: Vec<image::RgbaImage>,
    /// Frames in a second.
    pub rate: f64,
}

pub fn clip(path: &Path, side: u32) -> Option<Clip> {
    sticker::clip(&std::fs::read(path).ok().filter(|_| matroska(path))?, side)
}

fn matroska(path: &Path) -> bool {
    const MOST: u64 = 4 << 20;
    let mut header = [0; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header).and_then(|()| file.metadata()))
        .is_ok_and(|file| file.len() <= MOST && header == [0x1a, 0x45, 0xdf, 0xa3])
}

fn play_lottie(
    data: &[u8],
    side: u32,
    times: Repeat,
    commands: &mpsc::Receiver<Command>,
    tx: &async_channel::Sender<Event>,
) -> Option<()> {
    /// By `kNormalFrameRate`.
    const RATE: f64 = 30.;
    /// Something is wrong with a sticker that is drawn longer.
    const LONG: Duration = Duration::from_millis(400);
    let mut own = komaru_lottie::Animation::open(data)?;
    let step = (own.rate / RATE).round().max(1.) as usize;
    let delay = Duration::from_secs_f64(step as f64 / own.rate);
    let _active = Active::new(&GIF);
    let mut next = Instant::now();
    let mut frame = 0;
    loop {
        let started = Instant::now();
        let (width, height, pixels) = own.draw(frame, side);
        let slow = started.elapsed() > LONG;
        tx.send_blocking(Event::Frame(Frame::new(image::RgbaImage::from_raw(width, height, pixels)?))).ok()?;
        frame += step;
        let last = frame >= own.frames;
        if slow || own.frames <= step || times == Repeat::Never || last && times == Repeat::Once {
            // The picture stays until it is not needed.
            while commands.recv().is_ok() {}
            return Some(());
        }
        if last {
            frame = 0;
        }
        next = (next + delay).max(Instant::now());
        match commands.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Command::Pause(true)) => while !matches!(commands.recv().ok()?, Command::Pause(false)) {},
            Err(mpsc::RecvTimeoutError::Disconnected) => return Some(()),
            _ => {}
        }
    }
}

fn play(
    path: &Path,
    kind: Kind,
    side: u32,
    commands: &mpsc::Receiver<Command>,
    tx: &async_channel::Sender<Event>,
) -> Option<()> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0; 12];
    file.read_exact(&mut header).ok()?;
    if kind == Kind::Animation && header.starts_with(b"GIF") {
        if file.metadata().ok()?.len() > 32 << 20 {
            return None;
        }
        loop {
            let mut gif = image::codecs::gif::GifDecoder::new(BufReader::new(
                std::fs::File::open(path).ok()?,
            ))
            .ok()?;
            gif.set_limits(limits(1920, 48 << 20)).ok()?;
            let _active = Active::new(&GIF);
            let mut empty = true;
            let mut frames = gif.into_frames();
            while !tx.is_closed() {
                let Some(data) = frames.next() else {
                    break;
                };
                empty = false;
                let data = data.ok()?;
                let (n, d) = data.delay().numer_denom_ms();
                let delay = Duration::from_millis((n / d.max(1)).clamp(30, 10000) as u64);
                tx.send_blocking(Event::Frame(frame(data))).ok()?;
                match commands.recv_timeout(delay) {
                    Ok(Command::Pause(true)) => while !matches!(commands.recv().ok()?, Command::Pause(false)) {},
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Some(()),
                    _ => {}
                }
            }
            if tx.is_closed() {
                return Some(());
            }
            if empty {
                return None;
            }
        }
    }
    if &header[4..8] != b"ftyp"
        && !header.starts_with(b"OggS")
        && !header.starts_with(b"ID3")
        && !header.starts_with(b"fLaC")
        && !header.starts_with(b"RIFF")
        && !header.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
        && !(header[0] == 0xff && header[1] & 0xe0 == 0xe0)
    {
        return None;
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let result = video::play(path, kind, side, commands, tx);
        CoUninitialize();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage, codecs::gif::GifEncoder};

    #[test]
    fn rejects_large_thumbnails_and_wrong_file_types() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        RgbaImage::new(1281, 1).save(&path).unwrap();
        assert!(photo(&path, true).is_none());
        assert!(photo(&path, false).is_some());
        std::fs::write(&path, b"<svg></svg>").unwrap();
        assert!(photo(&path, false).is_none());
        assert!(mini("not an image").is_none());
    }

    #[test]
    fn pictures_fill_their_places() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        RgbaImage::from_fn(300, 100, |x, _| Rgba([if (100..200).contains(&x) { 255 } else { 0 }, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let shown = exact(&path, 50, 50).unwrap();
        assert_eq!(shown.buffer().dimensions(), (50, 50));
        assert_eq!(shown.buffer().get_pixel(25, 25).0, [0, 0, 255, 255]);
        assert!(exact(&path, 0, 50).is_none());
    }

    #[test]
    fn animated_gif_uses_one_slot_and_stops_while_paused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("animated.gif");
        let mut writer = GifEncoder::new(std::fs::File::create(&path).unwrap());
        for pixel in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            writer
                .encode_frame(Frame::new(RgbaImage::from_pixel(8, 8, Rgba(pixel))))
                .unwrap();
        }
        drop(writer);
        let (mut player, rx) = Player::start(path.clone(), Kind::Animation);
        assert_eq!(rx.capacity(), Some(1));
        for expected in [[0, 0, 255, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
            let Event::Frame(frame) = rx.recv_blocking().unwrap() else {
                panic!("missing frame")
            };
            assert_eq!(frame.buffer().get_pixel(0, 0).0, expected);
        }
        player.pause();
        let deadline = Instant::now() + Duration::from_secs(2);
        while usage().gifs == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(usage().gifs, 1);
        let mut previous = None;
        for _ in 0..256 {
            let next = Player::start(path.clone(), Kind::Animation);
            if let Some((_, old)) = previous.replace(next) {
                assert!(old.is_closed());
            }
            assert!(usage().queued);
            assert_eq!(usage().gifs, 1);
        }
        drop(previous);
        assert!(!usage().queued);
        drop(player);
        assert!(rx.is_closed());
        let (_next, frames) = Player::start(path, Kind::Animation);
        let start = Instant::now();
        while frames.is_empty() && start.elapsed() < Duration::from_secs(4) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(matches!(frames.try_recv(), Ok(Event::Frame(_))));
        drop(_next);
        let deadline = Instant::now() + Duration::from_secs(3);
        while queue().running && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!queue().running);
        assert_eq!(usage().gifs, 0);
        assert!(!usage().queued);
    }

    #[test]
    fn preview_decoder_never_reads_an_animation_as_a_photo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fake.jpg");
        RgbaImage::new(8, 8)
            .save_with_format(&path, ImageFormat::Gif)
            .unwrap();
        assert!(photo(&path, true).is_none());
        assert!(photo(&path, false).is_none());
    }

    /// `KOMARU_VIDEO` is a video of 640 by 480 with 60 frames in a second.
    #[test]
    #[ignore = "needs a video"]
    fn videos_are_played_in_time() {
        let path = PathBuf::from(std::env::var_os("KOMARU_VIDEO").unwrap());
        for looped in [true, false] {
            let (mut player, frames) = if looped {
                Player::repeated(path.clone(), 320, Repeat::Forever)
            } else {
                Player::start(path.clone(), Kind::Video)
            };
            let mut start = None;
            let mut count = 0;
            let mut ended = false;
            loop {
                match frames.recv_blocking().unwrap() {
                    Event::Frame(frame) => {
                        let size = if looped { (320, 240) } else { (640, 480) };
                        assert_eq!(frame.buffer().dimensions(), size);
                        assert_eq!(frame.buffer().get_pixel(5, 5).0[3], 255);
                        count += 1;
                    }
                    Event::Position(_, _) => (),
                    Event::End => ended = true,
                    Event::Error => panic!("not played"),
                }
                let time = *start.get_or_insert_with(Instant::now);
                if ended || time.elapsed() > Duration::from_secs(3) {
                    let rate = count as f64 / time.elapsed().as_secs_f64();
                    eprintln!("looped {looped}: {rate:.1} frames in a second, ended {ended}");
                    assert!((54. ..64.).contains(&rate) && ended != looped);
                    break;
                }
            }
            player.pause();
        }
    }
}

#[test]
fn transparent_white_does_not_lighten_the_edge() {
    let source = image::RgbaImage::from_raw(2, 1, vec![255,255,255,0, 0,0,0,255]).unwrap();
    let result = resize_transparent(source, 1, 1);
    let pixel = result.get_pixel(0,0);
    assert_eq!(pixel.0[..3], [0,0,0]);
    assert!((127..=128).contains(&pixel[3]));
}

#[test]
#[ignore = "needs KOMARU_VIDEO"]
fn attached_videos_tell_their_size() {
    let path = std::path::PathBuf::from(std::env::var_os("KOMARU_VIDEO").unwrap());
    let (frame, facts) = attachment_preview(&path, true, 320).unwrap();
    let [width, height, length] = facts.unwrap();
    println!("{width}x{height}, {length} s, frame {:?}", frame.buffer().dimensions());
    assert!(width > 0 && height > 0 && length > 0 && frame.buffer().width().max(frame.buffer().height()) <= 320);
}

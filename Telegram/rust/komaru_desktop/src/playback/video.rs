//! Frames of videos by Media Foundation, they are drawn by the window itself.

use super::{Active, Command, Event, VIDEO};
use crate::telegram::Kind;
use image::{Frame, RgbaImage};
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};
use windows::core::{BOOL, GUID, HRESULT, Interface, PCWSTR};

const VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// Frames that are later than this are not shown.
const LATE: Duration = Duration::from_millis(60);

/// Some editions of Windows have no Media Foundation, the client starts there too.
fn library(name: &str) -> Option<Library> {
    unsafe { Library::load_with_flags(name, LOAD_LIBRARY_SEARCH_SYSTEM32).ok() }
}

pub(super) struct Media {
    pub platform: Library,
    pub reader: Library,
}

pub(super) fn media() -> Option<&'static Media> {
    static MEDIA: OnceLock<Option<Media>> = OnceLock::new();
    MEDIA
        .get_or_init(|| Some(Media { platform: library("mfplat.dll")?, reader: library("mfreadwrite.dll")? }))
        .as_ref()
}

pub(super) struct Started;

impl Started {
    pub fn new() -> Option<Self> {
        type Start = unsafe extern "system" fn(u32, u32) -> HRESULT;
        let start = unsafe { media()?.platform.get::<Start>(b"MFStartup\0").ok()? };
        unsafe { start(MF_VERSION, MFSTARTUP_LITE).ok().ok()? };
        Some(Self)
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        type Stop = unsafe extern "system" fn() -> HRESULT;
        if let Some(stop) = media().and_then(|m| unsafe { m.platform.get::<Stop>(b"MFShutdown\0").ok() }) {
            let _ = unsafe { stop() };
        }
    }
}

pub(super) fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub(super) fn attributes(count: u32) -> Option<IMFAttributes> {
    type Create = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
    unsafe {
        let create = media()?.platform.get::<Create>(b"MFCreateAttributes\0").ok()?;
        let mut raw = std::ptr::null_mut();
        create(&mut raw, count).ok().ok()?;
        (!raw.is_null()).then(|| IMFAttributes::from_raw(raw))
    }
}

pub(super) fn media_type() -> Option<IMFMediaType> {
    type Create = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    unsafe {
        let create = media()?.platform.get::<Create>(b"MFCreateMediaType\0").ok()?;
        let mut raw = std::ptr::null_mut();
        create(&mut raw).ok().ok()?;
        (!raw.is_null()).then(|| IMFMediaType::from_raw(raw))
    }
}

/// The size of what is shown, it is not larger than `side`.
fn fitted(width: u32, height: u32, side: u32) -> (u32, u32) {
    let most = width.max(height).max(1);
    if most <= side {
        return (width, height);
    }
    // Decoders like even sizes.
    let part = |size: u32| ((u64::from(size) * u64::from(side) / u64::from(most)) as u32 & !1).max(2);
    (part(width), part(height))
}

pub(super) struct Reader {
    reader: IMFSourceReader,
    pub width: u32,
    pub height: u32,
    /// The size of the file itself.
    own: (u32, u32),
    /// Lines go from the bottom.
    flipped: bool,
}

pub(super) enum Sample {
    Frame(Duration, Option<Frame>),
    Nothing,
    End,
}

impl Reader {
    pub fn open(path: &Path, side: u32) -> Option<Self> {
        type Create = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;
        let url = wide(path);
        unsafe {
            let create = media()?.reader.get::<Create>(b"MFCreateSourceReaderFromURL\0").ok()?;
            let options = attributes(1)?;
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).ok()?;
            let mut raw = std::ptr::null_mut();
            create(PCWSTR(url.as_ptr()), options.as_raw(), &mut raw).ok().ok()?;
            if raw.is_null() {
                return None;
            }
            let reader = IMFSourceReader::from_raw(raw);
            let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            reader.SetStreamSelection(VIDEO_STREAM, true).ok()?;
            let native = reader.GetNativeMediaType(VIDEO_STREAM, 0).ok()?;
            let size = native.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let (width, height) = ((size >> 32) as u32, size as u32);
            // Phones write videos on their side, they are turned on the way here.
            let turned = native.GetUINT32(&MF_MT_VIDEO_ROTATION).is_ok_and(|angle| angle % 180 == 90);
            let (width, height) = if turned { (height, width) } else { (width, height) };
            if width == 0 || height == 0 || width.max(height) > 8192 {
                return None;
            }
            let (own_width, own_height) = fitted(width, height, side);
            let wanted = |sized: bool| -> Option<()> {
                let kind = media_type()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
                kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
                if sized {
                    let size = u64::from(own_width) << 32 | u64::from(own_height);
                    kind.SetUINT64(&MF_MT_FRAME_SIZE, size).ok()?;
                }
                reader.SetCurrentMediaType(VIDEO_STREAM, None, &kind).ok()
            };
            wanted(turned || (own_width, own_height) != (width, height)).or_else(|| wanted(false))?;
            let mut result = Self { reader, width: 0, height: 0, own: (width, height), flipped: false };
            result.measure()?;
            Some(result)
        }
    }

    /// The width, the height and the length in seconds.
    pub fn facts(&self) -> [i64; 3] {
        let length = unsafe {
            self.reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
        };
        let length = length.ok().and_then(|length| u64::try_from(&length).ok()).unwrap_or(0);
        [self.own.0.into(), self.own.1.into(), length.div_ceil(10_000_000) as i64]
    }

    fn measure(&mut self) -> Option<()> {
        unsafe {
            let kind = self.reader.GetCurrentMediaType(VIDEO_STREAM).ok()?;
            let size = kind.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            (self.width, self.height) = ((size >> 32) as u32, size as u32);
            self.flipped = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).is_ok_and(|stride| (stride as i32) < 0);
        }
        (self.width > 0 && self.height > 0).then_some(())
    }

    /// `wanted` tells by the time whether the picture itself is needed.
    pub fn read(&mut self, wanted: impl FnOnce(Duration) -> bool) -> Option<Sample> {
        let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
        unsafe {
            self.reader
                .ReadSample(VIDEO_STREAM, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))
                .ok()?;
        }
        let has = |flag: MF_SOURCE_READER_FLAG| flags & flag.0 as u32 != 0;
        if has(MF_SOURCE_READERF_ERROR) {
            return None;
        }
        if has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
            self.measure()?;
        }
        if has(MF_SOURCE_READERF_ENDOFSTREAM) {
            return Some(Sample::End);
        }
        let Some(sample) = sample else {
            return Some(Sample::Nothing);
        };
        let time = Duration::from_nanos(time.max(0) as u64 * 100);
        let frame = if wanted(time) { Some(self.frame(&sample)?) } else { None };
        Some(Sample::Frame(time, frame))
    }

    fn frame(&self, sample: &IMFSample) -> Option<Frame> {
        let row = self.width as usize * 4;
        let full = row * self.height as usize;
        let mut pixels;
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().ok()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut length)).ok()?;
            pixels = if data.is_null() || (length as usize) < full {
                Vec::new()
            } else {
                std::slice::from_raw_parts(data, full).to_vec()
            };
            let _ = buffer.Unlock();
        }
        if pixels.is_empty() {
            return None;
        }
        if self.flipped {
            pixels = pixels.chunks_exact(row).rev().flatten().copied().collect();
        }
        // The last byte means nothing in this format.
        pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
        Some(Frame::new(RgbaImage::from_raw(self.width, self.height, pixels)?))
    }

    fn rewind(&self) -> Option<()> {
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(0i64)).ok() }
    }
}

/// The sound of a file, it has no window.
struct Sound(IMFPMediaPlayer);

impl Drop for Sound {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Shutdown() };
    }
}

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

impl Sound {
    fn open(path: &Path) -> Option<Self> {
        type Create = unsafe extern "system" fn(
            PCWSTR,
            BOOL,
            MFP_CREATION_OPTIONS,
            *mut c_void,
            HWND,
            *mut *mut c_void,
        ) -> HRESULT;
        static LIB: OnceLock<Option<Library>> = OnceLock::new();
        let library = LIB.get_or_init(|| library("mfplay.dll")).as_ref()?;
        let url = wide(path);
        let sound = unsafe {
            let create = library.get::<Create>(b"MFPCreateMediaPlayer\0").ok()?;
            let mut raw = std::ptr::null_mut();
            let options = MFP_OPTION_FREE_THREADED_CALLBACK;
            create(PCWSTR(url.as_ptr()), true.into(), options, std::ptr::null_mut(), HWND::default(), &mut raw)
                .ok()
                .ok()?;
            (!raw.is_null()).then(|| Self(IMFPMediaPlayer::from_raw(raw)))?
        };
        Some(sound)
    }

    fn state(&self) -> MFP_MEDIAPLAYER_STATE {
        unsafe { self.0.GetState().unwrap_or(MFP_MEDIAPLAYER_STATE_SHUTDOWN) }
    }

    fn position(&self) -> Option<Duration> {
        let value = unsafe { self.0.GetPosition(&GUID::zeroed()).ok()? };
        let time = i64::try_from(&value).ok()?;
        Some(Duration::from_nanos(time.max(0) as u64 * 100))
    }

    fn pause(&self, paused: bool) {
        let _ = unsafe { if paused { self.0.Pause() } else { self.0.Play() } };
    }

    /// Waits until it is heard.
    fn wait(&self, closed: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) && !closed() {
            pump();
            match self.state() {
                MFP_MEDIAPLAYER_STATE_PLAYING => return true,
                MFP_MEDIAPLAYER_STATE_SHUTDOWN => return false,
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        false
    }
}

pub(super) fn play(
    path: &Path,
    kind: Kind,
    side: u32,
    commands: &mpsc::Receiver<Command>,
    tx: &async_channel::Sender<Event>,
) -> Option<()> {
    if kind == Kind::Audio {
        return listen(&Sound::open(path)?, commands, tx);
    }
    let _started = Started::new()?;
    let mut reader = Reader::open(path, side)?;
    let _active = Active::new(&VIDEO);
    let repeat = kind == Kind::Animation;
    let sound = if repeat { None } else { Sound::open(path) };
    let sound = sound.filter(|sound| sound.wait(|| tx.is_closed()));
    let mut start = Instant::now();
    let mut shown = 0u64;
    let mut last = Duration::ZERO;
    loop {
        if tx.is_closed() {
            return Some(());
        }
        if let Some(sound) = &sound {
            pump();
            // The picture follows the sound.
            if sound.state() == MFP_MEDIAPLAYER_STATE_PLAYING
                && let Some(position) = sound.position()
                && start.elapsed().abs_diff(position) > Duration::from_millis(40)
                && let Some(moved) = Instant::now().checked_sub(position)
            {
                start = moved;
            }
        }
        let first = shown == 0;
        match reader.read(|time| first || start.elapsed() < time + LATE)? {
            Sample::Nothing => {}
            Sample::End => {
                if shown == 0 {
                    return None;
                }
                if !repeat {
                    return Some(());
                }
                // The last frame is shown as long as others.
                std::thread::sleep((last + Duration::from_millis(16)).saturating_sub(start.elapsed()));
                reader.rewind()?;
                start = Instant::now();
            }
            Sample::Frame(time, frame) => {
                last = time;
                let wait = time.saturating_sub(start.elapsed()).min(Duration::from_secs(10));
                match commands.recv_timeout(wait) {
                    Ok(Command::Pause(true)) => {
                        let paused = Instant::now();
                        if let Some(sound) = &sound {
                            sound.pause(true);
                        }
                        while !matches!(commands.recv().ok()?, Command::Pause(false)) {}
                        if let Some(sound) = &sound {
                            sound.pause(false);
                        }
                        start += paused.elapsed();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Some(()),
                    _ => {}
                }
                if let Some(frame) = frame {
                    if tx.send_blocking(Event::Frame(frame)).is_err() {
                        return Some(());
                    }
                    shown += 1;
                }
            }
        }
    }
}

fn listen(sound: &Sound, commands: &mpsc::Receiver<Command>, tx: &async_channel::Sender<Event>) -> Option<()> {
    if !sound.wait(|| tx.is_closed()) {
        return tx.is_closed().then_some(());
    }
    let mut last = None;
    loop {
        pump();
        match commands.recv_timeout(Duration::from_millis(50)) {
            Ok(Command::Pause(paused)) => sound.pause(paused),
            Ok(Command::Volume(volume)) => {
                let _ = unsafe { sound.0.SetVolume(volume) };
            }
            Ok(Command::Rate(rate)) => {
                let _ = unsafe { sound.0.SetRate(rate) };
            }
            Ok(Command::Seek(time)) => {
                let units = (time.as_nanos() / 100).min(i64::MAX as u128) as i64;
                let _ = unsafe { sound.0.SetPosition(&GUID::zeroed(), &PROPVARIANT::from(units)) };
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Some(()),
            _ => {}
        }
        if let Some(position) = sound.position() {
            let rate = unsafe { sound.0.GetRate() }.unwrap_or(1.);
            if last != Some((position, rate)) && tx.try_send(Event::Position(position, rate)).is_ok() {
                last = Some((position, rate));
            }
        }
        match sound.state() {
            MFP_MEDIAPLAYER_STATE_STOPPED => return Some(()),
            MFP_MEDIAPLAYER_STATE_SHUTDOWN => return None,
            _ => {}
        }
    }
}

#[test]
fn sizes_of_videos_are_even() {
    assert_eq!(fitted(640, 480, 1280), (640, 480));
    assert_eq!(fitted(1920, 1080, 320), (320, 180));
    assert_eq!(fitted(1080, 1921, 480), (268, 480));
}

//! Stickers that are small VP9 videos with an opacity, Windows has a decoder for them.

use super::video::{Started, media, media_type};
use super::webm::{self, Codec, Video};
use super::{Active, Command, Event, GIF, Repeat};
use image::{Frame, RgbaImage};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ops::Range;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::core::{GUID, HRESULT, Interface};

/// Stickers are 512 by 512 at most, there can be a little more.
const MOST: u32 = 1024;
/// So many bytes of ready frames are kept for one sticker.
const SMALL: usize = 4 << 20;
/// In milliseconds.
const LONGEST: u64 = 10 * 60 * 1000;

/// The brightness of a frame and its colors, two bytes for four points.
struct Planes {
    light: Vec<u8>,
    colors: Vec<u8>,
    width: usize,
    height: usize,
}

struct Decoder {
    transform: IMFTransform,
    /// The size with the parts that are not shown.
    stride: usize,
    lines: usize,
    width: usize,
    height: usize,
}

fn sample(data: &[u8], room: u32, time: i64) -> Option<IMFSample> {
    type Sample = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type Buffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
    unsafe {
        let platform = &media()?.platform;
        let mut raw = std::ptr::null_mut();
        platform.get::<Buffer>(b"MFCreateMemoryBuffer\0").ok()?(room.max(data.len() as u32), &mut raw).ok().ok()?;
        let buffer = (!raw.is_null()).then(|| IMFMediaBuffer::from_raw(raw))?;
        if !data.is_empty() {
            let mut place = std::ptr::null_mut();
            buffer.Lock(&mut place, None, None).ok()?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), place, data.len());
            buffer.Unlock().ok()?;
            buffer.SetCurrentLength(data.len() as u32).ok()?;
        }
        let mut raw = std::ptr::null_mut();
        platform.get::<Sample>(b"MFCreateSample\0").ok()?(&mut raw).ok().ok()?;
        let sample = (!raw.is_null()).then(|| IMFSample::from_raw(raw))?;
        sample.AddBuffer(&buffer).ok()?;
        sample.SetSampleTime(time).ok()?;
        Some(sample)
    }
}

fn find(input: GUID) -> Option<IMFTransform> {
    type Find = unsafe extern "system" fn(
        GUID,
        MFT_ENUM_FLAG,
        *const MFT_REGISTER_TYPE_INFO,
        *const MFT_REGISTER_TYPE_INFO,
        *mut *mut Option<IMFActivate>,
        *mut u32,
    ) -> HRESULT;
    let kind = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: input };
    unsafe {
        let find = media()?.platform.get::<Find>(b"MFTEnumEx\0").ok()?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        let flags = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
        find(MFT_CATEGORY_VIDEO_DECODER, flags, &kind, std::ptr::null(), &mut list, &mut count).ok().ok()?;
        if list.is_null() {
            return None;
        }
        let found: Vec<_> = (0..count as usize).filter_map(|i| std::ptr::read(list.add(i))).collect();
        CoTaskMemFree(Some(list as *const c_void));
        found.iter().find_map(|own| own.ActivateObject::<IMFTransform>().ok())
    }
}

impl Decoder {
    fn new(video: &Video) -> Option<Self> {
        let input = match video.codec {
            Codec::Vp8 => MFVideoFormat_VP80,
            Codec::Vp9 => MFVideoFormat_VP90,
        };
        let transform = find(input)?;
        unsafe {
            let kind = media_type()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            kind.SetGUID(&MF_MT_SUBTYPE, &input).ok()?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, u64::from(video.width) << 32 | u64::from(video.height)).ok()?;
            transform.SetInputType(0, &kind, 0).ok()?;
        }
        let (width, height) = (video.width as usize, video.height as usize);
        let mut own = Self { transform, stride: 0, lines: 0, width, height };
        own.choose()?;
        Some(own)
    }

    fn choose(&mut self) -> Option<()> {
        unsafe {
            let kind = (0..32)
                .map_while(|i| self.transform.GetOutputAvailableType(0, i).ok())
                .find(|kind| kind.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|own| own == MFVideoFormat_NV12))?;
            self.transform.SetOutputType(0, &kind, 0).ok()?;
            let size = kind.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let (width, height) = ((size >> 32) as usize, size as u32 as usize);
            let stride = kind.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(width, |own| own as i32 as usize);
            if stride < self.width || stride > 1 << 14 || height < self.height || height > 1 << 14 {
                return None;
            }
            (self.stride, self.lines) = (stride, height);
        }
        Some(())
    }

    fn restart(&self) {
        let _ = unsafe { self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0) };
    }

    /// One frame goes in and the same one goes out.
    fn frame(&mut self, data: &[u8], time: i64) -> Option<Planes> {
        unsafe { self.transform.ProcessInput(0, &sample(data, 0, time)?, 0).ok()? };
        if let Some(ready) = self.output()? {
            return Some(ready);
        }
        // Some decoders wait for the next frame.
        unsafe { self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0).ok()? };
        self.output()?
    }

    fn output(&mut self) -> Option<Option<Planes>> {
        // The size can be told anew before the first frame.
        for _ in 0..4 {
            let info = unsafe { self.transform.GetOutputStreamInfo(0).ok()? };
            let gives = MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
            let place = if info.dwFlags & gives as u32 == 0 { Some(sample(&[], info.cbSize.max(1), 0)?) } else { None };
            let mut parts = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(place), ..Default::default() }];
            let mut status = 0;
            let result = unsafe { self.transform.ProcessOutput(0, &mut parts, &mut status) };
            let [part] = parts;
            drop(ManuallyDrop::into_inner(part.pEvents));
            let ready = ManuallyDrop::into_inner(part.pSample);
            match result {
                Ok(()) => return Some(Some(self.planes(&ready?)?)),
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.choose()?,
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Some(None),
                Err(_) => return None,
            }
        }
        None
    }

    fn planes(&self, ready: &IMFSample) -> Option<Planes> {
        let (width, height) = (self.width, self.height);
        unsafe {
            let buffer = ready.ConvertToContiguousBuffer().ok()?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut length)).ok()?;
            let result = (!data.is_null()).then(|| std::slice::from_raw_parts(data, length as usize)).and_then(|all| {
                let rows = |from: usize, count: usize, wide: usize| -> Option<Vec<u8>> {
                    let mut result = Vec::with_capacity(count * wide);
                    for row in 0..count {
                        let at = from + row * self.stride;
                        result.extend_from_slice(all.get(at..at + wide)?);
                    }
                    Some(result)
                };
                Some(Planes {
                    light: rows(0, height, width)?,
                    colors: rows(self.stride * self.lines, height.div_ceil(2), width.div_ceil(2) * 2)?,
                    width,
                    height,
                })
            });
            let _ = buffer.Unlock();
            result
        }
    }
}

/// Blue, green, red and the opacity that is not in the colors, by the usual matrix of BT.601.
fn picture(planes: &Planes, alpha: Option<&Planes>, side: u32) -> Option<Frame> {
    let (width, height) = (planes.width, planes.height);
    let alpha = alpha.filter(|own| (own.width, own.height) == (width, height));
    let row = width.div_ceil(2) * 2;
    let most = width.max(height).max(1);
    let side = (side as usize).clamp(1, most);
    let (wide, tall) = ((width * side / most).max(1), (height * side / most).max(1));
    // Every point is the middle of all points that are under it.
    let across: Vec<_> = (0..wide).map(|x| edges(x, wide, width)).collect();
    // A few points of many are enough for a small picture.
    let step = (most / side / 4).max(1);
    let mut result = Vec::with_capacity(wide * tall * 4);
    for y in 0..tall {
        let down = edges(y, tall, height);
        for x in &across {
            let (mut sum, mut opacity, mut count) = ([0i64; 3], 0i64, 0i64);
            for own in down.clone().step_by(step) {
                for at in x.clone().step_by(step) {
                    let place = own * width + at;
                    let part = alpha.map_or(255, |alpha| i64::from(alpha.light[place]));
                    count += 1;
                    if part == 0 {
                        continue;
                    }
                    let color = own / 2 * row + at / 2 * 2;
                    opacity += part;
                    sum[0] += part * (i64::from(planes.light[place]) - 16);
                    sum[1] += part * (i64::from(planes.colors[color]) - 128);
                    sum[2] += part * (i64::from(planes.colors[color + 1]) - 128);
                }
            }
            if opacity == 0 {
                result.extend([0; 4]);
                continue;
            }
            let [light, blue, red] = sum;
            let whole = |value: i64| ((value + 128 * opacity) / (256 * opacity)).clamp(0, 255) as u8;
            result.extend([
                whole(298 * light + 516 * blue),
                whole(298 * light - 100 * blue - 208 * red),
                whole(298 * light + 409 * red),
                ((opacity + count / 2) / count) as u8,
            ]);
        }
    }
    Some(Frame::new(RgbaImage::from_raw(wide as u32, tall as u32, result)?))
}

fn edges(at: usize, count: usize, full: usize) -> Range<usize> {
    let from = at * full / count;
    from..((at + 1) * full / count).max(from + 1)
}

/// Both parts of a sticker, one frame after another.
pub(super) struct Reader<'a> {
    data: &'a [u8],
    video: Video,
    colors: Decoder,
    alpha: Option<Decoder>,
    next: usize,
}

impl<'a> Reader<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        let mut video = webm::read(data)?;
        let first = video.frames.iter().position(|frame| frame.key)?;
        video.frames.drain(..first);
        let last = video.frames.last()?.at;
        if video.width.max(video.height) > MOST || last > LONGEST {
            return None;
        }
        video.duration = video.duration.min(last + 1000);
        let colors = Decoder::new(&video)?;
        let alpha = if video.alpha { Some(Decoder::new(&video)?) } else { None };
        Some(Self { data, video, colors, alpha, next: 0 })
    }

    pub fn rewind(&mut self) {
        self.next = 0;
        self.colors.restart();
        if let Some(alpha) = &self.alpha {
            alpha.restart();
        }
    }

    /// The time of the next frame and how long the whole sticker is.
    pub fn time(&self) -> Option<Duration> {
        Some(Duration::from_millis(self.video.frames.get(self.next)?.at))
    }

    pub fn length(&self) -> Duration {
        let last = self.video.frames.last().map_or(0, |frame| frame.at);
        Duration::from_millis(self.video.duration.max(last + 16))
    }

    pub fn frame(&mut self, side: u32) -> Option<Frame> {
        let own = self.video.frames.get(self.next)?;
        self.next += 1;
        let time = own.at as i64 * 10_000;
        let planes = self.colors.frame(self.data.get(own.data.clone())?, time)?;
        let alpha = match (&mut self.alpha, &own.alpha) {
            (Some(alpha), Some(part)) => Some(alpha.frame(self.data.get(part.clone())?, time)?),
            _ => None,
        };
        picture(&planes, alpha.as_ref(), side)
    }
}

/// All frames of an emoji that is a video, there are not many of them.
pub(super) fn clip(data: &[u8], side: u32) -> Option<super::Clip> {
    const FRAMES: usize = 200;
    ready(|| {
        let mut own = Reader::open(data)?;
        let mut frames = Vec::new();
        while own.time().is_some() && frames.len() < FRAMES {
            frames.push(own.frame(side)?.into_buffer());
        }
        (!frames.is_empty()).then(|| super::Clip { rate: frames.len() as f64 / own.length().as_secs_f64(), frames })
    })
}

/// Calls it with everything of Windows that is needed.
pub(super) fn ready<R>(work: impl FnOnce() -> Option<R>) -> Option<R> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()? };
    let result = Started::new().and_then(|_started| work());
    unsafe { CoUninitialize() };
    result
}

pub(super) fn play(
    data: &[u8],
    side: u32,
    times: Repeat,
    commands: &mpsc::Receiver<Command>,
    tx: &async_channel::Sender<Event>,
) -> Option<()> {
    ready(|| {
        let mut own = Reader::open(data)?;
        let _active = Active::new(&GIF);
        let mut start = Instant::now();
        let count = own.video.frames.len();
        // Small ones are decoded only once.
        let small = times == Repeat::Forever && count * (side as usize).pow(2) * 4 <= SMALL;
        let mut kept: Vec<Frame> = Vec::new();
        loop {
            while let Some(time) = own.time() {
                let frame = match kept.get(own.next) {
                    Some(frame) => {
                        own.next += 1;
                        frame.clone()
                    }
                    None => own.frame(side)?,
                };
                if small && kept.len() < own.next {
                    kept.push(frame.clone());
                }
                match commands.recv_timeout((start + time).saturating_duration_since(Instant::now())) {
                    Ok(Command::Pause(true)) => {
                        let paused = Instant::now();
                        while !matches!(commands.recv().ok()?, Command::Pause(false)) {}
                        start += paused.elapsed();
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Some(()),
                    _ => {}
                }
                tx.send_blocking(Event::Frame(frame)).ok()?;
                if times == Repeat::Never {
                    break;
                }
            }
            if times != Repeat::Forever || own.video.frames.len() < 2 {
                // The picture stays until it is not needed.
                while commands.recv().is_ok() {}
                return Some(());
            }
            own.rewind();
            // A slow computer does not hurry to catch up.
            start = (start + own.length()).max(Instant::now());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_mixed_by_their_opacity() {
        let planes = Planes { light: vec![235, 16, 235, 16], colors: vec![128, 128], width: 2, height: 2 };
        let alpha = Planes { light: vec![255, 0, 255, 0], colors: Vec::new(), width: 2, height: 2 };
        let full = picture(&planes, Some(&alpha), 512).unwrap();
        assert_eq!(full.buffer().as_raw()[..8], [255, 255, 255, 255, 0, 0, 0, 0]);
        // The black that can not be seen does not make it darker.
        assert_eq!(picture(&planes, Some(&alpha), 1).unwrap().buffer().as_raw()[..], [255, 255, 255, 128]);
        assert_eq!(picture(&planes, None, 1).unwrap().buffer().get_pixel(0, 0).0[3], 255);
    }

    /// `KOMARU_WEBM` is a red picture, its left half can not be seen.
    #[test]
    #[ignore = "needs a video"]
    fn stickers_have_an_opacity() {
        let data = std::fs::read(std::env::var_os("KOMARU_WEBM").unwrap()).unwrap();
        ready(|| {
            let mut own = Reader::open(&data).expect("opened");
            let started = Instant::now();
            let mut count = 0;
            for _ in 0..2 {
                while own.time().is_some() {
                    let frame = own.frame(256).expect("decoded");
                    let (wide, tall) = frame.buffer().dimensions();
                    assert_eq!(frame.buffer().get_pixel(wide / 8, tall / 2).0[3], 0);
                    let [blue, green, red, alpha] = frame.buffer().get_pixel(wide * 7 / 8, tall / 2).0;
                    assert!(red > 235 && green < 25 && blue < 25 && alpha > 250, "{red} {green} {blue} {alpha}");
                    count += 1;
                }
                own.rewind();
            }
            let each = started.elapsed().as_secs_f32() * 1000. / count as f32;
            eprintln!("{count} frames, {each:.1} ms for each");
            Some(())
        })
        .expect("Windows can not do it");
    }
}

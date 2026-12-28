//! Pictures and videos for stories: everything stands on a high canvas, by
//! `media/media_video_canvas.cpp` and `media/media_video_encode.cpp`.

pub mod editor;
use super::frame;
use super::video::{Reader, Sample, Started, attributes, media, media_type, wide};
use image::{Frame, Rgba, RgbaImage, imageops};
use std::ffi::c_void;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::{GUID, HRESULT, Interface, PCWSTR};

const PHOTO: (u32, u32) = (1080, 1920);
const VIDEO: (u32, u32) = (720, 1280);
/// Longer videos are cut.
pub const LONGEST: Duration = Duration::from_secs(60);
/// A minute has to be less than 30 megabytes.
const BITRATE: u32 = 3_200_000;
const AUDIO_STREAM: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

pub struct Ready {
    pub preview: Frame,
    pub duration: Duration,
    /// The sound could not be taken.
    pub silent: bool,
    pub cut: bool,
}

/// By `AdaptColor`.
fn adapted(color: [u8; 4]) -> [f32; 3] {
    let own = [0, 1, 2].map(|i| f32::from(color[i]) / 255.);
    let (most, least) = (own.iter().copied().fold(0., f32::max), own.iter().copied().fold(1., f32::min));
    let old = if most > 0. { (most - least) / most } else { 0. };
    let value = (most - 0.05).clamp(0.15, 0.85);
    let new = match old {
        o if o <= 0.1 || o > 0.95 => o,
        o if o <= 0.5 => (o + 0.2).min(1.),
        o if o > 0.8 => (o - 0.4).max(0.),
        o => o,
    };
    // The hue stays, so parts keep their places between the largest and the smallest.
    own.map(|part| {
        let place = if most > least { (most - part) / (most - least) } else { 0. };
        value * (1. - new * place) * 255.
    })
}

/// Colors for the top and for the bottom of the canvas.
fn background(picture: &RgbaImage) -> [[f32; 3]; 2] {
    let (width, height) = picture.dimensions();
    let side = 240. / width.max(height).max(1) as f32;
    let small = |size: u32| ((size as f32 * side).round() as u32).max(1);
    let sample = imageops::resize(picture, small(width), small(height), imageops::FilterType::Triangle);
    let at = |part: f32| sample.get_pixel(sample.width() / 2, ((sample.height() as f32 * part) as u32).min(sample.height() - 1)).0;
    [adapted(at(0.1)), adapted(at(0.9))]
}

/// Where a picture stands, it can be larger than the canvas.
fn placement((width, height): (u32, u32), canvas: (u32, u32)) -> (i64, i64, u32, u32) {
    let (own, tall) = (width.max(1) as f64, height.max(1) as f64);
    let mut scale = f64::from(canvas.0) / own;
    if tall / own > 1.29 {
        scale = scale.max(f64::from(canvas.1) / tall);
    }
    let (own, tall) = ((own * scale).round().max(1.) as u32, (tall * scale).round().max(1.) as u32);
    ((i64::from(canvas.0) - i64::from(own)) / 2, (i64::from(canvas.1) - i64::from(tall)) / 2, own, tall)
}

fn empty_canvas((width, height): (u32, u32), [top, bottom]: [[f32; 3]; 2]) -> RgbaImage {
    RgbaImage::from_fn(width, height, |_, y| {
        let part = y as f32 / (height - 1).max(1) as f32;
        let own = |i: usize| (top[i] + (bottom[i] - top[i]) * part).round() as u8;
        Rgba([own(0), own(1), own(2), 255])
    })
}

fn put(canvas: &mut RgbaImage, picture: &RgbaImage, filter: imageops::FilterType) {
    let (x, y, width, height) = placement(picture.dimensions(), canvas.dimensions());
    if picture.dimensions() == (width, height) {
        imageops::overlay(canvas, picture, x, y);
    } else {
        imageops::overlay(canvas, &imageops::resize(picture, width, height, filter), x, y);
    }
}

fn preview(canvas: &RgbaImage) -> RgbaImage {
    imageops::resize(canvas, 270, 480, imageops::FilterType::Triangle)
}

/// Makes a picture for a story.
pub fn photo(from: &Path, to: &Path) -> Option<Ready> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::open(from).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = reader.orientation().ok()?;
    let mut picture = image::DynamicImage::from_decoder(reader).ok()?;
    picture.apply_orientation(turned);
    let picture = picture.into_rgba8();
    let mut canvas = empty_canvas(PHOTO, background(&picture));
    put(&mut canvas, &picture, imageops::FilterType::Lanczos3);
    save_photo(canvas, to)
}

fn save_photo(canvas: RgbaImage, to: &Path) -> Option<Ready> {
    let small = preview(&canvas);
    let file = std::fs::File::create(to).ok()?;
    let canvas = image::DynamicImage::from(canvas).into_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, 87).encode_image(&canvas).ok()?;
    Some(Ready { preview: frame(Frame::new(small)), duration: Duration::ZERO, silent: false, cut: false })
}

fn memory(size: u32) -> Option<IMFMediaBuffer> {
    type Create = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
    unsafe {
        let create = media()?.platform.get::<Create>(b"MFCreateMemoryBuffer\0").ok()?;
        let mut raw = std::ptr::null_mut();
        create(size, &mut raw).ok().ok()?;
        (!raw.is_null()).then(|| IMFMediaBuffer::from_raw(raw))
    }
}

fn sample(pixels: &[u8], time: Duration, length: Duration) -> Option<IMFSample> {
    type Create = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    unsafe {
        let buffer = memory(pixels.len() as u32)?;
        let mut data = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None).ok()?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), data, pixels.len());
        buffer.Unlock().ok()?;
        buffer.SetCurrentLength(pixels.len() as u32).ok()?;
        let create = media()?.platform.get::<Create>(b"MFCreateSample\0").ok()?;
        let mut raw = std::ptr::null_mut();
        create(&mut raw).ok().ok()?;
        if raw.is_null() {
            return None;
        }
        let sample = IMFSample::from_raw(raw);
        sample.AddBuffer(&buffer).ok()?;
        sample.SetSampleTime((time.as_nanos() / 100) as i64).ok()?;
        sample.SetSampleDuration((length.as_nanos() / 100) as i64).ok()?;
        Some(sample)
    }
}

fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

fn video_type(format: &GUID) -> Option<IMFMediaType> {
    unsafe {
        let kind = media_type()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
        kind.SetGUID(&MF_MT_SUBTYPE, format).ok()?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).ok()?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(VIDEO.0, VIDEO.1)).ok()?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(30, 1)).ok()?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1)).ok()?;
        Some(kind)
    }
}

/// The sound of the file and its place in the new one.
struct Track {
    reader: IMFSourceReader,
    stream: u32,
    next: Option<(Duration, IMFSample)>,
}

impl Track {
    /// Nothing when there is no sound, an error when it can not be used.
    fn open(from: &Path, writer: &IMFSinkWriter) -> Result<Option<Self>, ()> {
        let Some(reader) = source(from) else { return Ok(None) };
        unsafe {
            let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
            if reader.SetStreamSelection(AUDIO_STREAM, true).is_err() {
                return Ok(None);
            }
        }
        Self::connect(reader, writer).map(Some).ok_or(())
    }

    fn connect(reader: IMFSourceReader, writer: &IMFSinkWriter) -> Option<Self> {
        unsafe {
            let wanted = media_type()?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).ok()?;
            wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).ok()?;
            reader.SetCurrentMediaType(AUDIO_STREAM, None, &wanted).ok()?;
            let own = reader.GetCurrentMediaType(AUDIO_STREAM).ok()?;
            let rate = own.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).ok()?;
            let channels = own.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).ok()?;
            let out = media_type()?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).ok()?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).ok()?;
            out.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).ok()?;
            out.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, if rate == 44100 { rate } else { 48000 }).ok()?;
            out.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels.clamp(1, 2)).ok()?;
            out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16000).ok()?;
            let stream = writer.AddStream(&out).ok()?;
            writer.SetInputMediaType(stream, &own, None).ok()?;
            Some(Self { reader, stream, next: None })
        }
    }

    fn load(&mut self) -> Option<()> {
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            unsafe {
                self.reader
                    .ReadSample(AUDIO_STREAM, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))
                    .ok()?;
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                return None;
            }
            if let Some(sample) = sample {
                self.next = Some((Duration::from_nanos(time.max(0) as u64 * 100), sample));
                return Some(());
            }
        }
    }

    /// Writes the sound until a time, false when nothing is left.
    fn write(&mut self, writer: &IMFSinkWriter, till: Duration) -> Option<bool> {
        loop {
            if self.next.is_none() && self.load().is_none() {
                return Some(false);
            }
            if self.next.as_ref().is_some_and(|(time, _)| *time >= till) {
                return Some(true);
            }
            let (_, sample) = self.next.take()?;
            unsafe { writer.WriteSample(self.stream, &sample).ok()? };
        }
    }
}

fn source(from: &Path) -> Option<IMFSourceReader> {
    type Create = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;
    let url = wide(from);
    unsafe {
        let create = media()?.reader.get::<Create>(b"MFCreateSourceReaderFromURL\0").ok()?;
        let mut raw = std::ptr::null_mut();
        create(PCWSTR(url.as_ptr()), std::ptr::null_mut(), &mut raw).ok().ok()?;
        (!raw.is_null()).then(|| IMFSourceReader::from_raw(raw))
    }
}

fn sink(to: &Path) -> Option<IMFSinkWriter> {
    type Create = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    let url = wide(to);
    unsafe {
        let options = attributes(1)?;
        options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1).ok()?;
        let create = media()?.reader.get::<Create>(b"MFCreateSinkWriterFromURL\0").ok()?;
        let mut raw = std::ptr::null_mut();
        create(PCWSTR(url.as_ptr()), std::ptr::null_mut(), options.as_raw(), &mut raw).ok().ok()?;
        (!raw.is_null()).then(|| IMFSinkWriter::from_raw(raw))
    }
}

/// Boxes of a file: their names and places with the headers.
fn boxes(data: &[u8], from: usize, till: usize) -> Option<Vec<([u8; 4], std::ops::Range<usize>)>> {
    let mut list = vec![];
    let mut at = from;
    while at + 8 <= till {
        let short = u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize;
        let size = match short {
            0 => till - at,
            1 => usize::try_from(u64::from_be_bytes(data.get(at + 8..at + 16)?.try_into().ok()?)).ok()?,
            size => size,
        };
        if size < 8 || size > till - at {
            return None;
        }
        list.push((data[at + 4..at + 8].try_into().ok()?, at..at + size));
        at += size;
    }
    Some(list)
}

/// Moves places of the data that are written in the index.
fn shift_index(index: &mut [u8], range: std::ops::Range<usize>, by: u64) -> Option<()> {
    for (name, place) in boxes(index, range.start, range.end)? {
        let inside = place.start + 8;
        match &name {
            b"trak" | b"mdia" | b"minf" | b"stbl" => shift_index(index, inside..place.end, by)?,
            b"stco" | b"co64" => {
                let side = if &name == b"stco" { 4 } else { 8 };
                for own in index.get_mut(inside + 8..place.end)?.chunks_exact_mut(side) {
                    let old = own.iter().fold(0, |sum, byte| sum << 8 | u64::from(*byte));
                    let new = (old + by).to_be_bytes();
                    own.copy_from_slice(&new[8 - side..]);
                }
            }
            _ => {}
        }
    }
    Some(())
}

/// Puts the index before the data, so the video can be watched while it is loaded.
fn index_first(path: &Path) -> Option<()> {
    let data = std::fs::read(path).ok()?;
    let list = boxes(&data, 0, data.len())?;
    let place = |name: &[u8; 4]| list.iter().find(|(own, _)| own == name).map(|(_, place)| place.clone());
    let (index, media) = (place(b"moov")?, place(b"mdat")?);
    if index.start < media.start {
        return Some(());
    }
    let mut moved = data[index.clone()].to_vec();
    let length = moved.len();
    shift_index(&mut moved, 8..length, length as u64)?;
    let mut result = Vec::with_capacity(data.len());
    result.extend(&data[..media.start]);
    result.extend(moved);
    result.extend(&data[media.start..index.start]);
    result.extend(&data[index.end..]);
    std::fs::write(path, result).ok()
}

struct Com;

impl Com {
    fn new() -> Self {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Makes a video for a story, it takes some time.
pub fn video(from: &Path, to: &Path) -> Option<Ready> {
    std::thread::scope(|scope| scope.spawn(|| encode(from, to)).join().ok()).flatten()
}

fn encode(from: &Path, to: &Path) -> Option<Ready> {
    let _com = Com::new();
    let _started = Started::new()?;
    let (width, height) = {
        let probe = Reader::open(from, 8192)?;
        (probe.width, probe.height)
    };
    let (_, _, own, tall) = placement((width, height), VIDEO);
    let mut reader = Reader::open(from, own.max(tall))?;
    let writer = sink(to)?;
    let stream = unsafe {
        let out = video_type(&MFVideoFormat_H264)?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, BITRATE).ok()?;
        out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).ok()?;
        let stream = writer.AddStream(&out).ok()?;
        let input = video_type(&MFVideoFormat_RGB32)?;
        input.SetUINT32(&MF_MT_DEFAULT_STRIDE, VIDEO.0 * 4).ok()?;
        writer.SetInputMediaType(stream, &input, None).ok()?;
        stream
    };
    let track = Track::open(from, &writer);
    let silent = track.is_err();
    let mut track = track.ok().flatten();
    unsafe { writer.BeginWriting().ok()? };

    // As often as 30 times a second, each picture waits for the time of the next one.
    let step = Duration::from_micros(33_333);
    let (mut empty, mut small): (Option<RgbaImage>, Option<RgbaImage>) = (None, None);
    let mut waiting: Option<(Duration, RgbaImage)> = None;
    let mut first = None;
    let mut cut = false;
    let flush = |waiting: &mut Option<(Duration, RgbaImage)>, till: Duration| -> Option<()> {
        if let Some((time, picture)) = waiting.take() {
            let sample = sample(picture.as_raw(), time, till.saturating_sub(time))?;
            unsafe { writer.WriteSample(stream, &sample).ok()? };
        }
        Some(())
    };
    let mut end = Duration::ZERO;
    loop {
        let last = waiting.as_ref().map(|(time, _)| *time);
        let wanted = |time: Duration| last.is_none_or(|last| time.saturating_sub(first.unwrap_or_default()) >= last + step * 9 / 10);
        let (time, picture) = match reader.read(wanted)? {
            Sample::Frame(time, picture) => (time, picture),
            Sample::Nothing => continue,
            Sample::End => break,
        };
        let time = time.saturating_sub(*first.get_or_insert(time));
        end = time + step;
        if time >= LONGEST {
            cut = true;
            break;
        }
        let Some(picture) = picture else { continue };
        let picture = picture.into_buffer();
        let mut canvas = empty.get_or_insert_with(|| empty_canvas(VIDEO, background(&picture))).clone();
        put(&mut canvas, &picture, imageops::FilterType::Triangle);
        small.get_or_insert_with(|| preview(&canvas));
        flush(&mut waiting, time)?;
        waiting = Some((time, canvas));
        if let Some(own) = &mut track {
            own.write(&writer, time + step)?;
        }
    }
    let end = end.min(LONGEST);
    flush(&mut waiting, end)?;
    if let Some(own) = &mut track {
        own.write(&writer, end)?;
    }
    let small = small?;
    unsafe { writer.Finalize().ok()? };
    drop(writer);
    index_first(to)?;
    // Its colors are already as the window wants them.
    Some(Ready { preview: Frame::new(small), duration: end, silent, cut })
}

#[test]
fn pictures_stand_on_a_canvas() {
    assert_eq!(placement((1280, 720), VIDEO), (0, 437, 720, 405));
    // A high one covers all of it.
    assert_eq!(placement((1000, 1500), VIDEO), (-66, 0, 853, 1280));
    assert_eq!(placement((720, 1280), VIDEO), (0, 0, 720, 1280));
    assert_eq!(adapted([0, 0, 0, 255]).map(f32::round), [38.; 3]);
    let [red, green, blue] = adapted([200, 100, 100, 255]);
    assert!(red > green && (green - blue).abs() < 0.01 && green < 90.);
    let folder = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().join("a.png"), folder.path().join("b.jpg"));
    RgbaImage::from_pixel(400, 200, Rgba([250, 200, 10, 255])).save(&from).unwrap();
    let ready = photo(&from, &to).unwrap();
    assert_eq!(ready.preview.buffer().dimensions(), (270, 480));
    assert_eq!(image::open(&to).unwrap().to_rgb8().dimensions(), PHOTO);
    assert!(photo(&to.with_extension("txt"), &from).is_none());
}

/// Needs a real file in `KOMARU_VIDEO`, the result stays beside it.
#[test]
#[ignore]
fn makes_a_video_for_a_story() {
    let from = std::path::PathBuf::from(std::env::var_os("KOMARU_VIDEO").unwrap());
    let to = from.with_extension("story.mp4");
    let since = std::time::Instant::now();
    let ready = video(&from, &to).expect("no video");
    println!("{:?} in {:?}, silent {}, cut {}", ready.duration, since.elapsed(), ready.silent, ready.cut);
    let made = video(&to, &to.with_extension("again.mp4")).unwrap();
    assert!((made.duration.as_secs_f32() - ready.duration.as_secs_f32()).abs() < 0.2);
}

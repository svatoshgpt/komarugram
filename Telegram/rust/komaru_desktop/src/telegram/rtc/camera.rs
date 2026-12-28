use super::codec::{self, Codec, Runtime};
use std::time::{Duration, Instant};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{Error, Result};

struct Source(IMFMediaSource);
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Shutdown();
        }
    }
}
/// The name of the chosen camera, empty for the first one.
static CHOSEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn choose(name: &str) {
    if let Ok(mut chosen) = CHOSEN.lock() {
        *chosen = name.to_owned();
    }
}

fn name(device: &IMFActivate) -> Option<String> {
    unsafe {
        let mut text = windows::core::PWSTR::null();
        let mut size = 0;
        device
            .GetAllocatedString(&MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, &mut text, &mut size)
            .ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        name
    }
}

/// Only reads the names, nothing is opened.
pub fn names() -> Vec<String> {
    let Ok(_runtime) = Runtime::start() else {
        return vec![];
    };
    cameras().map(|list| list.iter().filter_map(name).collect()).unwrap_or_default()
}

fn cameras() -> Result<Vec<IMFActivate>> {
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.unwrap();
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let mut ptr = std::ptr::null_mut();
        let mut count = 0;
        MFEnumDeviceSources(&attrs, &mut ptr, &mut count)?;
        if ptr.is_null() || count == 0 {
            CoTaskMemFree(Some(ptr.cast()));
            return Err(Error::from_hresult(MF_E_NOT_FOUND));
        }
        let devices = std::slice::from_raw_parts_mut(ptr, count as usize);
        let list = devices.iter_mut().filter_map(Option::take).collect();
        CoTaskMemFree(Some(ptr.cast()));
        Ok(list)
    }
}

fn open() -> Result<Source> {
    let list = cameras()?;
    let chosen = CHOSEN.lock().map(|chosen| chosen.clone()).unwrap_or_default();
    let device = list
        .iter()
        .find(|device| !chosen.is_empty() && name(device).is_some_and(|own| own == chosen))
        .or(list.first())
        .ok_or_else(|| Error::from_hresult(MF_E_NOT_FOUND))?;
    Ok(Source(unsafe { device.ActivateObject()? }))
}

pub fn start() -> async_channel::Receiver<Vec<u8>> {
    let (tx, rx) = async_channel::bounded(2);
    std::thread::spawn(move || {
        let _ = capture(tx);
    });
    rx
}
fn capture(tx: async_channel::Sender<Vec<u8>>) -> Result<()> {
    let _runtime = Runtime::start()?;
    if tx.is_closed() {
        return Ok(());
    }
    let mut encoder = Codec::new(true, 640, 480)?;
    let source = open()?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    unsafe {
        let reader = MFCreateSourceReaderFromMediaSource(&source.0, None)?;
        let t = codec::format(&MFVideoFormat_NV12, 0, 0)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, (640u64 << 32) | 480)?;
        let yuy2 = reader.SetCurrentMediaType(stream, None, &t).is_err();
        if yuy2 {
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_YUY2)?;
            reader.SetCurrentMediaType(stream, None, &t)?;
        }
        let actual = reader.GetCurrentMediaType(stream)?;
        if actual.GetUINT64(&MF_MT_FRAME_SIZE)? != (640u64 << 32) | 480
            || actual.GetGUID(&MF_MT_SUBTYPE)? != t.GetGUID(&MF_MT_SUBTYPE)?
        {
            return Err(Error::from_hresult(MF_E_INVALIDMEDIATYPE));
        }
        let mut next = Instant::now();
        while !tx.is_closed() {
            let mut flags = 0;
            let mut frame = None;
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut frame))?;
            if flags
                & (MF_SOURCE_READERF_ERROR.0
                    | MF_SOURCE_READERF_ENDOFSTREAM.0
                    | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0) as u32
                != 0
            {
                break;
            }
            let Some(frame) = frame else {
                continue;
            };
            let now = Instant::now();
            if now < next || tx.is_full() {
                continue;
            }
            next = now + Duration::from_millis(60);
            let bytes = codec::bytes(&frame)?;
            let bytes = if yuy2 {
                nv12(&bytes, 640, 480).ok_or_else(|| Error::from_hresult(MF_E_INVALIDMEDIATYPE))?
            } else {
                bytes
            };
            if bytes.len() != 640 * 480 * 3 / 2 {
                break;
            }
            if let Some(packet) = encoder.process(&bytes)?
                && tx.try_send(packet).is_err()
            {
                break;
            }
        }
    }
    Ok(())
}

fn nv12(yuy2: &[u8], w: usize, h: usize) -> Option<Vec<u8>> {
    if w == 0
        || h == 0
        || w % 2 != 0
        || h % 2 != 0
        || yuy2.len() != w.checked_mul(h)?.checked_mul(2)?
    {
        return None;
    }
    let mut dst = Vec::with_capacity(w * h * 3 / 2);
    dst.extend(yuy2.iter().step_by(2).copied());
    for rows in yuy2.chunks_exact(4 * w) {
        let (a, b) = rows.split_at(2 * w);
        for i in (1..2 * w).step_by(2) {
            dst.push(((a[i] as u16 + b[i] as u16 + 1) / 2) as u8);
        }
    }
    Some(dst)
}

#[test]
fn yuy2_preserves_luma_and_averages_chroma() {
    let data = [1, 20, 2, 30, 3, 40, 4, 50, 5, 60, 6, 70, 7, 80, 8, 90];
    assert_eq!(
        nv12(&data, 4, 2).unwrap(),
        [1, 2, 3, 4, 5, 6, 7, 8, 40, 50, 60, 70]
    );
    assert!(nv12(&data[..15], 4, 2).is_none());
}

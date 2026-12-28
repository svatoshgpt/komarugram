//! Files and pictures from the clipboard, GPUI knows only a part of them.

use std::path::PathBuf;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::UI::Shell::DragQueryFileW;

pub enum Pasted {
    Files(Vec<PathBuf>),
    /// Bytes of a PNG.
    Picture(Vec<u8>),
}

struct Opened;

impl Opened {
    fn new() -> Option<Self> {
        // Somebody else can hold it for a moment.
        for _ in 0..5 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        const MOST: usize = 256 << 20;
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let size = GlobalSize(handle);
            let data = GlobalLock(handle);
            if data.is_null() {
                return None;
            }
            let bytes = (size <= MOST).then(|| std::slice::from_raw_parts(data.cast::<u8>(), size).to_vec());
            GlobalUnlock(handle);
            bytes
        }
    }

    fn files(&self) -> Vec<PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        unsafe {
            let handle = GetClipboardData(u32::from(CF_HDROP));
            if handle.is_null() {
                return Vec::new();
            }
            let count = DragQueryFileW(handle, u32::MAX, std::ptr::null_mut(), 0);
            (0..count.min(100))
                .map(|i| {
                    let length = DragQueryFileW(handle, i, std::ptr::null_mut(), 0) as usize;
                    let mut name = vec![0u16; length + 1];
                    DragQueryFileW(handle, i, name.as_mut_ptr(), name.len() as u32);
                    PathBuf::from(std::ffi::OsString::from_wide(&name[..length]))
                })
                .collect()
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) != 0 }
}

/// A bitmap of Windows as a PNG.
fn bitmap(data: &[u8]) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let header = long(0)? as usize;
    let (width, signed) = (long(4)? as i32, long(8)? as i32);
    let bits = u16::from_le_bytes(data.get(14..16)?.try_into().ok()?);
    let compression = long(16)?;
    let height = signed.unsigned_abs();
    let width = u32::try_from(width).ok()?;
    if width == 0 || height == 0 || width > 20_000 || height > 20_000 || !matches!(bits, 24 | 32) {
        return None;
    }
    // Masks of the colors stand after a short header.
    let start = match compression {
        0 => header,
        3 if header == 40 => header + 12,
        3 => header,
        _ => return None,
    };
    let step = usize::from(bits / 8);
    let row = (width as usize * step).div_ceil(4) * 4;
    let pixels = data.get(start..start.checked_add(row.checked_mul(height as usize)?)?)?;
    // Many programs leave the last byte empty.
    let opaque = bits == 24 || pixels.chunks_exact(4).all(|pixel| pixel[3] == 0);
    let image = image::RgbaImage::from_fn(width, height, |x, y| {
        let line = if signed > 0 { height - 1 - y } else { y } as usize;
        let at = line * row + x as usize * step;
        let alpha = if opaque { 255 } else { pixels[at + 3] };
        image::Rgba([pixels[at + 2], pixels[at + 1], pixels[at], alpha])
    });
    let mut result = std::io::Cursor::new(Vec::new());
    image.write_to(&mut result, image::ImageFormat::Png).ok()?;
    Some(result.into_inner())
}

/// Nothing when there is a text, it goes to the field.
pub fn read() -> Option<Pasted> {
    let files = has(u32::from(CF_HDROP));
    if !files && has(u32::from(CF_UNICODETEXT)) {
        return None;
    }
    let name: Vec<u16> = "PNG\0".encode_utf16().collect();
    let png = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
    let opened = Opened::new()?;
    if files {
        let files = opened.files();
        return (!files.is_empty()).then_some(Pasted::Files(files));
    }
    if png != 0 && has(png) {
        let bytes = opened.bytes(png).filter(|bytes| bytes.starts_with(b"\x89PNG"));
        if let Some(bytes) = bytes {
            return Some(Pasted::Picture(bytes));
        }
    }
    let data = opened.bytes(u32::from(CF_DIB))?;
    drop(opened);
    bitmap(&data).map(Pasted::Picture)
}

#[test]
fn bitmaps_of_windows_become_pictures() {
    let mut data = vec![0u8; 40];
    data[0] = 40;
    data[4] = 1;
    data[8] = 2;
    data[14] = 24;
    // The last line goes first: blue, then red.
    data.extend([255, 0, 0, 0, 0, 0, 255, 0]);
    let image = image::load_from_memory(&bitmap(&data).unwrap()).unwrap().into_rgba8();
    assert_eq!((image.dimensions(), image.get_pixel(0, 0).0, image.get_pixel(0, 1).0), ((1, 2), [255, 0, 0, 255], [0, 0, 255, 255]));
    data[14] = 32;
    let image = image::load_from_memory(&bitmap(&data).unwrap()).unwrap().into_rgba8();
    assert_eq!(image.get_pixel(0, 1).0, [0, 0, 255, 255]);
    assert!(bitmap(&data[..44]).is_none() && bitmap(&[]).is_none());
}

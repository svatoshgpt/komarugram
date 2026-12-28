//! Animated stickers in the TGS format. The files come from other people.

use std::ffi::{CString, c_char};
use std::io::Read;
use std::ptr::NonNull;

/// By `lottie_common.h` of tdesktop, the unpacked data can be larger.
const PACKED: usize = 2 << 20;
const UNPACKED: u64 = 16 << 20;
const FRAMES: usize = 600;
const SIDE: u32 = 1024;

#[repr(C)]
struct Raw {
    _own: [u8; 0],
}

unsafe extern "C" {
    fn lottie_animation_from_data(data: *const c_char, key: *const c_char, folder: *const c_char) -> *mut Raw;
    fn lottie_animation_destroy(animation: *mut Raw);
    fn lottie_animation_get_size(animation: *const Raw, width: *mut usize, height: *mut usize);
    fn lottie_animation_get_totalframe(animation: *const Raw) -> usize;
    fn lottie_animation_get_framerate(animation: *const Raw) -> f64;
    fn lottie_animation_render(animation: *mut Raw, frame: usize, pixels: *mut u32, width: usize, height: usize, line: usize);
}

pub struct Animation {
    raw: NonNull<Raw>,
    pub frames: usize,
    /// How many of them are in a second.
    pub rate: f64,
    size: (usize, usize),
}

// It is only moved between threads, nothing in it belongs to one of them.
unsafe impl Send for Animation {}

impl Drop for Animation {
    fn drop(&mut self) {
        unsafe { lottie_animation_destroy(self.raw.as_ptr()) }
    }
}

/// What lies in a packed file.
fn unpacked(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() > PACKED || !data.starts_with(&[0x1f, 0x8b]) {
        return None;
    }
    let mut result = Vec::new();
    flate2::read::GzDecoder::new(data).take(UNPACKED + 1).read_to_end(&mut result).ok()?;
    (result.len() as u64 <= UNPACKED).then_some(result)
}

/// The library trusts its data, too deep lists would take the whole stack.
fn sane(data: &[u8]) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0u32, false, false);
    for byte in data {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b'{' | b'[' if !quoted => depth += 1,
            b'}' | b']' if !quoted && depth == 0 => return false,
            b'}' | b']' if !quoted => depth -= 1,
            _ => {}
        }
        if depth > 128 {
            return false;
        }
    }
    let whole = data.first() == Some(&b'{') && depth == 0 && !quoted;
    whole && serde_json::from_slice::<serde::de::IgnoredAny>(data).is_ok()
}

impl Animation {
    /// A TGS file.
    pub fn open(data: &[u8]) -> Option<Self> {
        Self::read(unpacked(data)?)
    }

    fn read(data: Vec<u8>) -> Option<Self> {
        if !sane(&data) {
            return None;
        }
        let data = CString::new(data).ok()?;
        let raw = unsafe { lottie_animation_from_data(data.as_ptr(), c"".as_ptr(), c"".as_ptr()) };
        let mut result = Self { raw: NonNull::new(raw)?, frames: 0, rate: 0., size: (0, 0) };
        unsafe {
            lottie_animation_get_size(raw, &mut result.size.0, &mut result.size.1);
            result.frames = lottie_animation_get_totalframe(raw);
            result.rate = lottie_animation_get_framerate(raw);
        }
        let sizes = 1..=4096;
        let good = sizes.contains(&result.size.0)
            && sizes.contains(&result.size.1)
            && (1..=FRAMES).contains(&result.frames)
            && (1. ..=120.).contains(&result.rate);
        good.then_some(result)
    }

    /// The largest size with the same shape.
    pub fn fitted(&self, side: u32) -> (u32, u32) {
        let side = side.clamp(1, SIDE) as usize;
        let (width, height) = self.size;
        let most = width.max(height);
        ((width * side / most).max(1) as u32, (height * side / most).max(1) as u32)
    }

    /// Blue, green, red and the opacity that is not in the colors.
    pub fn draw(&mut self, frame: usize, side: u32) -> (u32, u32, Vec<u8>) {
        let (width, height) = self.fitted(side);
        let (wide, tall) = (width as usize, height as usize);
        let mut pixels = vec![0u32; wide * tall];
        let frame = frame.min(self.frames - 1);
        unsafe { lottie_animation_render(self.raw.as_ptr(), frame, pixels.as_mut_ptr(), wide, tall, wide * 4) };
        let mut result = Vec::with_capacity(pixels.len() * 4);
        for pixel in pixels {
            let [blue, green, red, alpha] = pixel.to_le_bytes();
            let whole = |part: u8| match alpha {
                0 => 0,
                255 => part,
                _ => ((u32::from(part) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255) as u8,
            };
            result.extend([whole(blue), whole(green), whole(red), alpha]);
        }
        (width, height, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const CIRCLE: &str = r#"{"v":"5.5","fr":60,"ip":0,"op":60,"w":512,"h":512,"layers":[{"ty":4,"ip":0,"op":60,"st":0,
        "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":1,"k":[{"t":0,"s":[100,256,0],"e":[400,256,0],
        "i":{"x":1,"y":1},"o":{"x":0,"y":0}},{"t":60}]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
        "shapes":[{"ty":"gr","it":[{"ty":"el","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]}},
        {"ty":"fl","c":{"a":0,"k":[1,0.5,0,1]},"o":{"a":0,"k":100}},{"ty":"tr","p":{"a":0,"k":[0,0]},
        "a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}]}"#;

    fn packed(text: &str) -> Vec<u8> {
        let mut file = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        file.write_all(text.as_bytes()).unwrap();
        file.finish().unwrap()
    }

    /// The middle of the circle.
    fn middle((width, _, pixels): &(u32, u32, Vec<u8>)) -> usize {
        let solid: Vec<_> = pixels.chunks_exact(4).enumerate().filter(|(_, own)| own[3] == 255).collect();
        assert!(solid.iter().all(|(_, own)| **own == [0, 127, 255, 255]), "{:?}", solid[0]);
        solid.iter().map(|(i, _)| i % *width as usize).sum::<usize>() / solid.len()
    }

    #[test]
    fn a_circle_moves() {
        let mut own = Animation::open(&packed(CIRCLE)).unwrap();
        assert_eq!((own.frames, own.rate, own.fitted(128)), (60, 60., (128, 128)));
        let (first, last) = (own.draw(0, 128), own.draw(59, 128));
        assert!(middle(&first).abs_diff(25) < 2 && middle(&last).abs_diff(99) < 2);
        assert_eq!(own.draw(9999, 128).2, last.2);
        // Soft edges keep their color.
        let soft = first.2.chunks_exact(4).find(|own| (60..200).contains(&own[3])).unwrap();
        assert!(soft[0] < 8 && soft[2] > 247, "{soft:?}");
    }

    #[test]
    fn many_threads_draw_at_once() {
        let file = packed(CIRCLE);
        let wanted = Animation::open(&file).unwrap().draw(30, 160).2;
        std::thread::scope(|scope| {
            for _ in 0..12 {
                scope.spawn(|| {
                    let mut own = Animation::open(&file).unwrap();
                    (0..60).for_each(|frame| drop(own.draw(frame, 160)));
                    assert!(own.draw(30, 160).2 == wanted);
                });
            }
        });
    }

    #[test]
    fn broken_files_are_not_opened() {
        let deep = format!("{{\"v\":{}{}}}", "[".repeat(100_000), "]".repeat(100_000));
        let huge = CIRCLE.replace("\"op\":60,\"w\"", "\"op\":600000,\"w\"");
        let wide = CIRCLE.replace("\"w\":512", "\"w\":512000");
        for text in ["", "{}", "[]", "{\"v\":1", "text", &CIRCLE[..300], &deep, &huge, &wide] {
            assert!(Animation::open(&packed(text)).is_none(), "{}", &text[..text.len().min(40)]);
        }
        assert!(Animation::open(CIRCLE.as_bytes()).is_none());
        assert!(Animation::open(&packed(CIRCLE)[..40]).is_none());
        assert!(Animation::open(&packed(&" ".repeat(20 << 20))).is_none());
    }

    /// Nothing falls when any part of a file is spoiled.
    #[test]
    fn spoiled_files_do_not_fall() {
        let mut seed = 7u64;
        let mut opened = 0;
        for _ in 0..4000 {
            let mut data = CIRCLE.as_bytes().to_vec();
            for _ in 0..3 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let at = (seed >> 33) as usize % data.len();
                data[at] = b"0123456789{}[]\",:.-ae "[(seed >> 20) as usize % 22];
            }
            if let Some(mut own) = Animation::read(data) {
                opened += 1;
                own.draw(0, 32);
                own.draw(own.frames - 1, 32);
            }
        }
        assert!(opened > 50);
    }
}

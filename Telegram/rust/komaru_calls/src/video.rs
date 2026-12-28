use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const MAX_PIXELS: usize = 1920 * 1080;
const FRAME_INTERVAL: Duration = Duration::from_millis(50);

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub struct Frame {
    width: u16,
    height: u16,
    rotation: u8,
    bytes: Vec<u8>,
}

impl Frame {
    pub fn valid(width: u16, height: u16, rotation: i32, len: usize) -> bool {
        let (w, h) = (width as usize, height as usize);
        (0..=3).contains(&rotation)
            && w > 0
            && h > 0
            && w * h <= MAX_PIXELS
            && len == w * h + 2 * w.div_ceil(2) * h.div_ceil(2)
    }

    pub fn convert(self) -> Picture {
        let w = self.width as usize;
        let h = self.height as usize;
        let stride = w.div_ceil(2);
        let plane = w * h;
        let chroma = stride * h.div_ceil(2);
        let (width, height) = if matches!(self.rotation, 1 | 3) {
            (h, w)
        } else {
            (w, h)
        };
        let mut pixels = vec![255; plane * 4];
        let clamp = |x: i32| ((x + 128) >> 8).clamp(0, 255) as u8;
        for y in 0..h {
            for x in 0..w {
                let c = plane + (y / 2) * stride + x / 2;
                let l = 298 * (self.bytes[y * w + x] as i32 - 16);
                let u = self.bytes[c] as i32 - 128;
                let v = self.bytes[c + chroma] as i32 - 128;
                let out = 4 * match self.rotation {
                    1 => x * h + (h - 1 - y),
                    2 => plane - 1 - (y * w + x),
                    3 => (w - 1 - x) * h + y,
                    _ => y * w + x,
                };
                pixels[out] = clamp(l + 516 * u);
                pixels[out + 1] = clamp(l - 100 * u - 208 * v);
                pixels[out + 2] = clamp(l + 409 * v);
            }
        }
        Picture {
            width: width as u32,
            height: height as u32,
            pixels,
        }
    }
}

pub struct Sender {
    slot: Arc<Mutex<Option<Frame>>>,
    wake: mpsc::SyncSender<()>,
    last: Option<Instant>,
}

pub struct Receiver {
    slot: Arc<Mutex<Option<Frame>>>,
    ready: mpsc::Receiver<()>,
}

pub fn channel() -> (Sender, Receiver) {
    let slot = Arc::new(Mutex::new(None));
    let (wake, ready) = mpsc::sync_channel(1);
    (
        Sender {
            slot: Arc::clone(&slot),
            wake,
            last: None,
        },
        Receiver { slot, ready },
    )
}

impl Sender {
    pub fn submit(
        &mut self,
        width: u16,
        height: u16,
        rotation: i32,
        data: &[u8],
        now: Instant,
    ) -> bool {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < FRAME_INTERVAL)
            || !Frame::valid(width, height, rotation, data.len())
        {
            return false;
        }
        let Ok(mut slot) = self.slot.try_lock() else {
            return false;
        };
        let mut bytes = slot.take().map(|f| f.bytes).unwrap_or_default();
        bytes.clear();
        bytes.extend_from_slice(data);
        *slot = Some(Frame {
            width,
            height,
            rotation: rotation as u8,
            bytes,
        });
        if let Err(mpsc::TrySendError::Disconnected(_)) = self.wake.try_send(()) {
            *slot = None;
            return false;
        }
        self.last = Some(now);
        true
    }
}

impl Receiver {
    pub fn recv(&self) -> Option<Frame> {
        loop {
            self.ready.recv().ok()?;
            if let Some(frame) = self.slot.lock().ok()?.take() {
                return Some(frame);
            }
        }
    }

    pub fn try_recv(&self) -> Option<Frame> {
        self.ready.try_recv().ok()?;
        self.slot.lock().ok()?.take()
    }
}

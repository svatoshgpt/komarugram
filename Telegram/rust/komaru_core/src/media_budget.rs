//! Hard memory & concurrency budget for FFmpeg hardware video decoders.
//!
//! Each D3D11VA / DXVA2 hardware decoder allocates its own AVHWFramesContext
//! surface pool (~40-150 MiB of RAM/VRAM + staging textures). Without a strict
//! cap, chats with dozens of GIFs/videos can easily balloon to 4-8+ GiB RAM.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Maximum number of concurrent hardware-accelerated video decoders.
pub const MAX_HW_DECODERS: usize = 3;

/// Hard cap on estimated memory used by all active hardware decoders (256 MiB).
pub const MAX_HW_RAM_BYTES: u64 = 256 * 1024 * 1024;

/// Minimum frame pixel area eligible for GPU decoding (480x360).
/// Smaller GIFs, stickers, and video avatars are cheaper on CPU (~2 MiB vs ~80 MiB).
pub const MIN_HW_PIXELS: u64 = 480 * 360;

/// Minimum per-decoder memory estimate (D3D11VA device + surface pool overhead).
const MIN_DECODER_BYTES: u64 = 32 * 1024 * 1024;

/// Estimated number of surfaces in an FFmpeg HW decoder pool (DPB + reorder + staging).
const POOL_SURFACES: u64 = 24;

#[derive(Default)]
struct BudgetState {
    active: HashMap<usize, u64>,
    used_bytes: u64,
}

fn state() -> &'static Mutex<BudgetState> {
    static STATE: OnceLock<Mutex<BudgetState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(BudgetState::default()))
}

/// Estimates RAM/VRAM footprint for a hardware decoder of `width x height`.
pub fn estimate_bytes(width: u32, height: u32) -> u64 {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    // NV12 = 1.5 bytes/pixel, times pool surface count, plus driver overhead.
    let raw = pixels
        .saturating_mul(3)
        .saturating_div(2)
        .saturating_mul(POOL_SURFACES);
    raw.max(MIN_DECODER_BYTES)
}

/// Requests a hardware decode slot for `key` (typically `AVCodecContext*`).
/// Returns `true` if within both concurrency and memory caps, `false` to fall back to CPU.
pub fn acquire(key: usize, width: u32, height: u32) -> bool {
    if key == 0 {
        return false;
    }
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels < MIN_HW_PIXELS {
        return false;
    }
    let needed = estimate_bytes(width, height);
    let Ok(mut guard) = state().lock() else {
        return false;
    };

    if let Some(&prev) = guard.active.get(&key) {
        let next_used = guard.used_bytes.saturating_sub(prev).saturating_add(needed);
        if next_used > MAX_HW_RAM_BYTES {
            return false;
        }
        guard.used_bytes = next_used;
        guard.active.insert(key, needed);
        return true;
    }

    if guard.active.len() >= MAX_HW_DECODERS {
        return false;
    }
    let next_used = guard.used_bytes.saturating_add(needed);
    if next_used > MAX_HW_RAM_BYTES {
        return false;
    }

    guard.active.insert(key, needed);
    guard.used_bytes = next_used;
    true
}

/// Releases the hardware decode slot associated with `key`.
pub fn release(key: usize) {
    if key == 0 {
        return;
    }
    if let Ok(mut guard) = state().lock() {
        if let Some(bytes) = guard.active.remove(&key) {
            guard.used_bytes = guard.used_bytes.saturating_sub(bytes);
        }
    }
}

pub fn used_bytes() -> u64 {
    state().lock().map(|g| g.used_bytes).unwrap_or(0)
}

pub fn active_count() -> u32 {
    state().lock().map(|g| g.active.len() as u32).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_small_clips_and_caps_concurrency() {
        // Use distinct high keys so parallel tests don't collide.
        let base = 0x1000_0000usize;
        assert!(!acquire(base + 1, 320, 240));
        assert!(acquire(base + 2, 1280, 720));
        assert!(acquire(base + 3, 1280, 720));
        assert!(acquire(base + 4, 1280, 720));
        // 4th concurrent decoder must be rejected.
        assert!(!acquire(base + 5, 1280, 720));
        release(base + 2);
        assert!(acquire(base + 5, 1280, 720));
        release(base + 3);
        release(base + 4);
        release(base + 5);
        assert_eq!(active_count(), 0);
        assert_eq!(used_bytes(), 0);
    }
}

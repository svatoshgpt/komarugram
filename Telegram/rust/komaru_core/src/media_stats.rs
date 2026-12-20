use crate::media_budget;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, UNIX_EPOCH};

pub static VIDEO_DECODERS: AtomicU64 = AtomicU64::new(0);
pub static GPU_DECODERS: AtomicU64 = AtomicU64::new(0);
pub static GPU_DEVICES: AtomicU64 = AtomicU64::new(0);
pub static GPU_FRAMES: AtomicU64 = AtomicU64::new(0);
pub static OBSERVED_POOLS: AtomicU64 = AtomicU64::new(0);
pub static FIXED_POOL_SLOTS: AtomicU64 = AtomicU64::new(0);

fn sample(out: &mut impl Write) -> io::Result<()> {
    let unix_ms = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis();
    writeln!(
        out,
        "{unix_ms},{},{},{},{},{},{},{}",
        VIDEO_DECODERS.load(Relaxed),
        GPU_DECODERS.load(Relaxed),
        GPU_DEVICES.load(Relaxed),
        GPU_FRAMES.load(Relaxed),
        OBSERVED_POOLS.load(Relaxed),
        FIXED_POOL_SLOTS.load(Relaxed),
        media_budget::used_bytes(),
    )
}

pub fn start_capture() -> io::Result<()> {
    let Some(path) = std::env::var_os("KOMARU_MEDIA_STATS") else {
        return Ok(());
    };
    let mut out = OpenOptions::new().write(true).create_new(true).open(path)?;
    writeln!(
        out,
        "unix_ms,video_decoders,gpu_decoders,gpu_device_leases,gpu_frames_in_app,decoder_pools,fixed_pool_slots,estimated_gpu_bytes"
    )?;
    sample(&mut out)?;
    std::thread::Builder::new()
        .name("media-stats".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            while sample(&mut out).is_ok() {
                std::thread::sleep(Duration::from_secs(1));
            }
        })?;
    Ok(())
}

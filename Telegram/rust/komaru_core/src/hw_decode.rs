use crate::{media_budget, media_stats};
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::ptr::{self, NonNull};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, OnceLock, Weak};

#[repr(C)]
pub struct DeviceCallbacks {
    pub create: unsafe extern "C" fn(c_int) -> *mut c_void,
    pub retain: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    pub release: unsafe extern "C" fn(*mut *mut c_void),
}

struct Device {
    buffer: NonNull<c_void>,
    release: unsafe extern "C" fn(*mut *mut c_void),
}

// FFmpeg buffer references support concurrent ref and unref calls.
unsafe impl Send for Device {}
unsafe impl Sync for Device {}

impl Drop for Device {
    fn drop(&mut self) {
        let mut buffer = self.buffer.as_ptr();
        unsafe { (self.release)(&mut buffer) };
        media_stats::GPU_DEVICES.fetch_sub(1, Relaxed);
    }
}

unsafe fn shared_device(backend: c_int, callbacks: &DeviceCallbacks) -> Option<Arc<Device>> {
    static DEVICES: OnceLock<Mutex<HashMap<c_int, Weak<Device>>>> = OnceLock::new();
    let mut devices = DEVICES.get_or_init(|| Mutex::new(HashMap::new())).lock().ok()?;
    if let Some(device) = devices.get(&backend).and_then(Weak::upgrade) {
        return Some(device);
    }
    let buffer = NonNull::new((callbacks.create)(backend))?;
    media_stats::GPU_DEVICES.fetch_add(1, Relaxed);
    let device = Arc::new(Device {
        buffer,
        release: callbacks.release,
    });
    devices.insert(backend, Arc::downgrade(&device));
    Some(device)
}

#[derive(Default)]
pub struct HardwareDecoder {
    device: Option<Arc<Device>>,
    pool_slots: Option<u32>,
}

impl HardwareDecoder {
    pub unsafe fn device(
        &mut self,
        backend: c_int,
        width: u32,
        height: u32,
        callbacks: &DeviceCallbacks,
    ) -> *mut c_void {
        if !media_budget::acquire(self as *mut Self as usize, width, height) {
            return ptr::null_mut();
        }
        let Some(device) = shared_device(backend, callbacks) else {
            return ptr::null_mut();
        };
        let reference = (callbacks.retain)(device.buffer.as_ptr());
        if !reference.is_null() {
            if self.device.is_none() {
                media_stats::GPU_DECODERS.fetch_add(1, Relaxed);
            }
            self.clear_pool();
            self.device = Some(device);
        }
        reference
    }

    pub fn note_pool(&mut self, slots: u32) {
        if self.pool_slots == Some(slots) {
            return;
        }
        self.clear_pool();
        self.pool_slots = Some(slots);
        media_stats::OBSERVED_POOLS.fetch_add(1, Relaxed);
        media_stats::FIXED_POOL_SLOTS.fetch_add(u64::from(slots), Relaxed);
    }

    fn clear_pool(&mut self) {
        if let Some(slots) = self.pool_slots.take() {
            media_stats::OBSERVED_POOLS.fetch_sub(1, Relaxed);
            media_stats::FIXED_POOL_SLOTS.fetch_sub(u64::from(slots), Relaxed);
        }
    }

    pub fn reset(&mut self) {
        self.clear_pool();
        if let Some(device) = self.device.take() {
            drop(device);
            media_stats::GPU_DECODERS.fetch_sub(1, Relaxed);
        }
        media_budget::release(self as *mut Self as usize);
    }
}

impl Drop for HardwareDecoder {
    fn drop(&mut self) {
        self.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn shares_device_until_last_owner_closes() {
        static CREATES: AtomicUsize = AtomicUsize::new(0);
        static RELEASES: AtomicUsize = AtomicUsize::new(0);

        unsafe extern "C" fn create(_: c_int) -> *mut c_void {
            CREATES.fetch_add(1, Ordering::Relaxed);
            Box::into_raw(Box::new(0_u8)).cast()
        }

        unsafe extern "C" fn retain(_: *const c_void) -> *mut c_void {
            ptr::null_mut()
        }

        unsafe extern "C" fn release(buffer: *mut *mut c_void) {
            drop(Box::from_raw((*buffer).cast::<u8>()));
            RELEASES.fetch_add(1, Ordering::Relaxed);
        }

        let callbacks = DeviceCallbacks { create, retain, release };
        let first = unsafe { shared_device(-1, &callbacks) }.unwrap();
        let second = unsafe { shared_device(-1, &callbacks) }.unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(CREATES.load(Ordering::Relaxed), 1);
        drop(first);
        assert_eq!(RELEASES.load(Ordering::Relaxed), 0);
        drop(second);
        assert_eq!(RELEASES.load(Ordering::Relaxed), 1);
        drop(unsafe { shared_device(-1, &callbacks) }.unwrap());
        assert_eq!(CREATES.load(Ordering::Relaxed), 2);
        assert_eq!(RELEASES.load(Ordering::Relaxed), 2);
    }
}

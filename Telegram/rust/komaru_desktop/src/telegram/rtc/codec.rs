use std::mem::ManuallyDrop;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::{Error, GUID, Result};

pub(super) struct Runtime;
impl Runtime {
    pub fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                CoUninitialize();
                return Err(e);
            }
        }
        Ok(Self)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn size(w: u32, h: u32) -> u64 {
    (u64::from(w) << 32) | u64::from(h)
}
pub fn format(kind: &GUID, w: u32, h: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, kind)?;
        if w > 0 {
            t.SetUINT64(&MF_MT_FRAME_SIZE, size(w, h))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, size(15, 1))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, size(1, 1))?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        }
        Ok(t)
    }
}

pub fn bytes(sample: &IMFSample) -> Result<Vec<u8>> {
    unsafe {
        let buf = sample.ConvertToContiguousBuffer()?;
        let mut data = std::ptr::null_mut();
        let mut len = 0;
        buf.Lock(&mut data, None, Some(&mut len))?;
        let out = if len == 0 || len > 8_388_608 || data.is_null() {
            vec![]
        } else {
            std::slice::from_raw_parts(data, len as usize).to_vec()
        };
        buf.Unlock()?;
        Ok(out)
    }
}
fn sample(capacity: u32, input: &[u8]) -> Result<IMFSample> {
    unsafe {
        if capacity > 8_388_608 || input.len() > capacity as usize {
            return Err(Error::from_hresult(MF_E_INVALIDMEDIATYPE));
        }
        let s = MFCreateSample()?;
        let buf = MFCreateMemoryBuffer(capacity)?;
        if !input.is_empty() {
            let mut data = std::ptr::null_mut();
            buf.Lock(&mut data, None, None)?;
            std::ptr::copy_nonoverlapping(input.as_ptr(), data, input.len());
            buf.Unlock()?;
            buf.SetCurrentLength(input.len() as u32)?;
        }
        s.AddBuffer(&buf)?;
        Ok(s)
    }
}

pub struct Codec {
    transform: IMFTransform,
    pub width: u32,
    pub height: u32,
    stride: usize,
    encode: bool,
    clock: i64,
}
impl Codec {
    pub fn new(encode: bool, w: u32, h: u32) -> Result<Self> {
        unsafe {
            let cls = if encode {
                CMSH264EncoderMFT
            } else {
                CMSH264DecoderMFT
            };
            let transform: IMFTransform = CoCreateInstance(&cls, None, CLSCTX_INPROC_SERVER)?;
            let h264 = format(&MFVideoFormat_H264, w, h)?;
            if let Ok(attrs) = transform.GetAttributes() {
                let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            if encode {
                h264.SetUINT32(&MF_MT_AVG_BITRATE, 700000)?;
                h264.SetUINT32(&MF_MT_MPEG2_PROFILE, 66)?;
                transform.SetOutputType(0, &h264, 0)?;
                transform.SetInputType(0, &format(&MFVideoFormat_NV12, w, h)?, 0)?;
            } else {
                transform.SetInputType(0, &h264, 0)?;
            }
            let mut codec = Self {
                transform,
                width: w,
                height: h,
                stride: w as usize,
                encode,
                clock: 0,
            };
            if !encode {
                codec.configure()?;
            }
            codec
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            codec
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(codec)
        }
    }

    fn configure(&mut self) -> Result<()> {
        unsafe {
            for i in 0..32 {
                let t = self.transform.GetOutputAvailableType(0, i)?;
                if t.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                let dim = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let (w, h) = ((dim >> 32) as u32, dim as u32);
                let stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(w);
                if w == 0
                    || h == 0
                    || w > 1920
                    || h > 1088
                    || w % 2 != 0
                    || h % 2 != 0
                    || stride < w
                    || stride > 4096
                {
                    break;
                }
                self.transform.SetOutputType(0, &t, 0)?;
                self.width = w;
                self.height = h;
                self.stride = stride as usize;
                return Ok(());
            }
            Err(Error::from_hresult(MF_E_INVALIDMEDIATYPE))
        }
    }

    pub fn process(&mut self, input: &[u8]) -> Result<Option<Vec<u8>>> {
        unsafe {
            let s = sample(input.len() as u32, input)?;
            s.SetSampleTime(self.clock)?;
            s.SetSampleDuration(666667)?;
            self.clock += 666667;
            self.transform.ProcessInput(0, &s, 0)?;
            let mut result = None;
            for _ in 0..8 {
                let info = self.transform.GetOutputStreamInfo(0)?;
                let supplied = if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0 {
                    None
                } else {
                    Some(sample(info.cbSize.max(1), &[])?)
                };
                let mut output = MFT_OUTPUT_DATA_BUFFER {
                    pSample: ManuallyDrop::new(supplied),
                    ..Default::default()
                };
                let status =
                    self.transform
                        .ProcessOutput(0, std::slice::from_mut(&mut output), &mut 0);
                drop(ManuallyDrop::take(&mut output.pEvents));
                let produced = ManuallyDrop::take(&mut output.pSample);
                match status {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) if !self.encode && e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.configure()?;
                        continue;
                    }
                    Err(e) => return Err(e),
                    Ok(()) => {
                        if let Some(out) = produced {
                            let raw = bytes(&out)?;
                            if self.encode {
                                return Ok(Some(raw));
                            }
                            result = self.i420(&raw);
                        }
                    }
                }
            }
            Ok(result)
        }
    }
    fn i420(&self, raw: &[u8]) -> Option<Vec<u8>> {
        let (w, h) = (self.width as usize, self.height as usize);
        let stride = self.stride;
        if raw.len() < stride * h * 3 / 2 {
            return None;
        }
        let mut dst = Vec::with_capacity(w * h * 3 / 2);
        for row in raw[..stride * h].chunks_exact(stride) {
            dst.extend_from_slice(&row[..w]);
        }
        for channel in 0..2 {
            for row in raw[stride * h..].chunks_exact(stride).take(h / 2) {
                dst.extend(row[channel..w].iter().step_by(2).copied());
            }
        }
        Some(dst)
    }
}

#[test]
fn windows_codec_loopback() {
    let _runtime = Runtime::start().unwrap();
    let mut enc = Codec::new(true, 640, 480).unwrap();
    let mut dec = Codec::new(false, 640, 480).unwrap();
    let mut input = vec![128; 640 * 480 * 3 / 2];
    input[..640 * 480].fill(180);
    for _ in 0..40 {
        if let Some(encoded) = enc.process(&input).unwrap() {
            assert!(encoded.starts_with(&[0, 0, 0, 1]) || encoded.starts_with(&[0, 0, 1]));
            if let Some(decoded) = dec.process(&encoded).unwrap() {
                assert_eq!(decoded.len(), input.len());
                assert!(decoded[5000].abs_diff(180) < 10);
                return;
            }
        }
    }
    panic!("no decoded frame");
}

pub fn decoder(mut frames: komaru_calls::video::Sender) -> async_channel::Sender<(Vec<u8>, i32)> {
    let (tx, rx) = async_channel::bounded::<(Vec<u8>, i32)>(3);
    std::thread::spawn(move || {
        let Ok(_runtime) = Runtime::start() else {
            return;
        };
        let Ok(mut codec) = Codec::new(false, 640, 480) else {
            return;
        };
        while let Ok((data, rotation)) = rx.recv_blocking() {
            match codec.process(&data) {
                Ok(Some(raw)) => {
                    frames.submit(
                        codec.width as u16,
                        codec.height as u16,
                        rotation,
                        &raw,
                        std::time::Instant::now(),
                    );
                }
                Ok(None) => {}
                Err(_) => {
                    let Ok(new) = Codec::new(false, 640, 480) else {
                        break;
                    };
                    codec = new;
                }
            }
        }
    });
    tx
}

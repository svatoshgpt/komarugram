use crate::peer::Result;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use opus_rs::{Application, OpusDecoder, OpusEncoder};
use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const ERROR: &str = "Не удалось открыть аудиоустройство Windows";
const FRAME: usize = 960;
type Samples = Arc<Mutex<VecDeque<f32>>>;

pub struct Audio {
    _mic: cpal::Stream,
    _out: cpal::Stream,
    capture: Samples,
    playback: Samples,
    encoder: VoiceEncoder,
    decoder: VoiceDecoder,
    failed: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
}

/// Names of the chosen devices, empty for the default ones.
static CHOSEN: Mutex<[String; 2]> = Mutex::new([String::new(), String::new()]);

pub fn choose_devices(input: &str, output: &str) {
    if let Ok(mut chosen) = CHOSEN.lock() {
        *chosen = [input.to_owned(), output.to_owned()];
    }
}

fn devices(host: &cpal::Host, input: bool) -> Vec<cpal::Device> {
    if input {
        host.input_devices().map(Iterator::collect).unwrap_or_default()
    } else {
        host.output_devices().map(Iterator::collect).unwrap_or_default()
    }
}

/// Only reads the names, nothing is opened.
pub fn device_names(input: bool) -> Vec<String> {
    devices(&cpal::default_host(), input).iter().filter_map(|device| device.name().ok()).collect()
}

/// The chosen device or the default one, when it is not connected.
fn device(host: &cpal::Host, input: bool) -> Option<cpal::Device> {
    let name = CHOSEN.lock().ok()?[usize::from(!input)].clone();
    let chosen = (!name.is_empty()).then(|| {
        devices(host, input).into_iter().find(|device| device.name().is_ok_and(|own| own == name))
    });
    chosen.flatten().or_else(|| {
        if input { host.default_input_device() } else { host.default_output_device() }
    })
}

fn queue() -> Samples {
    Arc::new(Mutex::new(VecDeque::with_capacity(FRAME * 8)))
}

impl Audio {
    pub fn open(initially_muted: bool) -> Result<Self> {
        let host = cpal::default_host();
        let mic = device(&host, true).ok_or(ERROR)?;
        let out = device(&host, false).ok_or(ERROR)?;
        let config = |device: &cpal::Device, input: bool| -> Result<cpal::StreamConfig> {
            let formats: Vec<_> = if input {
                device
                    .supported_input_configs()
                    .map_err(|_| ERROR)?
                    .collect()
            } else {
                device
                    .supported_output_configs()
                    .map_err(|_| ERROR)?
                    .collect()
            };
            formats
                .into_iter()
                .filter(|f| f.sample_format() == cpal::SampleFormat::F32)
                .find_map(|f| f.try_with_sample_rate(cpal::SampleRate(48000)))
                .map(|f| f.config())
                .ok_or(ERROR)
        };
        let input = config(&mic, true)?;
        let output = config(&out, false)?;
        let capture = queue();
        let playback = queue();
        let failed = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(initially_muted));
        let error = || {
            let flag = failed.clone();
            move |_| flag.store(true, Ordering::Relaxed)
        };
        let q = capture.clone();
        let off = muted.clone();
        let n = input.channels as usize;
        let mic = mic
            .build_input_stream(
                &input,
                move |pcm: &[f32], _| {
                    if let Ok(mut q) = q.try_lock()
                        && !off.load(Ordering::Acquire)
                    {
                        for sample in pcm.chunks_exact(n) {
                            if q.len() >= FRAME * 4 {
                                q.pop_front();
                            }
                            q.push_back(sample.iter().sum::<f32>() / n as f32);
                        }
                    }
                },
                error(),
                None,
            )
            .map_err(|_| ERROR)?;
        let q = playback.clone();
        let n = output.channels as usize;
        let out = out
            .build_output_stream(
                &output,
                move |pcm: &mut [f32], _| {
                    pcm.fill(0.);
                    if let Ok(mut q) = q.try_lock() {
                        for sample in pcm.chunks_exact_mut(n) {
                            sample.fill(q.pop_front().unwrap_or_default());
                        }
                    }
                },
                error(),
                None,
            )
            .map_err(|_| ERROR)?;
        let encoder = VoiceEncoder::new()?;
        let decoder = VoiceDecoder::new()?;
        out.play().map_err(|_| ERROR)?;
        mic.play().map_err(|_| ERROR)?;
        Ok(Self {
            _mic: mic,
            _out: out,
            capture,
            playback,
            encoder,
            decoder,
            failed,
            muted,
        })
    }
    pub fn mute(&mut self, muted: bool) -> Result<()> {
        if self.muted.swap(muted, Ordering::AcqRel) == muted {
            return Ok(());
        }
        if muted {
            self.encoder = VoiceEncoder::new()?;
        }
        self.capture.lock().map_err(|_| ERROR)?.clear();
        Ok(())
    }
    pub fn packet(&mut self) -> Result<Option<Vec<u8>>> {
        if self.failed.load(Ordering::Relaxed) {
            return Err(ERROR);
        }
        let mut q = self.capture.lock().map_err(|_| ERROR)?;
        if q.len() < FRAME || self.muted.load(Ordering::Acquire) {
            return Ok(None);
        }
        let pcm = q.drain(..FRAME).collect::<Vec<_>>();
        drop(q);
        self.encoder.encode(&pcm).map(Some)
    }
    pub fn play(&mut self, seq: u64, packet: &[u8]) -> Result<()> {
        let pcm = self.decoder.decode(seq, packet);
        if pcm.is_empty() {
            return Ok(());
        }
        let count = pcm.len();
        let mut q = self.playback.lock().map_err(|_| ERROR)?;
        while q.len() + count > FRAME * 8 {
            q.pop_front();
        }
        q.extend(&pcm[..count]);
        Ok(())
    }
}

/// Only the microphone, for voice messages. Everything is kept until it is taken.
pub struct Recorder {
    _mic: cpal::Stream,
    capture: Samples,
    failed: Arc<AtomicBool>,
}

impl Recorder {
    pub fn open() -> Result<Self> {
        // Ten seconds, more means that nobody takes it.
        const MOST: usize = 480_000;
        let mic = device(&cpal::default_host(), true).ok_or(ERROR)?;
        let config: cpal::StreamConfig = mic
            .supported_input_configs()
            .map_err(|_| ERROR)?
            .filter(|f| f.sample_format() == cpal::SampleFormat::F32)
            .find_map(|f| f.try_with_sample_rate(cpal::SampleRate(48000)))
            .map(|f| f.config())
            .ok_or(ERROR)?;
        let capture = queue();
        let failed = Arc::new(AtomicBool::new(false));
        let (q, flag) = (capture.clone(), failed.clone());
        let n = usize::from(config.channels.max(1));
        let mic = mic
            .build_input_stream(
                &config,
                move |pcm: &[f32], _| {
                    if let Ok(mut q) = q.lock()
                        && q.len() < MOST
                    {
                        q.extend(pcm.chunks_exact(n).map(|sample| sample.iter().sum::<f32>() / n as f32));
                    }
                },
                move |_| flag.store(true, Ordering::Relaxed),
                None,
            )
            .map_err(|_| ERROR)?;
        mic.play().map_err(|_| ERROR)?;
        Ok(Self { _mic: mic, capture, failed })
    }

    /// Mono, 48000 samples in a second.
    pub fn take(&self) -> Result<Vec<f32>> {
        if self.failed.load(Ordering::Relaxed) {
            return Err(ERROR);
        }
        Ok(self.capture.lock().map_err(|_| ERROR)?.drain(..).collect())
    }
}

/// Packets of a voice message, 20 milliseconds each.
pub struct NoteEncoder(OpusEncoder);

impl NoteEncoder {
    pub const FRAME: usize = FRAME;

    pub fn new() -> Result<Self> {
        let mut encoder = OpusEncoder::new(48000, 1, Application::Audio)?;
        // `bit_rate` of `media_audio_capture.cpp`.
        encoder.bitrate_bps = 256_000;
        Ok(Self(encoder))
    }

    pub fn lookahead(&self) -> usize {
        self.0.lookahead()
    }

    pub fn encode(&mut self, pcm: &[f32]) -> Result<Vec<u8>> {
        if pcm.len() != FRAME {
            return Err(ERROR);
        }
        let mut packet = vec![0; 1275];
        let size = self.0.encode(pcm, FRAME, &mut packet)?;
        packet.truncate(size);
        Ok(packet)
    }
}

pub struct VoiceDecoder {
    decoder: OpusDecoder,
    previous: Option<u64>,
    pcm: Box<[f32; 5760]>,
}
impl VoiceDecoder {
    pub fn new() -> Result<Self> {
        Ok(Self {
            decoder: OpusDecoder::new(48000, 1)?,
            previous: None,
            pcm: Box::new([0.; 5760]),
        })
    }
    pub fn decode(&mut self, seq: u64, packet: &[u8]) -> &[f32] {
        if self.previous.is_some_and(|n| n >= seq) || packet.is_empty() || packet.len() > 1275 {
            return &[];
        }
        let Ok(count) = self.decoder.decode(packet, 5760, &mut self.pcm[..]) else {
            return &[];
        };
        self.previous = Some(seq);
        &self.pcm[..count]
    }
}

pub struct VoiceEncoder(OpusEncoder);
impl VoiceEncoder {
    pub fn new() -> Result<Self> {
        Ok(Self(OpusEncoder::new(48000, 1, Application::Voip)?))
    }
    pub fn encode(&mut self, pcm: &[f32]) -> Result<Vec<u8>> {
        if pcm.len() != FRAME {
            return Err(ERROR);
        }
        let mut packet = vec![0; 1275];
        let size = self.0.encode(pcm, FRAME, &mut packet)?;
        packet.truncate(size);
        Ok(packet)
    }
}

#[test]
fn opus_roundtrip() {
    let mut enc = OpusEncoder::new(48000, 1, Application::Voip).unwrap();
    let mut dec = OpusDecoder::new(48000, 1).unwrap();
    let pcm = (0..FRAME)
        .map(|i| (i as f32 * 0.05).sin() * 0.25)
        .collect::<Vec<_>>();
    let mut packet = [0; 1275];
    let mut output = [0.; 5760];
    let n = enc.encode(&pcm, FRAME, &mut packet).unwrap();
    assert_eq!(dec.decode(&packet[..n], 5760, &mut output).unwrap(), FRAME);
    assert!(output.iter().any(|v| v.abs() > 0.01));
}

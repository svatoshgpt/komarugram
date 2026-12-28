//! Records voice messages, by `media_audio_capture.cpp`.

mod file;

use file::{Levels, Ogg};
use komaru_calls::audio::{NoteEncoder, Recorder};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

pub use file::pack;

pub const RATE: u64 = 48_000;
/// `kAudioVoiceMaxLength`.
pub const LONGEST: u64 = 100 * 60 * RATE;
const SKIP: u64 = 200 * RATE / 1000;
const FADE: u64 = 300 * RATE / 1000;

pub struct Note {
    pub path: PathBuf,
    /// In seconds.
    pub duration: i64,
    pub waveform: Vec<u8>,
}

impl Drop for Note {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

impl Note {
    /// The file is needed until it is sent.
    pub fn keep(mut self) -> (PathBuf, i64, Vec<u8>) {
        (std::mem::take(&mut self.path), self.duration, std::mem::take(&mut self.waveform))
    }
}

/// What was recorded. It can be heard, cut, sent or recorded further.
pub struct Sound {
    encoder: NoteEncoder,
    packets: Vec<Vec<u8>>,
    levels: Levels,
    /// The last samples wait, because the end becomes silent slowly.
    waiting: Vec<f32>,
    taken: u64,
    /// The loudest one and how many samples it was looked for in.
    peak: (f32, u64),
}

const FRAME: u64 = NoteEncoder::FRAME as u64;

impl Sound {
    fn new() -> Result<Self, String> {
        Ok(Self {
            encoder: NoteEncoder::new()?,
            packets: Vec::new(),
            levels: Levels::new(RATE as u32),
            waiting: Vec::new(),
            taken: 0,
            peak: (0., 0),
        })
    }

    pub fn samples(&self) -> u64 {
        self.taken
    }

    /// 100 values 0..=31, nothing for a very short one.
    pub fn waveform(&self) -> Vec<u8> {
        self.levels.waveform()
    }

    fn add(&mut self, samples: &[f32]) -> Result<Option<f32>, String> {
        let fresh = self.waiting.len();
        self.waiting.extend(samples.iter().map(|&x| {
            let at = self.taken;
            self.taken += 1;
            let x = if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
            if at < SKIP {
                0.
            } else {
                x * ((at - SKIP) as f32 / FADE as f32).min(1.)
            }
        }));
        for x in &self.waiting[fresh..] {
            self.peak = (self.peak.0.max(x.abs()), self.peak.1 + 1);
        }
        // `kCaptureUpdateDelta`.
        let level = (self.peak.1 > RATE / 10).then(|| std::mem::take(&mut self.peak).0);
        self.write(self.waiting.len().saturating_sub(FADE as usize) / NoteEncoder::FRAME)?;
        Ok(level)
    }

    fn write(&mut self, frames: usize) -> Result<(), String> {
        let count = frames * NoteEncoder::FRAME;
        for frame in self.waiting[..count].chunks_exact(NoteEncoder::FRAME) {
            let pcm: Vec<i16> = frame.iter().map(|x| (x * 32767.) as i16).collect();
            self.levels.add(&pcm);
            self.packets.push(self.encoder.encode(frame)?);
        }
        self.waiting.drain(..count);
        Ok(())
    }

    /// Writes what is left. A paused one goes on later, so it does not become silent.
    fn settle(&mut self, end: bool) -> Result<(), String> {
        if end {
            let count = self.waiting.len().min(FADE as usize);
            for (i, x) in self.waiting.iter_mut().rev().take(count).enumerate() {
                *x *= i as f32 / FADE as f32;
            }
        }
        // The encoder gives the end later.
        let more = self.waiting.len() + if end { self.encoder.lookahead() } else { 0 };
        let frames = more.div_ceil(NoteEncoder::FRAME);
        self.waiting.resize(frames * NoteEncoder::FRAME, 0.);
        self.write(frames)?;
        if !end {
            self.taken = self.packets.len() as u64 * FRAME;
        }
        Ok(())
    }

    /// Nothing when there is less than a second in the part.
    fn put<W: Write>(&self, out: W, part: Range<u64>) -> std::io::Result<Option<(W, i64)>> {
        let skip = self.encoder.lookahead() as u64;
        let first = part.start / FRAME;
        let start = first * FRAME;
        let end = part.end.min(self.taken).min((self.packets.len() as u64 * FRAME).saturating_sub(skip));
        let Some(total) = end.checked_sub(start).filter(|total| total + skip >= RATE) else { return Ok(None) };
        let last = (end + skip).div_ceil(FRAME).min(self.packets.len() as u64);
        let mut ogg = Ogg::new(out, std::process::id(), skip as u16)?;
        for packet in &self.packets[first as usize..last as usize] {
            ogg.packet(packet, FRAME as u32)?;
        }
        Ok(Some((ogg.finish(total)?, ((total + skip) / RATE) as i64)))
    }

    /// Leaves only a part of it.
    pub fn cut(&mut self, part: Range<u64>) {
        let count = self.packets.len();
        let last = (part.end.div_ceil(FRAME) as usize).min(count);
        let first = ((part.start / FRAME) as usize).min(last);
        self.packets.truncate(last);
        self.packets.drain(..first);
        self.levels.cut(first * NoteEncoder::FRAME..last * NoteEncoder::FRAME);
        self.taken = self.packets.len() as u64 * FRAME;
    }

    pub fn save(&self, path: PathBuf, part: Range<u64>) -> std::io::Result<Option<Note>> {
        // It is removed when something goes wrong.
        let mut note = Note { path, duration: 0, waveform: self.waveform() };
        let file = BufWriter::new(File::create(&note.path)?);
        let Some((mut out, duration)) = self.put(file, part)? else { return Ok(None) };
        out.flush()?;
        note.duration = duration;
        Ok(Some(note))
    }
}

#[derive(Default)]
struct Shared {
    level: AtomicU32,
    samples: AtomicU64,
    failed: AtomicBool,
}

/// Goes in its own thread until it is stopped, a dropped one is cancelled.
pub struct Recording {
    shared: Arc<Shared>,
    /// Whether it is the end and not a pause.
    stop: mpsc::Sender<bool>,
    done: mpsc::Receiver<Result<Sound, String>>,
}

impl Recording {
    /// Starts a new one or goes on after a pause.
    pub fn start(sound: Option<Sound>) -> std::io::Result<Self> {
        let shared = Arc::new(Shared::default());
        shared.samples.store(sound.as_ref().map_or(0, |sound| sound.taken), Ordering::Relaxed);
        let (stop, stopped) = mpsc::channel();
        let (tx, done) = mpsc::channel();
        let own = shared.clone();
        std::thread::Builder::new().name("voice".into()).spawn(move || {
            let result = record(sound, &own, &stopped);
            own.failed.store(matches!(&result, Some(Err(_))), Ordering::Release);
            if let Some(result) = result {
                let _ = tx.send(result);
            }
        })?;
        Ok(Self { shared, stop, done })
    }

    /// 0 to 32768, the loudest one of the last moment.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    pub fn samples(&self) -> u64 {
        self.shared.samples.load(Ordering::Relaxed)
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    /// Waits for the thread, call it out of the one of the window.
    pub fn finish(self, end: bool) -> Result<Sound, String> {
        let _ = self.stop.send(end);
        self.done.recv().map_err(|e| e.to_string())?
    }
}

/// Nothing for a cancelled one.
fn record(sound: Option<Sound>, shared: &Shared, stopped: &mpsc::Receiver<bool>) -> Option<Result<Sound, String>> {
    let work = || -> Result<Option<Sound>, String> {
        let mut sound = sound.map_or_else(Sound::new, Ok)?;
        let recorder = Recorder::open()?;
        loop {
            let end = match stopped.recv_timeout(Duration::from_millis(20)) {
                // The window stops it when it is too long.
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                Ok(end) => Some(end),
            };
            if sound.taken < LONGEST + RATE
                && let Some(level) = sound.add(&recorder.take()?)?
            {
                shared.level.store((level * 32768.).to_bits(), Ordering::Relaxed);
            }
            shared.samples.store(sound.taken, Ordering::Relaxed);
            if let Some(end) = end {
                sound.settle(end)?;
                return Ok(Some(sound));
            }
        }
    };
    work().transpose()
}

/// `FormatVoiceDuration`.
pub fn clock(samples: u64, english: bool) -> String {
    let tenths = samples * 10 / RATE;
    let (seconds, part) = (tenths / 10, tenths % 10);
    format!("{}:{:02}{}{part}", seconds / 60, seconds % 60, if english { '.' } else { ',' })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: u64) -> Vec<f32> {
        (0..seconds * RATE).map(|i| (i as f32 * 0.05).sin() * 0.5).collect()
    }

    /// Pages are read without the code that wrote them.
    fn read(file: &[u8]) -> (Vec<Vec<u8>>, u64) {
        let (mut at, mut packets, mut own, mut granule) = (0, Vec::new(), Vec::new(), 0);
        while at < file.len() {
            assert_eq!(&file[at..at + 4], b"OggS");
            granule = u64::from_le_bytes(file[at + 6..at + 14].try_into().unwrap());
            let count = usize::from(file[at + 26]);
            let sizes = &file[at + 27..at + 27 + count];
            let mut body = at + 27 + count;
            for &size in sizes {
                own.extend_from_slice(&file[body..body + usize::from(size)]);
                body += usize::from(size);
                if size < 255 {
                    packets.push(std::mem::take(&mut own));
                }
            }
            at = body;
        }
        (packets, granule)
    }

    /// What is heard, without the first samples of the encoder, and how loud its parts are.
    fn hear(file: &[u8]) -> (usize, impl Fn(u64) -> f32) {
        let (packets, granule) = read(file);
        assert!(packets[0].starts_with(b"OpusHead") && packets[1].starts_with(b"OpusTags"));
        let skip = usize::from(u16::from_le_bytes(packets[0][10..12].try_into().unwrap()));
        let mut decoder = komaru_calls::audio::VoiceDecoder::new().unwrap();
        let mut heard = Vec::new();
        for (i, packet) in packets[2..].iter().enumerate() {
            heard.extend_from_slice(decoder.decode(i as u64, packet));
        }
        assert!(heard.len() as u64 >= granule, "{} {granule}", heard.len());
        heard.truncate(granule as usize);
        heard.drain(..skip);
        (heard.len(), move |from: u64| {
            let part = &heard[from as usize..][..4800];
            (part.iter().map(|x| x * x).sum::<f32>() / 4800.).sqrt()
        })
    }

    #[test]
    fn a_note_is_written_and_read_back() {
        let mut sound = Sound::new().unwrap();
        let mut levels = 0;
        for part in tone(3).chunks(777) {
            levels += usize::from(sound.add(part).unwrap().is_some());
        }
        assert!(levels > 10);
        sound.settle(true).unwrap();
        let waveform = sound.waveform();
        assert_eq!(waveform.len(), 100);
        assert!(waveform[50] > 10 && waveform[0] == 0, "{waveform:?}");
        let (file, duration) = sound.put(Vec::new(), 0..sound.samples()).unwrap().unwrap();
        assert_eq!(duration, 3);
        let (count, loud) = hear(&file);
        assert_eq!(count as u64, 3 * RATE);
        assert!(loud(0) < 0.01 && (loud(RATE) - 0.35).abs() < 0.05 && loud(3 * RATE - 4800) < 0.15,
            "{} {} {}", loud(0), loud(RATE), loud(3 * RATE - 4800));

        // Only the middle of it.
        let (file, duration) = sound.put(Vec::new(), RATE..RATE * 5 / 2).unwrap().unwrap();
        assert_eq!(duration, 1);
        let (count, loud) = hear(&file);
        assert_eq!(count as u64, RATE * 3 / 2);
        assert!((loud(RATE / 2) - 0.35).abs() < 0.05);
        sound.cut(RATE..RATE * 5 / 2);
        assert_eq!((sound.samples(), sound.waveform().len()), (RATE * 3 / 2, 100));
        assert!(sound.waveform()[0] > 10);
        assert_eq!(sound.put(Vec::new(), 0..u64::MAX).unwrap().unwrap().1, 1);
    }

    #[test]
    fn it_goes_on_after_a_pause() {
        let mut sound = Sound::new().unwrap();
        sound.add(&tone(2)[..RATE as usize * 2 - 100]).unwrap();
        sound.settle(false).unwrap();
        assert_eq!(sound.samples(), 2 * RATE);
        let (file, _) = sound.put(Vec::new(), 0..sound.samples()).unwrap().unwrap();
        let (_, loud) = hear(&file);
        assert!((loud(RATE * 3 / 2) - 0.35).abs() < 0.05);
        sound.add(&tone(2)).unwrap();
        sound.settle(true).unwrap();
        let (file, duration) = sound.put(Vec::new(), 0..sound.samples()).unwrap().unwrap();
        let (count, loud) = hear(&file);
        assert_eq!((duration, count as u64), (4, 4 * RATE));
        assert!((loud(2 * RATE + 4800) - 0.35).abs() < 0.05);
    }

    #[test]
    fn short_and_broken_sounds() {
        let put = |sound: &Sound, part| sound.put(Vec::new(), part).unwrap().is_some();
        let mut sound = Sound::new().unwrap();
        sound.settle(true).unwrap();
        assert!(!put(&sound, 0..0) && !put(&sound, 5..2));
        sound = Sound::new().unwrap();
        sound.add(&tone(1)[..RATE as usize - 500]).unwrap();
        sound.settle(true).unwrap();
        assert!(!put(&sound, 0..u64::MAX));
        sound = Sound::new().unwrap();
        sound.add(&vec![f32::NAN; 2 * RATE as usize]).unwrap();
        sound.add(&[f32::INFINITY, -9.]).unwrap();
        sound.settle(true).unwrap();
        assert!(put(&sound, 0..u64::MAX) && !put(&sound, RATE * 3 / 2..u64::MAX));
    }

    #[test]
    fn clocks() {
        assert_eq!(clock(0, false), "0:00,0");
        assert_eq!(clock(61 * RATE + RATE / 2, true), "1:01.5");
    }
}

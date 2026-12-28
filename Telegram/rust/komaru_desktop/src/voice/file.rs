//! The file of a voice message, by `media_audio_capture.cpp`.

use std::io::{self, Write};

const SAMPLE_RATE: u32 = 48_000;
const PAGE_SAMPLES: u64 = SAMPLE_RATE as u64;
const MAX_SEGMENTS: usize = 255;

const SKIP_MS: u64 = 200;
const FADE_IN_MS: u64 = 300;
const WAVEFORM_SAMPLES: usize = 100;

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut r = (i as u32) << 24;
        let mut j = 0;
        while j < 8 {
            if r & 0x8000_0000 != 0 {
                r = (r << 1) ^ 0x04c1_1db7;
            } else {
                r <<= 1;
            }
            j += 1;
        }
        table[i] = r;
        i += 1;
    }
    table
};

fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = 0u32;
    for part in parts {
        for &b in *part {
            let idx = ((crc >> 24) ^ b as u32) as usize;
            crc = (crc << 8) ^ CRC_TABLE[idx];
        }
    }
    crc
}

/// Ogg file with Opus, by RFC 3533 and RFC 7845. The packets are made by another code: 48000 Hz, mono.
pub struct Ogg<W: Write> {
    out: W,
    serial: u32,
    pre_skip: u16,
    seq: u32,
    granule: u64,
    page_start_granule: u64,
    page_granule: Option<u64>,
    page_continued: bool,
    segments: Vec<u8>,
    body: Vec<u8>,
}

impl<W: Write> Ogg<W> {
    /// Writes OpusHead and OpusTags, each on its own page. `pre_skip` in samples of 48 kHz.
    pub fn new(out: W, serial: u32, pre_skip: u16) -> io::Result<Self> {
        let mut ogg = Self {
            out,
            serial,
            pre_skip,
            seq: 0,
            granule: 0,
            page_start_granule: 0,
            page_granule: None,
            page_continued: false,
            segments: Vec::with_capacity(MAX_SEGMENTS),
            body: Vec::new(),
        };

        let mut head = [0u8; 19];
        head[0..8].copy_from_slice(b"OpusHead");
        head[8] = 1;
        head[9] = 1;
        head[10..12].copy_from_slice(&pre_skip.to_le_bytes());
        head[12..16].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
        head[16..18].copy_from_slice(&0i16.to_le_bytes());
        head[18] = 0;
        ogg.write_raw_page(0x02, 0, &[head.len() as u8], &head)?;

        let mut tags = [0u8; 16];
        tags[0..8].copy_from_slice(b"OpusTags");
        ogg.write_raw_page(0x00, 0, &[tags.len() as u8], &tags)?;

        Ok(ogg)
    }

    /// `samples`: how many samples of 48 kHz are in the packet.
    pub fn packet(&mut self, data: &[u8], samples: u32) -> io::Result<()> {
        if !self.segments.is_empty()
            && self.granule.saturating_sub(self.page_start_granule) >= PAGE_SAMPLES
        {
            self.flush_page(false, None)?;
        }

        self.granule = self.granule.saturating_add(samples as u64);

        let mut offset = 0usize;
        loop {
            if self.segments.len() == MAX_SEGMENTS {
                self.flush_page(false, None)?;
            }
            let remaining = data.len() - offset;
            if remaining >= 255 {
                self.segments.push(255);
                self.body.extend_from_slice(&data[offset..offset + 255]);
                offset += 255;
            } else {
                self.segments.push(remaining as u8);
                self.body.extend_from_slice(&data[offset..]);
                self.page_granule = Some(self.granule);
                break;
            }
        }
        Ok(())
    }

    /// Writes the last page with its flag. `total` is the exact length without pre_skip, the granule position of the last page cuts what is after it.
    pub fn finish(mut self, total: u64) -> io::Result<W> {
        let eos_granule = total.saturating_add(self.pre_skip as u64);
        self.flush_page(true, Some(eos_granule))?;
        Ok(self.out)
    }

    fn flush_page(&mut self, eos: bool, override_granule: Option<u64>) -> io::Result<()> {
        let mut header_type = if self.page_continued { 0x01 } else { 0x00 };
        if eos {
            header_type |= 0x04;
        }
        let granule = override_granule.unwrap_or(self.page_granule.unwrap_or(u64::MAX));
        let (segments, body) = (std::mem::take(&mut self.segments), std::mem::take(&mut self.body));
        self.write_raw_page(header_type, granule, &segments, &body)?;
        self.page_continued = segments.last() == Some(&255);

        if let Some(g) = self.page_granule {
            self.page_start_granule = g;
        }
        self.page_granule = None;
        Ok(())
    }

    fn write_raw_page(
        &mut self,
        header_type: u8,
        granule: u64,
        segments: &[u8],
        body: &[u8],
    ) -> io::Result<()> {
        debug_assert!(segments.len() <= MAX_SEGMENTS);
        let mut header = [0u8; 27];
        header[0..4].copy_from_slice(b"OggS");
        header[4] = 0;
        header[5] = header_type;
        header[6..14].copy_from_slice(&granule.to_le_bytes());
        header[14..18].copy_from_slice(&self.serial.to_le_bytes());
        header[18..22].copy_from_slice(&self.seq.to_le_bytes());
        header[26] = segments.len() as u8;

        let crc = crc32(&[&header, segments, body]);
        header[22..26].copy_from_slice(&crc.to_le_bytes());

        self.out.write_all(&header)?;
        self.out.write_all(segments)?;
        self.out.write_all(body)?;
        self.seq = self.seq.wrapping_add(1);
        Ok(())
    }
}

/// Collects levels while recording, by `processFrame` and `stop` of the original.
pub struct Levels {
    skip_samples: u64,
    fade_samples: u64,
    total_samples: u64,
    waveform_each: u64,
    waveform_mod: u64,
    waveform_peak: u16,
    waveform: Vec<u8>,
}

impl Levels {
    pub fn new(rate: u32) -> Self {
        let rate = rate as u64;
        Self {
            skip_samples: (SKIP_MS * rate) / 1000,
            fade_samples: (FADE_IN_MS * rate) / 1000,
            total_samples: 0,
            waveform_each: (rate / WAVEFORM_SAMPLES as u64).max(1),
            waveform_mod: 0,
            waveform_peak: 0,
            waveform: Vec::new(),
        }
    }

    pub fn add(&mut self, samples: &[i16]) {
        let fade_end = self.skip_samples + self.fade_samples;
        for &s in samples {
            let idx = self.total_samples;
            let raw = s.unsigned_abs();
            let val = if idx < self.skip_samples {
                0
            } else if idx < fade_end && self.fade_samples > 0 {
                let faded = raw as f64 * (idx - self.skip_samples) as f64 / self.fade_samples as f64;
                faded.round() as u16
            } else {
                raw
            };
            if val > self.waveform_peak {
                self.waveform_peak = val;
            }
            self.waveform_mod += 1;
            if self.waveform_mod == self.waveform_each {
                self.waveform_mod = 0;
                self.waveform.push((self.waveform_peak / 256) as u8);
                self.waveform_peak = 0;
            }
            self.total_samples = self.total_samples.saturating_add(1);
        }
    }

    /// Forgets everything out of these samples.
    pub fn cut(&mut self, part: std::ops::Range<usize>) {
        let each = self.waveform_each as usize;
        let last = (part.end / each).min(self.waveform.len());
        self.waveform.truncate(last);
        self.waveform.drain(..(part.start / each).min(last));
        (self.waveform_mod, self.waveform_peak) = (0, 0);
    }

    /// 100 values 0..=31, as the original gives to a voice message.
    pub fn waveform(&self) -> Vec<u8> {
        let count = self.waveform.len() as u64;
        if count < WAVEFORM_SAMPLES as u64 {
            return Vec::new();
        }
        let mut peaks = Vec::with_capacity(WAVEFORM_SAMPLES);
        let mut sum = 0u64;
        let mut peak = 0u16;
        for &b in &self.waveform {
            let sample = (b as u16) * 256;
            if peak < sample {
                peak = sample;
            }
            sum += WAVEFORM_SAMPLES as u64;
            if sum >= count {
                sum -= count;
                peaks.push(peak);
                peak = 0;
            }
        }
        let total: u64 = peaks.iter().map(|&p| p as u64).sum();
        let max_peak = ((total as f64 * 1.8 / peaks.len() as f64) as u32).max(2500);
        peaks
            .into_iter()
            .map(|p| (((p as u32).min(max_peak) * 31) / max_peak).min(31) as u8)
            .collect()
    }
}

/// `documentWaveformEncode5bit`, what `inputMessageVoiceNote.waveform` wants before base64.
pub fn pack(waveform: &[u8]) -> Vec<u8> {
    if waveform.is_empty() {
        return Vec::new();
    }
    let bytes_count = (waveform.len() * 5).div_ceil(8);
    let mut result = vec![0u8; bytes_count + 1];
    for (i, &w) in waveform.iter().enumerate() {
        let byte_index = (i * 5) / 8;
        let bit_shift = (i * 5) % 8;
        let value = ((w & 0x1F) as u16) << bit_shift;
        result[byte_index] |= value as u8;
        result[byte_index + 1] |= (value >> 8) as u8;
    }
    result.truncate(bytes_count);
    result
}

#[cfg(test)]
pub fn unpack(data: &[u8]) -> Vec<u8> {
    let count = (data.len() * 8) / 5;
    let mut result = Vec::with_capacity(count);
    for i in 0..count {
        let byte_index = (i * 5) / 8;
        let bit_shift = (i * 5) % 8;
        let lo = data[byte_index] as u16;
        let hi = data.get(byte_index + 1).copied().unwrap_or(0) as u16;
        result.push((((lo | (hi << 8)) >> bit_shift) & 0x1F) as u8);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Page {
        header_type: u8,
        granule: u64,
        serial: u32,
        seq: u32,
        segments: Vec<u8>,
        body: Vec<u8>,
    }

    fn crc32_bitwise(parts: &[&[u8]]) -> u32 {
        let mut crc = 0u32;
        for part in parts {
            for &b in *part {
                crc ^= (b as u32) << 24;
                for _ in 0..8 {
                    if crc & 0x8000_0000 != 0 {
                        crc = (crc << 1) ^ 0x04c1_1db7;
                    } else {
                        crc <<= 1;
                    }
                }
            }
        }
        crc
    }

    fn read_pages(mut data: &[u8]) -> Vec<Page> {
        let mut pages = Vec::new();
        while !data.is_empty() {
            assert!(data.len() >= 27);
            assert_eq!(&data[0..4], b"OggS");
            assert_eq!(data[4], 0);
            let header_type = data[5];
            let granule = u64::from_le_bytes(data[6..14].try_into().unwrap());
            let serial = u32::from_le_bytes(data[14..18].try_into().unwrap());
            let seq = u32::from_le_bytes(data[18..22].try_into().unwrap());
            let stored_crc = u32::from_le_bytes(data[22..26].try_into().unwrap());
            let nseg = data[26] as usize;
            assert!(data.len() >= 27 + nseg);

            let segments = data[27..27 + nseg].to_vec();
            let body_len: usize = segments.iter().map(|&s| s as usize).sum();
            assert!(data.len() >= 27 + nseg + body_len);
            let body = data[27 + nseg..27 + nseg + body_len].to_vec();

            let mut header_zeroed = [0u8; 27];
            header_zeroed.copy_from_slice(&data[0..27]);
            header_zeroed[22..26].fill(0);
            assert_eq!(
                stored_crc,
                crc32_bitwise(&[&header_zeroed, &segments, &body])
            );
            assert_eq!(seq, pages.len() as u32);

            pages.push(Page {
                header_type,
                granule,
                serial,
                seq,
                segments,
                body,
            });
            data = &data[27 + nseg + body_len..];
        }
        pages
    }

    fn reassemble_packets(pages: &[Page]) -> Vec<Vec<u8>> {
        assert!(!pages.is_empty());
        assert_eq!(pages[0].header_type & 0x02, 0x02);
        assert_eq!(pages[0].header_type & 0x01, 0);
        let mut packets = Vec::new();
        let mut current = Vec::new();
        let mut continuing = false;
        for (i, page) in pages.iter().enumerate() {
            assert_eq!(page.seq, i as u32);
            assert_eq!(page.header_type & 0x01 != 0, continuing);
            let is_last = i + 1 == pages.len();
            assert_eq!(page.header_type & 0x04 != 0, is_last);
            if i > 0 {
                assert_eq!(page.header_type & 0x02, 0);
            }

            let mut pos = 0usize;
            let mut finished_any = false;
            for &seg in &page.segments {
                let len = seg as usize;
                current.extend_from_slice(&page.body[pos..pos + len]);
                pos += len;
                if seg < 255 {
                    packets.push(std::mem::take(&mut current));
                    finished_any = true;
                }
            }
            assert_eq!(pos, page.body.len());
            if !is_last && !finished_any {
                assert_eq!(page.granule, u64::MAX);
            }
            continuing = page.segments.last() == Some(&255);
        }
        assert!(!continuing);
        assert!(current.is_empty());
        packets
    }

    fn make_packet(len: usize, seed: u8) -> Vec<u8> {
        (0..len).map(|i| seed.wrapping_add(i as u8)).collect()
    }

    #[test]
    fn known_crc() {
        assert_eq!(crc32(&[b""]), 0x0000_0000);
        assert_eq!(crc32(&[b"\x01"]), 0x04c1_1db7);
        assert_eq!(crc32(&[b"\x02"]), 0x0982_3b6e);
        assert_eq!(crc32(&[b"123456789"]), 0x89a1_897f);
        assert_eq!(crc32(&[b"OggS123456789"]), crc32_bitwise(&[b"OggS123456789"]));
    }

    #[test]
    fn ogg_packet_sizes_and_pages() {
        let sizes = [0, 1, 254, 255, 256, 510, 70_000];
        let mut ogg = Ogg::new(Vec::new(), 0x1234_5678, 312).unwrap();
        let expected: Vec<Vec<u8>> = sizes
            .iter()
            .enumerate()
            .map(|(i, &sz)| make_packet(sz, (i * 17) as u8))
            .collect();
        for pkt in &expected {
            ogg.packet(pkt, 960).unwrap();
        }
        let bytes = ogg.finish(5_000).unwrap();
        let pages = read_pages(&bytes);
        assert_eq!(pages.len(), 4);
        for p in &pages {
            assert_eq!(p.serial, 0x1234_5678);
        }
        assert_eq!(pages[0].header_type, 0x02);
        assert_eq!(pages[0].granule, 0);
        assert_eq!(pages[1].header_type, 0x00);
        assert_eq!(pages[1].granule, 0);
        assert_eq!(pages[2].header_type, 0x00);
        assert_eq!(pages[2].segments.len(), 255);
        assert_eq!(pages[2].granule, 6 * 960);
        assert_eq!(pages[3].header_type, 0x05);
        assert_eq!(pages[3].granule, 5_312);

        let packets = reassemble_packets(&pages);
        assert_eq!(packets.len(), 2 + expected.len());
        assert_eq!(packets[0].len(), 19);
        assert_eq!(&packets[0][0..8], b"OpusHead");
        assert_eq!(packets[0][8], 1);
        assert_eq!(packets[0][9], 1);
        assert_eq!(u16::from_le_bytes(packets[0][10..12].try_into().unwrap()), 312);
        assert_eq!(u32::from_le_bytes(packets[0][12..16].try_into().unwrap()), 48_000);
        assert_eq!(&packets[1][0..8], b"OpusTags");
        assert_eq!(&packets[2..], &expected[..]);
    }

    #[test]
    fn ogg_empty_and_exact_page_boundary() {
        let empty = Ogg::new(Vec::new(), 42, 312).unwrap().finish(0).unwrap();
        let empty_pages = read_pages(&empty);
        assert_eq!(empty_pages.len(), 3);
        assert_eq!(empty_pages[2].header_type, 0x04);
        assert!(empty_pages[2].segments.is_empty());
        assert!(empty_pages[2].body.is_empty());
        assert_eq!(empty_pages[2].granule, 312);
        assert_eq!(reassemble_packets(&empty_pages).len(), 2);

        let pkt = make_packet(255 * 255, 7);
        let mut ogg = Ogg::new(Vec::new(), 99, 312).unwrap();
        ogg.packet(&pkt, 960).unwrap();
        let bytes = ogg.finish(600).unwrap();
        let pages = read_pages(&bytes);
        assert_eq!(pages.len(), 4);
        assert_eq!(pages[2].header_type, 0x00);
        assert_eq!(pages[2].granule, u64::MAX);
        assert_eq!(pages[3].header_type, 0x05);
        assert_eq!(pages[3].segments, vec![0]);
        assert_eq!(pages[3].granule, 912);
        let packets = reassemble_packets(&pages);
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[2], pkt);
    }

    #[test]
    fn ogg_splits_pages_every_second() {
        let mut ogg = Ogg::new(Vec::new(), 7, 312).unwrap();
        for _ in 0..100 {
            ogg.packet(&[0xAB; 10], 960).unwrap();
        }
        let bytes = ogg.finish(96_000 - 312).unwrap();
        let pages = read_pages(&bytes);
        assert_eq!(pages.len(), 4);
        assert_eq!(pages[2].granule, 48_000);
        assert_eq!(pages[3].granule, 96_000);
        assert_eq!(reassemble_packets(&pages).len(), 102);
    }

    #[test]
    fn pack_unpack_roundtrip() {
        assert!(pack(&[]).is_empty());
        assert!(unpack(&[]).is_empty());

        let wf: Vec<u8> = (0..100).map(|i| (i % 32) as u8).collect();
        let packed = pack(&wf);
        assert_eq!(packed.len(), 63);
        assert_eq!(unpack(&packed), wf);

        let zeros = vec![0u8; 100];
        assert_eq!(unpack(&pack(&zeros)), zeros);

        let full = vec![31u8; 100];
        assert_eq!(unpack(&pack(&full)), full);

        assert_eq!(pack(&[0x15, 0x0A]), vec![0x55, 0x01]);
        assert_eq!(unpack(&pack(&[32, 33, 63])), vec![0, 1, 31]);
    }

    #[test]
    fn waveform_and_levels() {
        let mut empty = Levels::new(48_000);
        assert!(empty.waveform().is_empty());

        let mut silence = Levels::new(48_000);
        silence.add(&vec![0; 48_000]);
        let sw = silence.waveform();
        assert_eq!(sw.len(), 100);
        assert!(sw.iter().all(|&b| b == 0));

        let mut half = Levels::new(48_000);
        half.add(&vec![0; 24_000]);
        half.add(&vec![20_000; 24_000]);
        let hw = half.waveform();
        assert_eq!(hw.len(), 100);
        assert!(hw[..50].iter().all(|&b| b == 0));
        assert!(hw[50..].iter().all(|&b| b == 31));

        let mut min_pcm = Levels::new(48_000);
        min_pcm.add(&vec![i16::MIN; 48_000]);
        let mw = min_pcm.waveform();
        assert_eq!(mw.len(), 100);
        assert!(mw.iter().all(|&b| b <= 31));
        assert!(mw[99] > 20);

        let mut zero_rate = Levels::new(0);
        zero_rate.add(&[1000, -1000, i16::MIN]);
        assert!(zero_rate.waveform().is_empty());
    }
}

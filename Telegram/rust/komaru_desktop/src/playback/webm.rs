//! Reads WebM files, by RFC 8794 and RFC 9559.

use std::ops::Range;

const ID_EBML: u32 = 0x1A45_DFA3;
const ID_EBML_READ_VERSION: u32 = 0x42F7;
const ID_EBML_MAX_ID_LENGTH: u32 = 0x42F2;
const ID_EBML_MAX_SIZE_LENGTH: u32 = 0x42F3;
const ID_DOC_TYPE: u32 = 0x4282;

const ID_SEGMENT: u32 = 0x1853_8067;
const ID_SEEK_HEAD: u32 = 0x114D_9B74;
const ID_INFO: u32 = 0x1549_A966;
const ID_CLUSTER: u32 = 0x1F43_B675;
const ID_TRACKS: u32 = 0x1654_AE6B;
const ID_CUES: u32 = 0x1C53_BB6B;
const ID_ATTACHMENTS: u32 = 0x1941_A469;
const ID_CHAPTERS: u32 = 0x1043_A770;
const ID_TAGS: u32 = 0x1254_C367;

const ID_TIMESTAMP_SCALE: u32 = 0x2AD7B1;
const ID_DURATION: u32 = 0x4489;

const ID_TRACK_ENTRY: u32 = 0xAE;
const ID_TRACK_NUMBER: u32 = 0xD7;
const ID_TRACK_TYPE: u32 = 0x83;
const ID_DEFAULT_DURATION: u32 = 0x23E383;
const ID_CODEC_ID: u32 = 0x86;
const ID_VIDEO: u32 = 0xE0;
const ID_PIXEL_WIDTH: u32 = 0xB0;
const ID_PIXEL_HEIGHT: u32 = 0xBA;
const ID_ALPHA_MODE: u32 = 0x53C0;

const ID_TIMESTAMP: u32 = 0xE7;
const ID_SIMPLE_BLOCK: u32 = 0xA3;
const ID_BLOCK_GROUP: u32 = 0xA0;
const ID_BLOCK: u32 = 0xA1;
const ID_BLOCK_ADDITIONS: u32 = 0x75A1;
const ID_BLOCK_MORE: u32 = 0xA6;
const ID_BLOCK_ADD_ID: u32 = 0xEE;
const ID_BLOCK_ADDITIONAL: u32 = 0xA5;
const ID_REFERENCE_BLOCK: u32 = 0xFB;

const DEFAULT_TIMESTAMP_SCALE: u64 = 1_000_000;
const TRACK_TYPE_VIDEO: u64 = 1;
const MAX_DIMENSION: u64 = 4096;
const MAX_FRAMES: usize = 20_000;
const MAX_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Vp8,
    Vp9,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Milliseconds from the start.
    pub at: u64,
    pub key: bool,
    /// One frame of the codec.
    pub data: Range<usize>,
    /// The same for transparency: BlockAdditional with BlockAddID 1 of the BlockGroup.
    pub alpha: Option<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Video {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    /// AlphaMode of the track is 1.
    pub alpha: bool,
    /// Milliseconds, from Info/Duration, else from the last frame and DefaultDuration.
    pub duration: u64,
    pub frames: Vec<Frame>,
}

#[derive(Clone, Copy)]
enum ElementSize {
    Known(u64),
    Unknown,
}

#[derive(Clone, Copy)]
struct ElementHeader {
    id: u32,
    size: ElementSize,
    body_start: usize,
}

struct Info {
    timestamp_scale: u64,
    duration: Option<f64>,
}

struct VideoTrack {
    number: u64,
    codec: Codec,
    width: u32,
    height: u32,
    alpha: bool,
    default_duration: u64,
}

enum FoundTrack {
    None,
    Valid(VideoTrack),
    Invalid,
}

struct FrameCollector<'a> {
    file: &'a [u8],
    scale: u64,
    track: &'a VideoTrack,
    frames: Vec<Frame>,
    max_frame_ns: i128,
}

/// The first video track only. None when it is not WebM/Matroska, or the codec is another one, or there are no frames.
pub fn read(file: &[u8]) -> Option<Video> {
    let ebml = read_element_header(file, 0, file.len())?;
    if ebml.id != ID_EBML {
        return None;
    }
    let ebml_end = strict_body_end(ebml, file.len())?;
    parse_ebml_header(file, ebml.body_start, ebml_end, 1)?;

    let mut pos = ebml_end;
    let (seg_start, seg_end, seg_unknown) = loop {
        let header = read_element_header(file, pos, file.len())?;
        if header.id == ID_SEGMENT {
            let (end, unknown) = clamped_body_end(header, file.len());
            break (header.body_start, end, unknown);
        }
        // A new EBML header starts a different document before this one had a Segment.
        if header.id == ID_EBML {
            return None;
        }
        pos = strict_body_end(header, file.len())?;
    };

    // Pass 1 collects Info and the first video track so Clusters can appear before either.
    let mut info = Info {
        timestamp_scale: DEFAULT_TIMESTAMP_SCALE,
        duration: None,
    };
    let mut found_track = FoundTrack::None;
    let mut pos = seg_start;
    while pos < seg_end {
        let Some(header) = read_element_header(file, pos, seg_end) else {
            break;
        };
        if seg_unknown && is_top_level(header.id) {
            break;
        }
        if header.id == ID_CLUSTER {
            let (cluster_end, cluster_unknown) = clamped_body_end(header, seg_end);
            pos = if cluster_unknown {
                skip_unknown_cluster(file, header.body_start, cluster_end)
            } else {
                cluster_end
            };
            continue;
        }
        let Some(body_end) = strict_body_end(header, seg_end) else {
            break;
        };
        match header.id {
            ID_INFO => {
                parse_info(file, header.body_start, body_end, 2, &mut info)?;
            }
            ID_TRACKS => {
                parse_tracks(file, header.body_start, body_end, 2, &mut found_track);
            }
            _ => {}
        }
        pos = body_end;
    }

    let FoundTrack::Valid(track) = found_track else {
        return None;
    };

    let mut collector = FrameCollector {
        file,
        scale: info.timestamp_scale,
        track: &track,
        frames: Vec::new(),
        max_frame_ns: i128::MIN,
    };
    let mut pos = seg_start;
    while pos < seg_end {
        let Some(header) = read_element_header(file, pos, seg_end) else {
            break;
        };
        if seg_unknown && is_top_level(header.id) {
            break;
        }
        if header.id == ID_CLUSTER {
            let (cluster_end, cluster_unknown) = clamped_body_end(header, seg_end);
            pos = collector
                .parse_cluster(header.body_start, cluster_end, cluster_unknown, 2)
                .ok()?;
            continue;
        }
        let Some(body_end) = strict_body_end(header, seg_end) else {
            break;
        };
        pos = body_end;
    }

    if collector.frames.is_empty() {
        return None;
    }

    collector.frames.sort_by_key(|f| f.at);

    let duration = info
        .duration
        .and_then(|d| duration_ms(d, info.timestamp_scale))
        .unwrap_or_else(|| {
            let end_ns = collector
                .max_frame_ns
                .max(0)
                .saturating_add(track.default_duration as i128);
            ns_to_ms(end_ns)
        });

    Some(Video {
        codec: track.codec,
        width: track.width,
        height: track.height,
        alpha: track.alpha,
        duration,
        frames: collector.frames,
    })
}

fn is_top_level(id: u32) -> bool {
    matches!(id, ID_EBML | ID_SEGMENT)
}

fn is_cluster_terminator(id: u32) -> bool {
    is_top_level(id)
        || matches!(
            id,
            ID_SEEK_HEAD
                | ID_INFO
                | ID_CLUSTER
                | ID_TRACKS
                | ID_CUES
                | ID_ATTACHMENTS
                | ID_CHAPTERS
                | ID_TAGS
        )
}

fn read_element_header(file: &[u8], pos: usize, end: usize) -> Option<ElementHeader> {
    let end = end.min(file.len());
    if pos >= end {
        return None;
    }
    let first_id = file[pos];
    if first_id == 0 {
        return None;
    }
    let id_len = first_id.leading_zeros() as usize + 1;
    if id_len > 4 || end - pos < id_len {
        return None;
    }
    let mut id = 0u32;
    for &b in &file[pos..pos + id_len] {
        id = (id << 8) | b as u32;
    }
    let id_mask = (1u32 << (7 * id_len)) - 1;
    let id_data = id & id_mask;
    if id_data == 0 || id_data == id_mask {
        return None;
    }

    let size_pos = pos + id_len;
    if size_pos >= end {
        return None;
    }
    let first_size = file[size_pos];
    if first_size == 0 {
        return None;
    }
    let size_len = first_size.leading_zeros() as usize + 1;
    if end - size_pos < size_len {
        return None;
    }
    let first_mask = (0x80u8 >> (size_len - 1)) - 1;
    let mut val = (first_size & first_mask) as u64;
    for &b in &file[size_pos + 1..size_pos + size_len] {
        val = (val << 8) | b as u64;
    }
    let all_ones = (1u64 << (7 * size_len)) - 1;
    let size = if val == all_ones {
        ElementSize::Unknown
    } else {
        ElementSize::Known(val)
    };

    Some(ElementHeader {
        id,
        size,
        body_start: size_pos + size_len,
    })
}

fn strict_body_end(header: ElementHeader, limit: usize) -> Option<usize> {
    let ElementSize::Known(len) = header.size else {
        return None;
    };
    let avail = (limit - header.body_start) as u64;
    if len > avail {
        return None;
    }
    Some(header.body_start + len as usize)
}

fn clamped_body_end(header: ElementHeader, limit: usize) -> (usize, bool) {
    match header.size {
        ElementSize::Known(len) => {
            let avail = (limit - header.body_start) as u64;
            (header.body_start + len.min(avail) as usize, false)
        }
        ElementSize::Unknown => (limit, true),
    }
}

fn read_vint(bytes: &[u8]) -> Option<(u64, usize)> {
    let &first = bytes.first()?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if bytes.len() < len {
        return None;
    }
    let first_mask = (0x80u8 >> (len - 1)) - 1;
    let mut val = (first & first_mask) as u64;
    for &b in &bytes[1..len] {
        val = (val << 8) | b as u64;
    }
    Some((val, len))
}

fn read_svint(bytes: &[u8]) -> Option<(i64, usize)> {
    let (raw, len) = read_vint(bytes)?;
    let shift = (1u64 << (7 * len - 1)) - 1;
    Some((raw as i64 - shift as i64, len))
}

fn read_uint(bytes: &[u8]) -> Option<u64> {
    if bytes.len() > 8 {
        return None;
    }
    let mut val = 0u64;
    for &b in bytes {
        val = (val << 8) | b as u64;
    }
    Some(val)
}

fn read_float(bytes: &[u8]) -> Option<f64> {
    match bytes.len() {
        0 => Some(0.0),
        4 => Some(f32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f64),
        8 => Some(f64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ])),
        _ => None,
    }
}

fn trim_nul(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&b| b == 0) {
        Some(i) => &bytes[..i],
        None => bytes,
    }
}

fn ns_to_ms(ns: i128) -> u64 {
    if ns <= 0 {
        0
    } else {
        u64::try_from(ns / 1_000_000).unwrap_or(u64::MAX)
    }
}

fn duration_ms(dur: f64, scale: u64) -> Option<u64> {
    if !dur.is_finite() || dur <= 0.0 {
        return None;
    }
    let ms = if scale == DEFAULT_TIMESTAMP_SCALE {
        dur
    } else {
        (dur * (scale as f64)) / 1_000_000.0
    };
    let ms = ms.round();
    if !ms.is_finite() || ms >= u64::MAX as f64 {
        Some(u64::MAX)
    } else if ms <= 0.0 {
        Some(0)
    } else {
        Some(ms as u64)
    }
}

fn parse_ebml_header(file: &[u8], start: usize, end: usize, depth: usize) -> Option<()> {
    if depth >= MAX_DEPTH {
        return None;
    }
    let mut doc_type: Option<&[u8]> = None;
    let mut pos = start;
    while pos < end {
        let header = read_element_header(file, pos, end)?;
        let body_end = strict_body_end(header, end)?;
        let body = &file[header.body_start..body_end];
        match header.id {
            ID_DOC_TYPE => doc_type = Some(trim_nul(body)),
            ID_EBML_READ_VERSION => {
                let v = read_uint(body)?;
                if v == 0 || v > 1 {
                    return None;
                }
            }
            ID_EBML_MAX_ID_LENGTH => {
                let v = read_uint(body)?;
                if v == 0 || v > 4 {
                    return None;
                }
            }
            ID_EBML_MAX_SIZE_LENGTH => {
                let v = read_uint(body)?;
                if v == 0 || v > 8 {
                    return None;
                }
            }
            _ => {}
        }
        pos = body_end;
    }
    match doc_type {
        Some(b"webm" | b"matroska") => Some(()),
        _ => None,
    }
}

fn parse_info(file: &[u8], start: usize, end: usize, depth: usize, info: &mut Info) -> Option<()> {
    if depth >= MAX_DEPTH {
        return None;
    }
    let mut pos = start;
    while pos < end {
        let Some(header) = read_element_header(file, pos, end) else {
            break;
        };
        let Some(body_end) = strict_body_end(header, end) else {
            break;
        };
        let body = &file[header.body_start..body_end];
        match header.id {
            ID_TIMESTAMP_SCALE => {
                let scale = read_uint(body)?;
                if scale == 0 {
                    return None;
                }
                info.timestamp_scale = scale;
            }
            ID_DURATION => {
                if let Some(d) = read_float(body) {
                    if d.is_finite() && d > 0.0 {
                        info.duration = Some(d);
                    }
                }
            }
            _ => {}
        }
        pos = body_end;
    }
    Some(())
}

fn parse_tracks(
    file: &[u8],
    start: usize,
    end: usize,
    depth: usize,
    found: &mut FoundTrack,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut pos = start;
    while pos < end {
        if !matches!(found, FoundTrack::None) {
            return;
        }
        let Some(header) = read_element_header(file, pos, end) else {
            break;
        };
        let Some(body_end) = strict_body_end(header, end) else {
            break;
        };
        if header.id == ID_TRACK_ENTRY {
            parse_track_entry(file, header.body_start, body_end, depth + 1, found);
        }
        pos = body_end;
    }
}

fn parse_track_entry(
    file: &[u8],
    start: usize,
    end: usize,
    depth: usize,
    found: &mut FoundTrack,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut number: Option<u64> = None;
    let mut track_type: Option<u64> = None;
    let mut codec: Option<Codec> = None;
    let mut default_duration: u64 = 0;
    let mut width: Option<u64> = None;
    let mut height: Option<u64> = None;
    let mut alpha_mode: u64 = 0;

    let mut pos = start;
    while pos < end {
        let Some(header) = read_element_header(file, pos, end) else {
            break;
        };
        let Some(body_end) = strict_body_end(header, end) else {
            break;
        };
        let body = &file[header.body_start..body_end];
        match header.id {
            ID_TRACK_NUMBER => number = read_uint(body),
            ID_TRACK_TYPE => track_type = read_uint(body),
            ID_DEFAULT_DURATION => {
                if let Some(d) = read_uint(body) {
                    default_duration = d;
                }
            }
            ID_CODEC_ID => {
                codec = match trim_nul(body) {
                    b"V_VP8" => Some(Codec::Vp8),
                    b"V_VP9" => Some(Codec::Vp9),
                    _ => None,
                };
            }
            ID_VIDEO => {
                parse_video_element(
                    file,
                    header.body_start,
                    body_end,
                    depth + 1,
                    &mut width,
                    &mut height,
                    &mut alpha_mode,
                );
            }
            _ => {}
        }
        pos = body_end;
    }

    if track_type != Some(TRACK_TYPE_VIDEO) {
        return;
    }

    match (number, codec, width, height) {
        (Some(num), Some(codec), Some(w), Some(h))
            if num != 0 && (1..=MAX_DIMENSION).contains(&w) && (1..=MAX_DIMENSION).contains(&h) =>
        {
            *found = FoundTrack::Valid(VideoTrack {
                number: num,
                codec,
                width: w as u32,
                height: h as u32,
                alpha: alpha_mode == 1,
                default_duration,
            });
        }
        _ => {
            *found = FoundTrack::Invalid;
        }
    }
}

fn parse_video_element(
    file: &[u8],
    start: usize,
    end: usize,
    depth: usize,
    width: &mut Option<u64>,
    height: &mut Option<u64>,
    alpha_mode: &mut u64,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    let mut pos = start;
    while pos < end {
        let Some(header) = read_element_header(file, pos, end) else {
            break;
        };
        let Some(body_end) = strict_body_end(header, end) else {
            break;
        };
        let body = &file[header.body_start..body_end];
        match header.id {
            ID_PIXEL_WIDTH => *width = read_uint(body),
            ID_PIXEL_HEIGHT => *height = read_uint(body),
            ID_ALPHA_MODE => {
                if let Some(m) = read_uint(body) {
                    *alpha_mode = m;
                }
            }
            _ => {}
        }
        pos = body_end;
    }
}

fn skip_unknown_cluster(file: &[u8], start: usize, limit: usize) -> usize {
    let mut pos = start;
    while pos < limit {
        let Some(header) = read_element_header(file, pos, limit) else {
            return limit;
        };
        if is_cluster_terminator(header.id) {
            return pos;
        }
        let Some(body_end) = strict_body_end(header, limit) else {
            return limit;
        };
        pos = body_end;
    }
    limit
}

impl<'a> FrameCollector<'a> {
    fn parse_cluster(
        &mut self,
        start: usize,
        limit: usize,
        unknown_size: bool,
        depth: usize,
    ) -> Result<usize, ()> {
        if depth >= MAX_DEPTH {
            return Ok(limit);
        }
        let mut cluster_ts: u64 = 0;
        let mut pos = start;
        while pos < limit {
            let Some(header) = read_element_header(self.file, pos, limit) else {
                return Ok(limit);
            };
            if unknown_size && is_cluster_terminator(header.id) {
                return Ok(pos);
            }
            let Some(body_end) = strict_body_end(header, limit) else {
                return Ok(limit);
            };
            match header.id {
                ID_TIMESTAMP => {
                    let Some(ts) = read_uint(&self.file[header.body_start..body_end]) else {
                        return Ok(limit);
                    };
                    cluster_ts = ts;
                }
                ID_SIMPLE_BLOCK => {
                    self.parse_block(header.body_start..body_end, true, false, None, cluster_ts)?;
                }
                ID_BLOCK_GROUP => {
                    self.parse_block_group(header.body_start, body_end, depth + 1, cluster_ts)?;
                }
                _ => {}
            }
            pos = body_end;
        }
        Ok(limit)
    }

    fn parse_block_group(
        &mut self,
        start: usize,
        end: usize,
        depth: usize,
        cluster_ts: u64,
    ) -> Result<(), ()> {
        if depth >= MAX_DEPTH {
            return Ok(());
        }
        let mut block_range: Option<Range<usize>> = None;
        let mut alpha_range: Option<Range<usize>> = None;
        let mut has_reference = false;

        let mut pos = start;
        while pos < end {
            let Some(header) = read_element_header(self.file, pos, end) else {
                return Ok(());
            };
            let Some(body_end) = strict_body_end(header, end) else {
                return Ok(());
            };
            match header.id {
                ID_BLOCK => {
                    if block_range.is_none() {
                        block_range = Some(header.body_start..body_end);
                    }
                }
                ID_REFERENCE_BLOCK => {
                    has_reference = true;
                }
                ID_BLOCK_ADDITIONS => {
                    if alpha_range.is_none() {
                        alpha_range =
                            parse_block_additions(self.file, header.body_start, body_end, depth + 1);
                    }
                }
                _ => {}
            }
            pos = body_end;
        }

        if let Some(range) = block_range {
            self.parse_block(range, false, !has_reference, alpha_range, cluster_ts)?;
        }
        Ok(())
    }

    fn parse_block(
        &mut self,
        range: Range<usize>,
        is_simple: bool,
        group_key: bool,
        alpha: Option<Range<usize>>,
        cluster_ts: u64,
    ) -> Result<(), ()> {
        let mut cur = range.start;
        let end = range.end;
        let Some((track_num, n)) = read_vint(&self.file[cur..end]) else {
            return Ok(());
        };
        cur += n;
        if track_num != self.track.number {
            return Ok(());
        }
        if end - cur < 3 {
            return Ok(());
        }
        let rel_ts = i16::from_be_bytes([self.file[cur], self.file[cur + 1]]);
        let flags = self.file[cur + 2];
        cur += 3;

        let key = if is_simple {
            (flags & 0x80) != 0
        } else {
            group_key
        };
        let lacing = (flags >> 1) & 0x03;

        let ticks = (cluster_ts as i128) + (rel_ts as i128);
        let base_ns = ticks.saturating_mul(self.scale as i128);

        if lacing == 0 {
            if self.frames.len() >= MAX_FRAMES {
                return Err(());
            }
            self.push_frame(base_ns, key, cur..end, alpha);
            return Ok(());
        }

        if cur >= end {
            return Ok(());
        }
        let count = self.file[cur] as usize + 1;
        cur += 1;

        let mut sizes = [0usize; 256];
        match lacing {
            1 => {
                let mut total = 0usize;
                for slot in &mut sizes[..count - 1] {
                    let mut sz = 0usize;
                    loop {
                        if cur >= end {
                            return Ok(());
                        }
                        let b = self.file[cur];
                        cur += 1;
                        let Some(next) = sz.checked_add(b as usize) else {
                            return Ok(());
                        };
                        sz = next;
                        if b < 255 {
                            break;
                        }
                    }
                    let Some(next_total) = total.checked_add(sz) else {
                        return Ok(());
                    };
                    total = next_total;
                    *slot = sz;
                }
                let remaining = end - cur;
                if total > remaining {
                    return Ok(());
                }
                sizes[count - 1] = remaining - total;
            }
            2 => {
                let remaining = end - cur;
                if remaining % count != 0 {
                    return Ok(());
                }
                sizes[..count].fill(remaining / count);
            }
            3 => {
                let mut total = 0usize;
                if count > 1 {
                    let Some((first_sz, n)) = read_vint(&self.file[cur..end]) else {
                        return Ok(());
                    };
                    cur += n;
                    let Ok(sz0) = usize::try_from(first_sz) else {
                        return Ok(());
                    };
                    sizes[0] = sz0;
                    total = sz0;
                    let mut prev = first_sz;
                    for slot in &mut sizes[1..count - 1] {
                        let Some((delta, n)) = read_svint(&self.file[cur..end]) else {
                            return Ok(());
                        };
                        cur += n;
                        let Some(next_prev) = prev.checked_add_signed(delta) else {
                            return Ok(());
                        };
                        prev = next_prev;
                        let Ok(sz) = usize::try_from(prev) else {
                            return Ok(());
                        };
                        let Some(next_total) = total.checked_add(sz) else {
                            return Ok(());
                        };
                        total = next_total;
                        *slot = sz;
                    }
                }
                let remaining = end - cur;
                if total > remaining {
                    return Ok(());
                }
                sizes[count - 1] = remaining - total;
            }
            _ => return Ok(()),
        }

        if self.frames.len().saturating_add(count) > MAX_FRAMES {
            return Err(());
        }
        let mut frame_pos = cur;
        let mut alpha = alpha;
        for (i, &sz) in sizes[..count].iter().enumerate() {
            let frame_end = frame_pos + sz;
            let offset_ns = (i as i128).saturating_mul(self.track.default_duration as i128);
            let frame_ns = base_ns.saturating_add(offset_ns);
            self.push_frame(frame_ns, key, frame_pos..frame_end, alpha.take());
            frame_pos = frame_end;
        }
        Ok(())
    }

    fn push_frame(
        &mut self,
        frame_ns: i128,
        key: bool,
        data: Range<usize>,
        alpha: Option<Range<usize>>,
    ) {
        if frame_ns > self.max_frame_ns {
            self.max_frame_ns = frame_ns;
        }
        self.frames.push(Frame {
            at: ns_to_ms(frame_ns),
            key,
            data,
            alpha,
        });
    }
}

fn parse_block_additions(
    file: &[u8],
    start: usize,
    end: usize,
    depth: usize,
) -> Option<Range<usize>> {
    if depth >= MAX_DEPTH {
        return None;
    }
    let mut pos = start;
    while pos < end {
        let header = read_element_header(file, pos, end)?;
        let body_end = strict_body_end(header, end)?;
        if header.id == ID_BLOCK_MORE {
            if let Some(alpha) = parse_block_more(file, header.body_start, body_end, depth + 1) {
                return Some(alpha);
            }
        }
        pos = body_end;
    }
    None
}

fn parse_block_more(
    file: &[u8],
    start: usize,
    end: usize,
    depth: usize,
) -> Option<Range<usize>> {
    if depth >= MAX_DEPTH {
        return None;
    }
    // RFC 9559: BlockAddID defaults to 1 when omitted.
    let mut add_id: u64 = 1;
    let mut additional: Option<Range<usize>> = None;
    let mut pos = start;
    while pos < end {
        let header = read_element_header(file, pos, end)?;
        let body_end = strict_body_end(header, end)?;
        match header.id {
            ID_BLOCK_ADD_ID => {
                add_id = read_uint(&file[header.body_start..body_end])?;
            }
            ID_BLOCK_ADDITIONAL => {
                additional = Some(header.body_start..body_end);
            }
            _ => {}
        }
        pos = body_end;
    }
    if add_id == 1 { additional } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID_VOID: u32 = 0xEC;
    const ID_CRC32: u32 = 0xBF;

    fn encode_id(id: u32) -> Vec<u8> {
        if id <= 0xFF {
            vec![id as u8]
        } else if id <= 0xFFFF {
            vec![(id >> 8) as u8, id as u8]
        } else if id <= 0xFF_FFFF {
            vec![(id >> 16) as u8, (id >> 8) as u8, id as u8]
        } else {
            id.to_be_bytes().to_vec()
        }
    }

    fn encode_vint(val: u64, width: usize) -> Vec<u8> {
        assert!((1..=8).contains(&width));
        let marker = 1u64 << (7 * width);
        assert!(val < marker);
        let bytes = (marker | val).to_be_bytes();
        bytes[8 - width..].to_vec()
    }

    fn encode_size(len: usize) -> Vec<u8> {
        let val = len as u64;
        for width in 1..=8 {
            let max_known = (1u64 << (7 * width)) - 2;
            if val <= max_known {
                return encode_vint(val, width);
            }
        }
        unreachable!()
    }

    fn encode_track_vint(track: u64) -> Vec<u8> {
        for width in 1..=8 {
            let max_val = (1u64 << (7 * width)) - 2;
            if track <= max_val {
                return encode_vint(track, width);
            }
        }
        unreachable!()
    }

    fn encode_svint(delta: i64, width: usize) -> Vec<u8> {
        let shift = ((1u64 << (7 * width - 1)) - 1) as i64;
        encode_vint((delta + shift) as u64, width)
    }

    fn element(id: u32, body: &[u8]) -> Vec<u8> {
        let mut out = encode_id(id);
        out.extend_from_slice(&encode_size(body.len()));
        out.extend_from_slice(body);
        out
    }

    fn element_sized(id: u32, body: &[u8], size_width: usize) -> Vec<u8> {
        let mut out = encode_id(id);
        out.extend_from_slice(&encode_vint(body.len() as u64, size_width));
        out.extend_from_slice(body);
        out
    }

    fn element_unknown(id: u32, body: &[u8], size_width: usize) -> Vec<u8> {
        let mut out = encode_id(id);
        let unknown = (1u64 << (7 * size_width)) - 1;
        out.extend_from_slice(&encode_vint(unknown, size_width));
        out.extend_from_slice(body);
        out
    }

    fn uint_bytes(val: u64) -> Vec<u8> {
        if val == 0 {
            return vec![0];
        }
        let bytes = val.to_be_bytes();
        let first = bytes.iter().position(|&b| b != 0).unwrap();
        bytes[first..].to_vec()
    }

    fn concat(parts: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for p in parts {
            out.extend_from_slice(p);
        }
        out
    }

    fn ebml_header(doc_type: &[u8]) -> Vec<u8> {
        element(
            ID_EBML,
            &concat(&[
                element(ID_EBML_READ_VERSION, &[1]),
                element(ID_EBML_MAX_ID_LENGTH, &[4]),
                element(ID_EBML_MAX_SIZE_LENGTH, &[8]),
                element(ID_DOC_TYPE, doc_type),
            ]),
        )
    }

    fn video_track_entry(
        num: u64,
        codec: &[u8],
        w: u64,
        h: u64,
        alpha_mode: Option<u64>,
        default_duration: Option<u64>,
    ) -> Vec<u8> {
        let mut vid = vec![
            element(ID_PIXEL_WIDTH, &uint_bytes(w)),
            element(ID_PIXEL_HEIGHT, &uint_bytes(h)),
        ];
        if let Some(am) = alpha_mode {
            vid.push(element(ID_ALPHA_MODE, &uint_bytes(am)));
        }
        let mut entry = vec![
            element(ID_TRACK_NUMBER, &uint_bytes(num)),
            element(ID_TRACK_TYPE, &[1]),
            element(ID_CODEC_ID, codec),
            element(ID_VIDEO, &concat(&vid)),
        ];
        if let Some(dd) = default_duration {
            entry.push(element(ID_DEFAULT_DURATION, &uint_bytes(dd)));
        }
        element(ID_TRACK_ENTRY, &concat(&entry))
    }

    fn audio_track_entry(num: u64) -> Vec<u8> {
        element(
            ID_TRACK_ENTRY,
            &concat(&[
                element(ID_TRACK_NUMBER, &uint_bytes(num)),
                element(ID_TRACK_TYPE, &[2]),
                element(ID_CODEC_ID, b"A_OPUS"),
            ]),
        )
    }

    fn block_body(track: u64, rel_ts: i16, flags: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = encode_track_vint(track);
        out.extend_from_slice(&rel_ts.to_be_bytes());
        out.push(flags);
        out.extend_from_slice(payload);
        out
    }

    fn simple_block(track: u64, rel_ts: i16, key: bool, payload: &[u8]) -> Vec<u8> {
        let flags = if key { 0x80 } else { 0x00 };
        element(ID_SIMPLE_BLOCK, &block_body(track, rel_ts, flags, payload))
    }

    fn verify_invariants(file: &[u8], v: &Video) {
        assert!((1..=4096).contains(&v.width));
        assert!((1..=4096).contains(&v.height));
        assert!(!v.frames.is_empty());
        assert!(v.frames.len() <= MAX_FRAMES);
        for w in v.frames.windows(2) {
            assert!(w[0].at <= w[1].at);
        }
        for f in &v.frames {
            assert!(f.data.start <= f.data.end);
            assert!(f.data.end <= file.len());
            if let Some(a) = &f.alpha {
                assert!(a.start <= a.end);
                assert!(a.end <= file.len());
            }
        }
    }

    #[test]
    fn size_widths_and_doctypes() {
        for size_width in 1..=8 {
            let info = element_sized(
                ID_INFO,
                &element_sized(ID_TIMESTAMP_SCALE, &uint_bytes(1_000_000), size_width),
                size_width,
            );
            let tracks = element_sized(
                ID_TRACKS,
                &video_track_entry(1, b"V_VP8\0", 64, 32, None, Some(40_000_000)),
                size_width,
            );
            let cluster = element_sized(
                ID_CLUSTER,
                &concat(&[
                    element_sized(ID_TIMESTAMP, &[0], size_width),
                    element_sized(
                        ID_SIMPLE_BLOCK,
                        &block_body(1, 0, 0x80, b"vp8frame"),
                        size_width,
                    ),
                ]),
                size_width,
            );
            let file = concat(&[
                ebml_header(b"matroska\0\0"),
                element_sized(ID_SEGMENT, &concat(&[info, tracks, cluster]), size_width),
            ]);
            let v = read(&file).unwrap();
            assert_eq!(v.codec, Codec::Vp8);
            assert_eq!(v.width, 64);
            assert_eq!(v.height, 32);
            assert!(!v.alpha);
            assert_eq!(v.duration, 40);
            assert_eq!(v.frames.len(), 1);
            assert_eq!(&file[v.frames[0].data.clone()], b"vp8frame");
            assert!(v.frames[0].key);
        }

        let bad_doc = concat(&[
            ebml_header(b"other"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(ID_TRACKS, &video_track_entry(1, b"V_VP9", 64, 64, None, None)),
                    element(ID_CLUSTER, &simple_block(1, 0, true, b"x")),
                ]),
            ),
        ]);
        assert!(read(&bad_doc).is_none());
        assert!(read(b"not ebml at all").is_none());
        assert!(read(&[]).is_none());
    }

    #[test]
    fn timestamps_durations_and_tracks() {
        // Non-default TimestampScale (500_000 ns = 0.5 ms), 4-byte float Duration, multi-byte TrackNumber.
        let info_f32 = element(
            ID_INFO,
            &concat(&[
                element(ID_TIMESTAMP_SCALE, &uint_bytes(500_000)),
                element(ID_DURATION, &250.0f32.to_be_bytes()),
            ]),
        );
        let tracks = element(
            ID_TRACKS,
            &concat(&[
                audio_track_entry(1),
                video_track_entry(200, b"V_VP9", 512, 512, Some(1), Some(33_333_333)),
                video_track_entry(201, b"V_VP8", 128, 128, None, None),
            ]),
        );
        let cluster = element(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &uint_bytes(100)),
                simple_block(1, 0, true, b"audio"),
                simple_block(201, 0, true, b"second-video"),
                simple_block(200, 10, false, b"f1"),
                simple_block(200, -20, true, b"f0"),
            ]),
        );
        let file = concat(&[
            ebml_header(b"webm"),
            element(ID_SEGMENT, &concat(&[info_f32, tracks.clone(), cluster.clone()])),
        ]);
        let v = read(&file).unwrap();
        assert_eq!(v.codec, Codec::Vp9);
        assert_eq!(v.width, 512);
        assert_eq!(v.height, 512);
        assert!(v.alpha);
        assert_eq!(v.duration, 125);
        assert_eq!(v.frames.len(), 2);
        assert_eq!(v.frames[0].at, 40);
        assert!(v.frames[0].key);
        assert_eq!(&file[v.frames[0].data.clone()], b"f0");
        assert_eq!(v.frames[1].at, 55);
        assert!(!v.frames[1].key);
        assert_eq!(&file[v.frames[1].data.clone()], b"f1");

        // 8-byte float Duration.
        let info_f64 = element(
            ID_INFO,
            &concat(&[
                element(ID_TIMESTAMP_SCALE, &uint_bytes(500_000)),
                element(ID_DURATION, &300.0f64.to_be_bytes()),
            ]),
        );
        let file_f64 = concat(&[
            ebml_header(b"webm"),
            element(ID_SEGMENT, &concat(&[info_f64, tracks.clone(), cluster.clone()])),
        ]);
        assert_eq!(read(&file_f64).unwrap().duration, 150);

        // 0-byte Duration (0.0) falls back to last frame + DefaultDuration; TimestampScale = 0 is rejected.
        let info_zero_dur = element(
            ID_INFO,
            &concat(&[
                element(ID_TIMESTAMP_SCALE, &uint_bytes(500_000)),
                element(ID_DURATION, &[]),
            ]),
        );
        let file_zero_dur = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[info_zero_dur, tracks.clone(), cluster.clone()]),
            ),
        ]);
        // Last frame at 55ms (55_000_000 ns) + DefaultDuration 33_333_333 ns = 88_333_333 ns -> 88ms.
        assert_eq!(read(&file_zero_dur).unwrap().duration, 88);

        let info_zero_scale = element(ID_INFO, &element(ID_TIMESTAMP_SCALE, &[0]));
        let file_zero_scale = concat(&[
            ebml_header(b"webm"),
            element(ID_SEGMENT, &concat(&[info_zero_scale, tracks, cluster])),
        ]);
        assert!(read(&file_zero_scale).is_none());

        // Negative final timestamp clamps to 0.
        let neg_file = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(ID_TRACKS, &video_track_entry(1, b"V_VP8", 16, 16, None, None)),
                    element(
                        ID_CLUSTER,
                        &concat(&[
                            element(ID_TIMESTAMP, &[0]),
                            simple_block(1, -10, true, b"pre"),
                        ]),
                    ),
                ]),
            ),
        ]);
        let neg_v = read(&neg_file).unwrap();
        assert_eq!(neg_v.frames[0].at, 0);

        // First video track has unsupported codec: must return None even if second is VP9.
        let bad_first = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(
                        ID_TRACKS,
                        &concat(&[
                            video_track_entry(1, b"V_AV1", 64, 64, None, None),
                            video_track_entry(2, b"V_VP9", 64, 64, None, None),
                        ]),
                    ),
                    element(ID_CLUSTER, &simple_block(2, 0, true, b"frame")),
                ]),
            ),
        ]);
        assert!(read(&bad_first).is_none());
    }

    #[test]
    fn block_group_alpha_and_references() {
        let bg_default_add_id = element(
            ID_BLOCK_GROUP,
            &concat(&[
                element(ID_BLOCK, &block_body(1, 0, 0, b"color0")),
                element(
                    ID_BLOCK_ADDITIONS,
                    &element(ID_BLOCK_MORE, &element(ID_BLOCK_ADDITIONAL, b"alpha0")),
                ),
            ]),
        );
        let bg_ref_and_multi_more = element(
            ID_BLOCK_GROUP,
            &concat(&[
                element(ID_REFERENCE_BLOCK, &(-40i16).to_be_bytes()),
                element(
                    ID_BLOCK_ADDITIONS,
                    &concat(&[
                        element(
                            ID_BLOCK_MORE,
                            &concat(&[
                                element(ID_BLOCK_ADD_ID, &[2]),
                                element(ID_BLOCK_ADDITIONAL, b"other"),
                            ]),
                        ),
                        element(
                            ID_BLOCK_MORE,
                            &concat(&[
                                element(ID_BLOCK_ADDITIONAL, b"alpha1"),
                                element(ID_BLOCK_ADD_ID, &[1]),
                            ]),
                        ),
                    ]),
                ),
                element(ID_BLOCK, &block_body(1, 40, 0, b"color1")),
            ]),
        );
        let bg_only_id2 = element(
            ID_BLOCK_GROUP,
            &concat(&[
                element(ID_BLOCK, &block_body(1, 80, 0, b"color2")),
                element(
                    ID_BLOCK_ADDITIONS,
                    &element(
                        ID_BLOCK_MORE,
                        &concat(&[
                            element(ID_BLOCK_ADD_ID, &[2]),
                            element(ID_BLOCK_ADDITIONAL, b"not-alpha"),
                        ]),
                    ),
                ),
            ]),
        );

        let file = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(
                        ID_TRACKS,
                        &video_track_entry(1, b"V_VP9", 256, 256, Some(1), Some(40_000_000)),
                    ),
                    element(
                        ID_CLUSTER,
                        &concat(&[
                            element(ID_TIMESTAMP, &[0]),
                            bg_default_add_id,
                            bg_ref_and_multi_more,
                            bg_only_id2,
                        ]),
                    ),
                ]),
            ),
        ]);

        let v = read(&file).unwrap();
        assert!(v.alpha);
        assert_eq!(v.duration, 120);
        assert_eq!(v.frames.len(), 3);

        assert_eq!(v.frames[0].at, 0);
        assert!(v.frames[0].key);
        assert_eq!(&file[v.frames[0].data.clone()], b"color0");
        assert_eq!(&file[v.frames[0].alpha.clone().unwrap()], b"alpha0");

        assert_eq!(v.frames[1].at, 40);
        assert!(!v.frames[1].key);
        assert_eq!(&file[v.frames[1].data.clone()], b"color1");
        assert_eq!(&file[v.frames[1].alpha.clone().unwrap()], b"alpha1");

        assert_eq!(v.frames[2].at, 80);
        assert!(v.frames[2].key);
        assert_eq!(&file[v.frames[2].data.clone()], b"color2");
        assert!(v.frames[2].alpha.is_none());
    }

    #[test]
    fn lacing_xiph_ebml_and_fixed() {
        // Xiph lace: 3 frames of lengths 255, 300, 5.
        let x0 = vec![0x11u8; 255];
        let x1 = vec![0x22u8; 300];
        let x2 = vec![0x33u8; 5];
        let mut xiph_payload = vec![2u8, 255, 0, 255, 45];
        xiph_payload.extend_from_slice(&x0);
        xiph_payload.extend_from_slice(&x1);
        xiph_payload.extend_from_slice(&x2);
        let xiph_block = element(
            ID_SIMPLE_BLOCK,
            &block_body(1, 0, 0x80 | 0x02, &xiph_payload),
        );

        // EBML lace: 4 frames of lengths 800, 500 (-300 in 2B), 520 (+20 in 1B), 1000.
        let e0 = vec![0x44u8; 800];
        let e1 = vec![0x55u8; 500];
        let e2 = vec![0x66u8; 520];
        let e3 = vec![0x77u8; 1000];
        let mut ebml_payload = vec![3u8];
        ebml_payload.extend_from_slice(&encode_vint(800, 2));
        ebml_payload.extend_from_slice(&encode_svint(-300, 2));
        ebml_payload.extend_from_slice(&encode_svint(20, 1));
        ebml_payload.extend_from_slice(&e0);
        ebml_payload.extend_from_slice(&e1);
        ebml_payload.extend_from_slice(&e2);
        ebml_payload.extend_from_slice(&e3);
        let ebml_block = element(
            ID_SIMPLE_BLOCK,
            &block_body(1, 100, 0x06, &ebml_payload),
        );

        // Fixed-size lace: 3 frames of 4 bytes each, plus one malformed indivisible fixed lace.
        let mut fixed_payload = vec![2u8];
        fixed_payload.extend_from_slice(b"AAAA");
        fixed_payload.extend_from_slice(b"BBBB");
        fixed_payload.extend_from_slice(b"CCCC");
        let fixed_block = element(
            ID_SIMPLE_BLOCK,
            &block_body(1, 200, 0x04, &fixed_payload),
        );
        let bad_fixed = element(
            ID_SIMPLE_BLOCK,
            &block_body(1, 300, 0x04, &[2u8, 1, 2, 3, 4, 5]),
        );

        let file = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(
                        ID_TRACKS,
                        &video_track_entry(1, b"V_VP8", 100, 100, None, Some(25_000_000)),
                    ),
                    element(
                        ID_CLUSTER,
                        &concat(&[
                            element(ID_TIMESTAMP, &[0]),
                            xiph_block,
                            ebml_block,
                            fixed_block,
                            bad_fixed,
                        ]),
                    ),
                ]),
            ),
        ]);

        let v = read(&file).unwrap();
        assert_eq!(v.frames.len(), 10);
        assert_eq!(v.duration, 275);

        let expected_times = [0, 25, 50, 100, 125, 150, 175, 200, 225, 250];
        let expected_data: [&[u8]; 10] = [
            &x0, &x1, &x2, &e0, &e1, &e2, &e3, b"AAAA", b"BBBB", b"CCCC",
        ];
        for i in 0..10 {
            assert_eq!(v.frames[i].at, expected_times[i]);
            assert_eq!(v.frames[i].key, i < 3);
            assert_eq!(&file[v.frames[i].data.clone()], expected_data[i]);
        }
    }

    #[test]
    fn unknown_sizes_skipped_elements_and_late_info() {
        let c1 = element_unknown(
            ID_CLUSTER,
            &concat(&[
                element(ID_VOID, &[0u8; 7]),
                element(ID_CRC32, &[1, 2, 3, 4]),
                element(0x4444, b"unknown-child"),
                element(ID_TIMESTAMP, &[0]),
                simple_block(1, 10, true, b"c1"),
            ]),
            8,
        );
        let c2 = element_unknown(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &[100]),
                simple_block(1, 20, false, b"c2"),
            ]),
            1,
        );
        // Info placed after unknown-size Clusters to verify unknown-size boundaries and pass 1.
        let late_info = element(
            ID_INFO,
            &concat(&[
                element(ID_VOID, &[0; 3]),
                element(ID_TIMESTAMP_SCALE, &uint_bytes(2_000_000)),
                element(ID_DURATION, &200.0f64.to_be_bytes()),
            ]),
        );
        let seg_body = concat(&[
            element(ID_VOID, &[0; 5]),
            element(ID_CRC32, &[9, 8, 7, 6]),
            element(ID_SEEK_HEAD, b"seek"),
            element(ID_TRACKS, &video_track_entry(1, b"V_VP9", 16, 16, None, None)),
            c1,
            c2,
            element(ID_CUES, b"cues-data"),
            element(ID_TAGS, b"tags-data"),
            element(0x1234_5678, b"unknown-l1"),
            late_info,
        ]);
        // Append a second EBML document after the unknown-size Segment; it must terminate Segment.
        let file = concat(&[
            ebml_header(b"webm"),
            element(ID_VOID, &[0; 2]),
            element_unknown(ID_SEGMENT, &seg_body, 8),
            ebml_header(b"webm"),
        ]);

        let v = read(&file).unwrap();
        assert_eq!(v.duration, 400);
        assert_eq!(v.frames.len(), 2);
        assert_eq!(v.frames[0].at, 20);
        assert_eq!(&file[v.frames[0].data.clone()], b"c1");
        assert_eq!(v.frames[1].at, 240);
        assert_eq!(&file[v.frames[1].data.clone()], b"c2");
    }

    #[test]
    fn truncated_last_cluster_keeps_prior_frames() {
        let c1 = element(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &[0]),
                simple_block(1, 0, true, b"frame-0"),
            ]),
        );
        let c2_full = element(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &[50]),
                simple_block(1, 0, false, b"frame-1"),
                simple_block(1, 50, false, b"frame-2-truncated"),
            ]),
        );
        let full = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(ID_TRACKS, &video_track_entry(1, b"V_VP9", 32, 32, None, None)),
                    c1,
                    c2_full,
                ]),
            ),
        ]);

        let truncated = &full[..full.len() - 5];
        let v = read(truncated).unwrap();
        assert_eq!(v.frames.len(), 2);
        assert_eq!(&truncated[v.frames[0].data.clone()], b"frame-0");
        assert_eq!(&truncated[v.frames[1].data.clone()], b"frame-1");
        verify_invariants(truncated, &v);
    }

    #[test]
    fn sorting_stability_and_limits() {
        let cluster = element(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &[0]),
                simple_block(1, 30, false, b"t30-a"),
                simple_block(1, 10, true, b"t10-a"),
                simple_block(1, 30, false, b"t30-b"),
                simple_block(1, 10, false, b"t10-b"),
            ]),
        );
        let sorted_file = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(ID_TRACKS, &video_track_entry(1, b"V_VP9", 1, 4096, None, None)),
                    cluster,
                ]),
            ),
        ]);
        let v = read(&sorted_file).unwrap();
        assert_eq!(v.width, 1);
        assert_eq!(v.height, 4096);
        let payloads: Vec<&[u8]> = v
            .frames
            .iter()
            .map(|f| &sorted_file[f.data.clone()])
            .collect();
        assert_eq!(
            payloads,
            vec![&b"t10-a"[..], &b"t10-b"[..], &b"t30-a"[..], &b"t30-b"[..]]
        );

        // Dimension limits: 0 and 4097 rejected.
        for (w, h) in [(0, 64), (64, 0), (4097, 64), (64, 4097)] {
            let f = concat(&[
                ebml_header(b"webm"),
                element(
                    ID_SEGMENT,
                    &concat(&[
                        element(ID_TRACKS, &video_track_entry(1, b"V_VP9", w, h, None, None)),
                        element(ID_CLUSTER, &simple_block(1, 0, true, b"x")),
                    ]),
                ),
            ]);
            assert!(read(&f).is_none());
        }

        // Empty frames rejected.
        let no_frames = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &element(ID_TRACKS, &video_track_entry(1, b"V_VP9", 64, 64, None, None)),
            ),
        ]);
        assert!(read(&no_frames).is_none());

        // Frame count limit: 20_000 allowed, 20_001 rejected.
        let mut lace_payload = vec![249u8];
        lace_payload.extend_from_slice(&[0xAAu8; 250]);
        let block_250 = element(
            ID_SIMPLE_BLOCK,
            &block_body(1, 0, 0x80 | 0x04, &lace_payload),
        );
        let mut blocks_20k = vec![element(ID_TIMESTAMP, &[0])];
        for _ in 0..80 {
            blocks_20k.push(block_250.clone());
        }
        let tracks = element(ID_TRACKS, &video_track_entry(1, b"V_VP8", 32, 32, None, None));
        let file_20k = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[tracks.clone(), element(ID_CLUSTER, &concat(&blocks_20k))]),
            ),
        ]);
        assert_eq!(read(&file_20k).unwrap().frames.len(), 20_000);

        blocks_20k.push(simple_block(1, 1, false, b"extra"));
        let file_20001 = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[tracks, element(ID_CLUSTER, &concat(&blocks_20k))]),
            ),
        ]);
        assert!(read(&file_20001).is_none());
    }

    #[test]
    fn hostile_truncations_and_single_byte_mutations() {
        let mut xiph = vec![1u8, 3];
        xiph.extend_from_slice(b"abcde");
        let mut ebml_lace = vec![1u8];
        ebml_lace.extend_from_slice(&encode_vint(2, 1));
        ebml_lace.extend_from_slice(b"xyzw");
        let mut fixed = vec![1u8];
        fixed.extend_from_slice(b"1234");

        let c1 = element(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &[0]),
                simple_block(1, 0, true, b"k0"),
                element(ID_SIMPLE_BLOCK, &block_body(1, 20, 0x02, &xiph)),
                element(ID_SIMPLE_BLOCK, &block_body(1, 60, 0x06, &ebml_lace)),
                element(ID_SIMPLE_BLOCK, &block_body(1, 100, 0x04, &fixed)),
            ]),
        );
        let c2 = element_unknown(
            ID_CLUSTER,
            &concat(&[
                element(ID_TIMESTAMP, &uint_bytes(140)),
                element(
                    ID_BLOCK_GROUP,
                    &concat(&[
                        element(ID_BLOCK, &block_body(1, 0, 0, b"rgb")),
                        element(
                            ID_BLOCK_ADDITIONS,
                            &element(ID_BLOCK_MORE, &element(ID_BLOCK_ADDITIONAL, b"alp")),
                        ),
                        element(ID_REFERENCE_BLOCK, &(-20i16).to_be_bytes()),
                    ]),
                ),
            ]),
            1,
        );
        let good = concat(&[
            ebml_header(b"webm"),
            element(
                ID_SEGMENT,
                &concat(&[
                    element(ID_VOID, &[0; 4]),
                    element(ID_CRC32, &[1, 2, 3, 4]),
                    element(
                        ID_INFO,
                        &concat(&[
                            element(ID_TIMESTAMP_SCALE, &uint_bytes(1_000_000)),
                            element(ID_DURATION, &160.0f32.to_be_bytes()),
                        ]),
                    ),
                    element(
                        ID_TRACKS,
                        &concat(&[
                            audio_track_entry(2),
                            video_track_entry(1, b"V_VP9", 512, 512, Some(1), Some(20_000_000)),
                        ]),
                    ),
                    c1,
                    c2,
                    element(ID_CUES, &[0; 6]),
                    element(ID_TAGS, &[0; 6]),
                ]),
            ),
        ]);

        let parsed = read(&good).unwrap();
        assert_eq!(parsed.frames.len(), 8);
        verify_invariants(&good, &parsed);

        for len in 0..=good.len() {
            let prefix = &good[..len];
            if let Some(v) = read(prefix) {
                verify_invariants(prefix, &v);
            }
        }

        let mut mutated = good.clone();
        for i in 0..good.len() {
            let orig = good[i];
            for &rep in &[0x00u8, 0x7F, 0xFF] {
                mutated[i] = rep;
                if let Some(v) = read(&mutated) {
                    verify_invariants(&mutated, &v);
                }
            }
            mutated[i] = orig;
        }
    }
}

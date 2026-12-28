use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const HEADER: &str = "unix_ms,video_decoders,gpu_decoders,gpu_device_leases,gpu_frames_in_app,decoder_pools,fixed_pool_slots,estimated_gpu_bytes";
const TAIL_BYTES: u64 = 4096;

#[derive(Debug, PartialEq, Eq)]
pub struct Sample {
    pub unix_ms: u64,
    pub video_decoders: u64,
    pub gpu_decoders: u64,
    pub gpu_device_leases: u64,
    pub gpu_frames_in_app: u64,
    pub decoder_pools: u64,
    pub fixed_pool_slots: u64,
    pub estimated_gpu_bytes: u64,
}

fn latest(mut input: impl BufRead + Seek) -> io::Result<Option<Sample>> {
    let mut header = String::new();
    input.by_ref().take(512).read_line(&mut header)?;
    if !header.ends_with('\n') {
        return Ok(None);
    }
    if header.trim_end() != HEADER {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Unknown media capture format"));
    }
    let data_start = input.stream_position()?;
    let end = input.seek(SeekFrom::End(0))?;
    let offset = data_start.max(end.saturating_sub(TAIL_BYTES));
    input.seek(SeekFrom::Start(offset))?;
    let mut tail = String::new();
    input.take(end.saturating_sub(offset)).read_to_string(&mut tail)?;
    let rows = if offset == data_start {
        tail.as_str()
    } else {
        tail.split_once('\n').map_or("", |(_, rows)| rows)
    };
    let Some((complete, _)) = rows.rsplit_once('\n') else {
        return Ok(None);
    };
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid media sample");
    let mut values = complete
        .lines()
        .next_back()
        .ok_or_else(invalid)?
        .trim_end_matches('\r')
        .split(',');
    let mut next = || values.next().and_then(|field| field.parse::<u64>().ok()).ok_or_else(invalid);
    let sample = Sample {
        unix_ms: next()?,
        video_decoders: next()?,
        gpu_decoders: next()?,
        gpu_device_leases: next()?,
        gpu_frames_in_app: next()?,
        decoder_pools: next()?,
        fixed_pool_slots: next()?,
        estimated_gpu_bytes: next()?,
    };
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(Some(sample))
}

pub fn read_latest(path: &Path) -> io::Result<Option<Sample>> {
    match File::open(path) {
        Ok(file) => latest(BufReader::new(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn ignores_an_incomplete_last_sample() {
        let capture = format!("{HEADER}\r\n1000,4,2,1,1,2,24,67108864\r\n2000,3,");
        let sample = latest(Cursor::new(capture)).unwrap().unwrap();
        assert_eq!(sample.unix_ms, 1000);
        assert_eq!(sample.gpu_decoders, 2);
        assert_eq!(sample.fixed_pool_slots, 24);
    }

    #[test]
    fn reads_latest_sample_in_long_capture() {
        let mut capture = format!("{HEADER}\n");
        capture.push_str(&"1000,2,1,1,2,1,24,33554432\n".repeat(300));
        capture.push_str("2000,0,0,0,0,0,0,0\n");
        let sample = latest(Cursor::new(capture)).unwrap().unwrap();
        assert_eq!(sample.unix_ms, 2000);
        assert_eq!(sample.video_decoders, 0);
    }
}

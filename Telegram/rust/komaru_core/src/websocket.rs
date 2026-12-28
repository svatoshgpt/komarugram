//! The client side of the WebSocket protocol, RFC 6455.

use sha1_smol::Sha1;

const MAX_PAYLOAD: u64 = 4 * 1024 * 1024;
const MAX_RESPONSE: usize = 8 * 1024;
const END: &[u8] = b"\r\n\r\n";
const GUID: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

fn base64(data: &[u8]) -> Vec<u8> {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = Vec::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let bits = part.iter().fold(0, |bits, byte| bits << 8 | u32::from(*byte)) << (24 - part.len() * 8);
        for i in 0..4 {
            result.push(if i <= part.len() {
                LETTERS[(bits >> (18 - i * 6)) as usize & 63]
            } else {
                b'='
            });
        }
    }
    result
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step<T> {
    More,
    Bad,
    Done(T),
}

/// Checks the answer to the upgrade request and gives its size.
pub fn upgrade(data: &[u8], key: &[u8]) -> Step<usize> {
    let Some(end) = data.windows(END.len()).position(|part| part == END) else {
        return if data.len() < MAX_RESPONSE { Step::More } else { Step::Bad };
    };
    let mut lines = data[..end].split(|byte| *byte == b'\n').map(<[u8]>::trim_ascii);
    let status = lines.next().unwrap_or_default();
    if !status.windows(4).any(|part| part == b" 101") {
        return Step::Bad;
    }
    let accept = lines.find_map(|line| {
        let colon = line.iter().position(|byte| *byte == b':')?;
        let name = line[..colon].trim_ascii();
        name.eq_ignore_ascii_case(b"sec-websocket-accept").then(|| line[colon + 1..].trim_ascii())
    });
    let mut hash = Sha1::new();
    hash.update(key);
    hash.update(GUID);
    if accept == Some(&base64(&hash.digest().bytes())) {
        Step::Done(end + END.len())
    } else {
        Step::Bad
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub opcode: u8,
    pub start: usize,
    pub size: usize,
}

/// The first frame of the data, its payload is unmasked in place.
pub fn next(data: &mut [u8]) -> Step<Frame> {
    let [first, second, rest @ ..] = &*data else {
        return Step::More;
    };
    let (opcode, masked) = (first & 0x0f, second & 0x80 != 0);
    let (mut start, size) = match second & 0x7f {
        126 => match rest.first_chunk() {
            Some(size) => (4, u64::from(u16::from_be_bytes(*size))),
            None => return Step::More,
        },
        127 => match rest.first_chunk() {
            Some(size) => (10, u64::from_be_bytes(*size)),
            None => return Step::More,
        },
        size => (2, u64::from(size)),
    };
    if size > MAX_PAYLOAD {
        return Step::Bad;
    }
    let size = size as usize;
    start += if masked { 4 } else { 0 };
    if data.len() < start + size {
        return Step::More;
    }
    if masked {
        let (header, payload) = data.split_at_mut(start);
        let mask = &header[start - 4..];
        payload[..size].iter_mut().zip(mask.iter().cycle()).for_each(|(byte, mask)| *byte ^= mask);
    }
    Step::Done(Frame { opcode, start, size })
}

pub fn frame(payload: &[u8], opcode: u8, mask: &[u8; 4]) -> Vec<u8> {
    let mut result = Vec::with_capacity(payload.len() + 14);
    result.push(0x80 | opcode);
    match payload.len() {
        size @ 0..126 => result.push(0x80 | size as u8),
        size @ 126..=0xffff => {
            result.push(0x80 | 126);
            result.extend((size as u16).to_be_bytes());
        }
        size => {
            result.push(0x80 | 127);
            result.extend((size as u64).to_be_bytes());
        }
    }
    result.extend(mask);
    result.extend(payload.iter().zip(mask.iter().cycle()).map(|(byte, mask)| byte ^ mask));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades() {
        // The example from RFC 6455.
        let key = b"dGhlIHNhbXBsZSBub25jZQ==";
        let good = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
            sec-websocket-ACCEPT:  s3pPLMBiTxaQ9kYGzzhZRbK+xOo= \r\n\r\nrest";
        assert_eq!(upgrade(good, key), Step::Done(good.len() - 4));
        assert_eq!(upgrade(&good[..good.len() - 5], key), Step::More);
        assert_eq!(upgrade(good, b"other"), Step::Bad);
        assert_eq!(upgrade(b"HTTP/1.1 101 X\r\n\r\n", key), Step::Bad);
        assert_eq!(upgrade(b"HTTP/1.1 200 OK\r\n\r\n", key), Step::Bad);
        assert_eq!(upgrade(&[b'a'; MAX_RESPONSE], key), Step::Bad);
        for (data, text) in [(&b""[..], &b""[..]), (b"f", b"Zg=="), (b"fo", b"Zm8="), (b"foo", b"Zm9v")] {
            assert_eq!(base64(data), text);
        }
    }

    #[test]
    fn frames_come_back() {
        for size in [0, 1, 125, 126, 0xffff, 0x10000] {
            let source: Vec<u8> = (0..size).map(|i| i as u8).collect();
            let mut data = frame(&source, 2, &[1, 2, 3, 4]);
            for cut in [0, 1, 2, 5, data.len() - 1] {
                assert_eq!(next(&mut data[..cut].to_vec()), Step::More);
            }
            let start = data.len() - size;
            assert_eq!(next(&mut data), Step::Done(Frame { opcode: 2, start, size }));
            assert_eq!(data[start..], source);
        }
        assert_eq!(next(&mut [0x89, 1, 7, 9]), Step::Done(Frame { opcode: 9, start: 2, size: 1 }));
        assert_eq!(next(&mut [0x82, 127, 0, 0, 0, 0, 0, 0x40, 0, 1]), Step::Bad);
    }
}

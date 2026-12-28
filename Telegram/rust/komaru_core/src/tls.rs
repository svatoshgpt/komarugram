//! The TLS look of the connection to an MTProto proxy with an 0xEE secret:
//! the Client Hello, the check of the Server Hello and the records.

use std::ffi::CStr;

use hmac::{Hmac, Mac};
use sha2::Sha256;

pub type PublicKey = [u8; 32];
pub type Random<'a> = &'a mut dyn FnMut(&mut [u8]);

const HELLO_LIMIT: usize = 2048;
const SERVER_HELLO_LIMIT: usize = 65536;
const DIGEST: usize = 32;
const CLIENT_DIGEST: usize = 11;
const SERVER_DIGEST: usize = 11;
const RECORD: [u8; 3] = [0x17, 3, 3];
const RECORD_HEADER: usize = 5;
const RECORD_LIMIT: usize = 2878;
const SERVER_PART1: [u8; 3] = [0x16, 3, 3];
const CHANGE_CIPHER: [u8; 6] = [0x14, 3, 3, 0, 1, 1];

fn greases(random: Random) -> [u8; 8] {
    let mut result = [0; 8];
    random(&mut result);
    for byte in &mut result {
        *byte = (*byte & 0xf0) + 0x0a;
    }
    for pair in result.chunks_exact_mut(2) {
        if pair[0] == pair[1] {
            pair[1] ^= 0x10;
        }
    }
    result
}

fn sized(parts: &[&[u8]]) -> Vec<u8> {
    let size: usize = parts.iter().map(|part| part.len()).sum();
    let mut result = (size as u16).to_be_bytes().to_vec();
    parts.iter().for_each(|part| result.extend_from_slice(part));
    result
}

fn shuffle<T>(list: &mut [T], random: Random) {
    for i in (1..list.len()).rev() {
        let mut bytes = [0; 4];
        random(&mut bytes);
        list.swap(i, u32::from_le_bytes(bytes) as usize % (i + 1));
    }
}

/// What an ML-KEM-768 public key looks like.
fn kem_key(random: Random) -> Vec<u8> {
    const ELEMENTS: usize = 384;
    let mut source = vec![0; ELEMENTS * 8];
    random(&mut source);
    let mut result = Vec::with_capacity(ELEMENTS * 3 + 32);
    for pair in source.chunks_exact(8) {
        let word = |i: usize| {
            u32::from_le_bytes([pair[i], pair[i + 1], pair[i + 2], pair[i + 3]]) % 3329
        };
        let (a, b) = (word(0), word(4));
        result.extend([a as u8, ((a >> 8) + ((b & 15) << 4)) as u8, (b >> 4) as u8]);
    }
    let mut rest = [0; 32];
    random(&mut rest);
    result.extend(rest);
    result
}

fn extensions(
    domain: &[u8],
    greases: &[u8; 8],
    keys: &[PublicKey; 3],
    random: Random,
) -> Vec<u8> {
    let grease = |i: usize| [greases[i]; 2];
    let mut ech_id = [0; 1];
    random(&mut ech_id);
    let mut size = [0; 1];
    random(&mut size);
    let mut ech = vec![0; [144, 176, 208, 240][usize::from(size[0] % 4)]];
    random(&mut ech);

    let host = sized(&[&[0], &sized(&[domain])]);
    let mut list = [
        [&[0, 0][..], &sized(&[&host])].concat(),
        b"\x00\x05\x00\x05\x01\x00\x00\x00\x00".to_vec(),
        [&b"\x00\x0a\x00\x0c\x00\x0a"[..], &grease(4), b"\x11\xec\x00\x1d\x00\x17\x00\x18"].concat(),
        b"\x00\x0b\x00\x02\x01\x00".to_vec(),
        b"\x00\x0d\x00\x18\x00\x16\x09\x04\x09\x05\x09\x06\x04\x03\
          \x08\x04\x04\x01\x05\x03\x08\x05\x05\x01\x08\x06\x06\x01"
            .to_vec(),
        b"\x00\x10\x00\x0e\x00\x0c\x02h2\x08http/1.1".to_vec(),
        b"\x00\x12\x00\x00".to_vec(),
        b"\x00\x17\x00\x00".to_vec(),
        b"\x00\x1b\x00\x03\x02\x00\x02".to_vec(),
        b"\x00\x23\x00\x00".to_vec(),
        [&b"\x00\x2b\x00\x07\x06"[..], &grease(6), b"\x03\x04\x03\x03"].concat(),
        b"\x00\x2d\x00\x02\x01\x01".to_vec(),
        [
            &b"\x00\x33\x04\xef\x04\xed"[..],
            &grease(4),
            b"\x00\x01\x00\x11\xec\x04\xc0",
            &kem_key(random),
            &keys[0],
            b"\x00\x1d\x00\x20",
            &keys[1],
        ]
        .concat(),
        b"\x44\xcd\x00\x05\x00\x03\x02h2".to_vec(),
        [
            &b"\xfe\x0d"[..],
            &sized(&[
                b"\x00\x00\x01\x00\x01",
                &ech_id,
                b"\x00\x20",
                &keys[2],
                &sized(&[&ech]),
            ]),
        ]
        .concat(),
        b"\xff\x01\x00\x01\x00".to_vec(),
    ];
    shuffle(&mut list, random);
    // The key share alone is longer than what Chrome pads a hello to.
    sized(&[&grease(2), &[0, 0], &list.concat(), &grease(3), &[0, 1, 0]])
}

fn digest(key: &[u8], parts: &[&[u8]]) -> Hmac<Sha256> {
    let mut hmac = Hmac::<Sha256>::new_from_slice(key).expect("any key size is fine");
    parts.iter().for_each(|part| hmac.update(part));
    hmac
}

fn client_hello(
    domain: &[u8],
    key: &[u8],
    keys: &[PublicKey; 3],
    now: i32,
    random: Random,
) -> Option<Vec<u8>> {
    if domain.is_empty() || domain.len() > HELLO_LIMIT {
        return None;
    }
    let greases = greases(random);
    let mut session = [0; 32];
    random(&mut session);
    let hello = sized(&[
        &[3, 3],
        &[0; DIGEST],
        &[0x20],
        &session,
        &[0, 0x20],
        &[greases[0]; 2],
        b"\x13\x01\x13\x02\x13\x03\xc0\x2b\xc0\x2f\xc0\x2c\xc0\x30\xcc\xa9\
          \xcc\xa8\xc0\x13\xc0\x14\x00\x9c\x00\x9d\x00\x2f\x00\x35\x01\x00",
        &extensions(domain, &greases, keys, random),
    ]);
    let mut result = [&[0x16, 3, 1][..], &sized(&[&[1, 0], &hello])].concat();
    if result.len() > HELLO_LIMIT {
        return None;
    }
    let mut sign: [u8; DIGEST] = digest(key, &[&result]).finalize().into_bytes().into();
    for (byte, time) in sign[DIGEST - 4..].iter_mut().zip(now.to_le_bytes()) {
        *byte ^= time;
    }
    result[CLIENT_DIGEST..CLIENT_DIGEST + DIGEST].copy_from_slice(&sign);
    Some(result)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Fed {
    Waiting,
    /// The Server Hello has just ended.
    Connected,
    Ready,
}

pub struct Stream {
    key: [u8; 16],
    ready: bool,
    /// Starts with the digest of the Client Hello until the server answers.
    incoming: Vec<u8>,
    offset: usize,
    left: usize,
}

impl Stream {
    /// The stream and the Client Hello to send.
    pub fn new(
        secret: &[u8],
        keys: &[PublicKey; 3],
        now: i32,
        random: Random,
    ) -> Option<(Stream, Vec<u8>)> {
        if secret.len() < 21 || secret[0] != 0xee {
            return None;
        }
        let key: [u8; 16] = secret[1..17].try_into().ok()?;
        let hello = client_hello(&secret[17..], &key, keys, now, random)?;
        let incoming = hello[CLIENT_DIGEST..CLIENT_DIGEST + DIGEST].to_vec();
        Some((Stream { key, ready: false, incoming, offset: 0, left: 0 }, hello))
    }

    pub fn feed(&mut self, data: &[u8]) -> Result<Fed, &'static CStr> {
        self.incoming.drain(..self.offset);
        self.offset = 0;
        self.incoming.extend_from_slice(data);
        if self.ready {
            self.next_record()?;
            return Ok(Fed::Ready);
        }
        let Some(size) = self.server_hello()? else {
            return Ok(Fed::Waiting);
        };
        self.offset = size;
        self.ready = true;
        Ok(Fed::Connected)
    }

    fn server_hello(&self) -> Result<Option<usize>, &'static CStr> {
        const PART3: usize = CHANGE_CIPHER.len() + RECORD.len();
        const BAD_SIZE: &CStr = c"Bad Server Hello size.";

        let data = &self.incoming[DIGEST..];
        let length = |offset: usize| usize::from(u16::from_be_bytes([data[offset], data[offset + 1]]));
        if data.len() < RECORD_HEADER {
            return Ok(None);
        }
        let part3 = RECORD_HEADER + length(3);
        let part4 = part3 + PART3 + 2;
        if part4 > SERVER_HELLO_LIMIT {
            return Err(BAD_SIZE);
        } else if !data.starts_with(&SERVER_PART1) {
            return Err(c"Bad Server Hello part1.");
        } else if data.len() < part4 {
            return Ok(None);
        }
        let full = part4 + length(part4 - 2);
        if full > SERVER_HELLO_LIMIT {
            return Err(BAD_SIZE);
        } else if !data[part3..].starts_with(&CHANGE_CIPHER)
            || !data[part3 + CHANGE_CIPHER.len()..].starts_with(&RECORD)
        {
            return Err(c"Bad Server Hello part.");
        } else if data.len() < full {
            return Ok(None);
        } else if full < SERVER_DIGEST + DIGEST {
            return Err(BAD_SIZE);
        }
        let start = DIGEST + SERVER_DIGEST;
        let size = DIGEST + full;
        let parts = [&self.incoming[..start], &[0; DIGEST], &self.incoming[start + DIGEST..size]];
        digest(&self.key, &parts)
            .verify_slice(&self.incoming[start..start + DIGEST])
            .map_err(|_| c"Bad Server Hello digest.")?;
        Ok(Some(size))
    }

    /// Moves to the next record with data in it, once its first byte is here.
    fn next_record(&mut self) -> Result<(), &'static CStr> {
        while self.left == 0 {
            let data = &self.incoming[self.offset..];
            if data.len() <= RECORD_HEADER {
                break;
            } else if !data.starts_with(&RECORD) {
                return Err(c"Bad packet header.");
            }
            self.left = usize::from(u16::from_be_bytes([data[3], data[4]]));
            self.offset += RECORD_HEADER;
        }
        Ok(())
    }

    pub fn has_data(&self) -> bool {
        self.left > 0 && self.offset < self.incoming.len()
    }

    /// The count of the bytes read, with an error when a bad record follows.
    pub fn read(&mut self, mut buffer: &mut [u8]) -> (usize, Result<(), &'static CStr>) {
        let mut result = 0;
        while self.left > 0 {
            let size = self.left.min(self.incoming.len() - self.offset).min(buffer.len());
            if size == 0 {
                break;
            }
            let (now, later) = buffer.split_at_mut(size);
            now.copy_from_slice(&self.incoming[self.offset..self.offset + size]);
            buffer = later;
            result += size;
            self.offset += size;
            self.left -= size;
            if let Err(error) = self.next_record() {
                return (result, Err(error));
            }
        }
        (result, Ok(()))
    }
}

/// The data in records. The prefix goes only before the first packet.
pub fn records(prefix: &[u8], mut data: &[u8]) -> Vec<u8> {
    let mut prefix = &prefix[..prefix.len().min(RECORD_LIMIT - 1)];
    let count = (prefix.len() + data.len()) / RECORD_LIMIT + 1;
    let mut result =
        Vec::with_capacity(CHANGE_CIPHER.len() + prefix.len() + data.len() + count * RECORD_HEADER);
    if !prefix.is_empty() {
        result.extend(CHANGE_CIPHER);
    }
    while !data.is_empty() {
        let (now, later) = data.split_at(data.len().min(RECORD_LIMIT - prefix.len()));
        result.extend(RECORD);
        result.extend(((prefix.len() + now.len()) as u16).to_be_bytes());
        result.extend(prefix);
        result.extend(now);
        prefix = &[];
        data = later;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 16] = [7; 16];

    fn counter() -> impl FnMut(&mut [u8]) {
        let mut state = 1u32;
        move |bytes: &mut [u8]| {
            for byte in bytes {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                *byte = (state >> 16) as u8;
            }
        }
    }

    fn secret(domain: &str) -> Vec<u8> {
        [&[0xee][..], &KEY, domain.as_bytes()].concat()
    }

    fn connect() -> (Stream, Vec<u8>) {
        let keys = [[1; 32], [2; 32], [3; 32]];
        Stream::new(&secret("example.com"), &keys, 0x1234_5678, &mut counter()).unwrap()
    }

    fn answer(hello: &[u8], rest: usize) -> Vec<u8> {
        let mut data = b"\x16\x03\x03\x00\x7a\x02\x00\x00\x76\x03\x03".to_vec();
        data.resize(5 + 0x7a, 0);
        data.extend(CHANGE_CIPHER);
        data.extend(RECORD);
        data.extend((rest as u16).to_be_bytes());
        data.resize(data.len() + rest, 9);
        let sign = digest(&KEY, &[&hello[11..43], &data]).finalize().into_bytes();
        data[11..43].copy_from_slice(&sign);
        data
    }

    #[test]
    fn hello_is_signed() {
        let (_, hello) = connect();
        assert_eq!(hello[..3], [0x16, 3, 1]);
        assert_eq!(usize::from(u16::from_be_bytes([hello[3], hello[4]])), hello.len() - 5);
        assert_eq!(usize::from(u16::from_be_bytes([hello[7], hello[8]])), hello.len() - 9);
        let sign = digest(&KEY, &[&hello[..11], &[0; 32], &hello[43..]]).finalize().into_bytes();
        assert_eq!(hello[11..39], sign[..28]);
        let time: Vec<u8> = hello[39..43].iter().zip(&sign[28..]).map(|(a, b)| a ^ b).collect();
        assert_eq!(time, 0x1234_5678i32.to_le_bytes());

        let keys = [[0; 32]; 3];
        for (secret, good) in [
            (secret("abcd"), true),
            (secret("abc"), false),
            (secret(&"a".repeat(3000)), false),
            (vec![0xdd; 30], false),
        ] {
            assert_eq!(Stream::new(&secret, &keys, 0, &mut counter()).is_some(), good);
        }
    }

    #[test]
    fn reads_an_answer_cut_anywhere() {
        let mut data = vec![];
        for part in [&b"first"[..], b"", b"second"] {
            data.extend(RECORD);
            data.extend((part.len() as u16).to_be_bytes());
            data.extend(part);
        }
        for size in [1, 2, 7, 100, 10_000] {
            let (mut stream, hello) = connect();
            let mut result = vec![];
            let mut connected = 0;
            let server = answer(&hello, 300);
            for part in server.chunks(size).chain(data.chunks(size)) {
                connected += i32::from(stream.feed(part).unwrap() == Fed::Connected);
                while stream.has_data() {
                    let mut buffer = [0; 4];
                    let (count, status) = stream.read(&mut buffer);
                    assert!(count > 0 && status.is_ok());
                    result.extend(&buffer[..count]);
                }
            }
            assert_eq!((connected, &result[..]), (1, &b"firstsecond"[..]), "{size}");
        }
    }

    #[test]
    fn refuses_wrong_answers() {
        let fail = |change: usize| {
            let (mut stream, hello) = connect();
            let mut data = answer(&hello, 50);
            data[change] ^= 1;
            stream.feed(&data).err()
        };
        assert_eq!(fail(0), Some(c"Bad Server Hello part1."));
        assert_eq!(fail(20), Some(c"Bad Server Hello digest."));
        assert_eq!(fail(0x7f), Some(c"Bad Server Hello part."));
        assert_eq!(fail(150), Some(c"Bad Server Hello digest."));

        let (mut stream, _) = connect();
        assert_eq!(stream.feed(&[0x16, 3, 3, 0xff, 0xff]), Err(c"Bad Server Hello size."));

        let (mut stream, hello) = connect();
        stream.feed(&answer(&hello, 50)).unwrap();
        stream.feed(b"\x17\x03\x03\x00\x01a\x15\x03\x03\x00\x01b").unwrap();
        assert_eq!(stream.read(&mut [0; 9]), (1, Err(c"Bad packet header.")));
        assert_eq!(stream.read(&mut [0; 9]), (0, Ok(())));
    }

    #[test]
    fn cuts_records() {
        assert_eq!(records(&[], &[5, 6]), [0x17, 3, 3, 0, 2, 5, 6]);
        let result = records(&[1; 64], &[2; 6000]);
        assert_eq!(result[..6], CHANGE_CIPHER);
        assert_eq!(result[6..12], [0x17, 3, 3, 0x0b, 0x3e, 1]);
        assert_eq!(result.len(), 6 + 64 + 6000 + 3 * 5);
        assert_eq!(result[6 + 5 + 2878..][..5], [0x17, 3, 3, 0x0b, 0x3e]);
    }
}

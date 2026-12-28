//! MTProto encryption, packet framing and factorization for the handshake.
//! RSA and Diffie-Hellman stay in OpenSSL.

use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::Aes256;
use sha2::{Digest, Sha256};

const BLOCK: usize = 16;

pub type AuthKey = [u8; 256];
pub type MessageKey = [u8; 16];

fn sha1(parts: &[&[u8]]) -> [u8; 20] {
    let mut hash = sha1_smol::Sha1::new();
    parts.iter().for_each(|part| hash.update(part));
    hash.digest().bytes()
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    parts.iter().for_each(|part| hash.update(part));
    hash.finalize().into()
}

/// The lower 64 bits of the key's SHA1.
pub fn key_id(key: &AuthKey) -> u64 {
    let mut id = [0; 8];
    id.copy_from_slice(&sha1(&[key])[12..]);
    u64::from_le_bytes(id)
}

fn join(parts: [&[u8]; 4]) -> [u8; 32] {
    let mut result = [0; 32];
    let mut filled = 0;
    for part in parts {
        result[filled..filled + part.len()].copy_from_slice(part);
        filled += part.len();
    }
    result
}

/// The AES key and IV of a message. The direction moves the parts of the
/// authorization key they are made from.
pub fn message_keys(key: &AuthKey, message: &MessageKey, send: bool) -> ([u8; 32], [u8; 32]) {
    let x = if send { 0 } else { 8 };
    let a = sha256(&[message, &key[x..x + 36]]);
    let b = sha256(&[&key[x + 40..x + 76], message]);
    (
        join([&a[..8], &b[8..24], &a[24..], &[]]),
        join([&b[..8], &a[8..24], &b[24..], &[]]),
    )
}

/// The same in MTProto 1.0, still used for local files and key binding.
pub fn message_keys_old(key: &AuthKey, message: &MessageKey, send: bool) -> ([u8; 32], [u8; 32]) {
    let x = if send { 0 } else { 8 };
    let a = sha1(&[message, &key[x..x + 32]]);
    let b = sha1(&[&key[x + 32..x + 48], message, &key[x + 48..x + 64]]);
    let c = sha1(&[&key[x + 64..x + 96], message]);
    let d = sha1(&[message, &key[x + 96..x + 128]]);
    (
        join([&a[..8], &b[8..], &c[4..16], &[]]),
        join([&a[8..], &b[..8], &c[16..], &d[..8]]),
    )
}

type Block = [u8; BLOCK];

fn xor(block: &mut Block, other: &Block) {
    for (byte, other) in block.iter_mut().zip(other) {
        *byte ^= other;
    }
}

fn halves(iv: &[u8; 32]) -> (Block, Block) {
    let (mut first, mut second) = ([0; BLOCK], [0; BLOCK]);
    first.copy_from_slice(&iv[..BLOCK]);
    second.copy_from_slice(&iv[BLOCK..]);
    (first, second)
}

/// AES-256 in IGE mode, in place. Bytes after the last full block stay.
pub fn ige_encrypt(data: &mut [u8], key: &[u8; 32], iv: &[u8; 32]) {
    let aes = Aes256::new(GenericArray::from_slice(key));
    let (mut cipher, mut plain) = halves(iv);
    for chunk in data.chunks_exact_mut(BLOCK) {
        let mut block = [0; BLOCK];
        block.copy_from_slice(chunk);
        let source = block;
        xor(&mut block, &cipher);
        aes.encrypt_block(GenericArray::from_mut_slice(&mut block));
        xor(&mut block, &plain);
        chunk.copy_from_slice(&block);
        (cipher, plain) = (block, source);
    }
}

pub fn ige_decrypt(data: &mut [u8], key: &[u8; 32], iv: &[u8; 32]) {
    let aes = Aes256::new(GenericArray::from_slice(key));
    let (mut cipher, mut plain) = halves(iv);
    for chunk in data.chunks_exact_mut(BLOCK) {
        let mut block = [0; BLOCK];
        block.copy_from_slice(chunk);
        let source = block;
        xor(&mut block, &plain);
        aes.decrypt_block(GenericArray::from_mut_slice(&mut block));
        xor(&mut block, &cipher);
        chunk.copy_from_slice(&block);
        (cipher, plain) = (source, block);
    }
}

/// AES-256 in CTR mode, in place. Keeps the unused part of the last block in
/// the state, so a stream can be cut anywhere.
pub fn ctr(data: &mut [u8], key: &[u8; 32], iv: &mut Block, used: &mut u32, last: &mut Block) {
    let aes = Aes256::new(GenericArray::from_slice(key));
    let mut at = *used as usize % BLOCK;
    let left = if at == 0 { 0 } else { data.len().min(BLOCK - at) };
    let (head, tail) = data.split_at_mut(left);
    for (byte, mask) in head.iter_mut().zip(&last[at..]) {
        *byte ^= mask;
    }
    at = (at + left) % BLOCK;
    // The processor encrypts several blocks in parallel.
    let mut counter = u128::from_be_bytes(*iv);
    for chunk in tail.chunks_mut(8 * BLOCK) {
        let mut masks = [GenericArray::from([0; BLOCK]); 8];
        let masks = &mut masks[..chunk.len().div_ceil(BLOCK)];
        for mask in masks.iter_mut() {
            *mask = counter.to_be_bytes().into();
            counter = counter.wrapping_add(1);
        }
        aes.encrypt_blocks(masks);
        for (byte, mask) in chunk.iter_mut().zip(masks.iter().flatten()) {
            *byte ^= mask;
        }
        if let Some(mask) = masks.last() {
            last.copy_from_slice(mask);
        }
        at = chunk.len() % BLOCK;
    }
    *iv = counter.to_be_bytes();
    *used = at as u32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Unknown,
    Invalid,
    /// With the header.
    Full(i32),
}

const PACKET_LIMIT: u32 = 0x0100_0000 * 4;

/// The length of the abridged TCP packet at the start of the bytes.
pub fn abridged_length(data: &[u8]) -> Length {
    match *data {
        [] | [0x7f] | [0x7f, _] | [0x7f, _, _] => Length::Unknown,
        [0x7f, a, b, c, ..] => match u32::from_le_bytes([a, b, c, 0]) {
            0..=0x7e => Length::Invalid,
            count => Length::Full((count * 4 + 4) as i32),
        },
        [count @ 1..=0x7e, ..] => Length::Full(i32::from(count) * 4 + 1),
        _ => Length::Invalid,
    }
}

/// The length of the padded intermediate TCP packet.
pub fn padded_length(data: &[u8]) -> Length {
    let [a, b, c, d, ..] = *data else {
        return Length::Unknown;
    };
    match u32::from_le_bytes([a, b, c, d]).wrapping_add(4) {
        length @ 8..PACKET_LIMIT => Length::Full(length as i32),
        _ => Length::Invalid,
    }
}

/// The abridged header of a packet with that many 32 bit words, at the end
/// of four bytes, and its size.
pub fn abridged_header(count: u32) -> ([u8; 4], usize) {
    if count < 0x7f {
        ([0, 0, 0, count as u8], 1)
    } else {
        let [a, b, c, _] = count.to_le_bytes();
        ([0x7f, a, b, c], 4)
    }
}

const FRAME_HEADER: usize = 8;
const FRAME_LIMIT: usize = 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    pub kind: u8,
    pub stream: u32,
    pub payload: std::ops::Range<usize>,
}

/// The full frames of a WEB proxy in the bytes and where they end, nothing
/// when they are wrong or there are too many.
pub fn frames(data: &[u8], limit: usize) -> Option<(Vec<Frame>, usize)> {
    let mut result = Vec::new();
    let mut offset = 0;
    while let Some(&[kind, a, b, c, size @ ..]) = data[offset..].first_chunk::<FRAME_HEADER>() {
        let size = u32::from_be_bytes(size) as usize;
        if !matches!(kind, 0x01..=0x06 | 0x10..=0x13 | 0x1f) || size > FRAME_LIMIT {
            return None;
        }
        let start = offset + FRAME_HEADER;
        if data.len() - start < size {
            break;
        }
        if result.len() >= limit {
            return None;
        }
        let stream = u32::from_be_bytes([0, a, b, c]);
        result.push(Frame { kind, stream, payload: start..start + size });
        offset = start + size;
    }
    Some((result, offset))
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Both factors of a product of two primes, the smaller one first. Brent's
/// variant of Pollard's rho.
pub fn factorize(pq: u64) -> Option<(u64, u64)> {
    const BATCH: u64 = 128;
    const STEPS: u64 = 1 << 20;

    if pq < 4 {
        return None;
    }
    if pq % 2 == 0 {
        return Some((2, pq / 2));
    }
    let multiply = |a: u64, b: u64| (u128::from(a) * u128::from(b) % u128::from(pq)) as u64;
    for shift in 1..32 {
        let step = |x: u64| {
            ((u128::from(multiply(x, x)) + u128::from(shift % pq)) % u128::from(pq)) as u64
        };
        let (mut x, mut y, mut before) = (0, 2, 2);
        let (mut product, mut found, mut length) = (1, 1, 1);
        while found == 1 && length <= STEPS {
            x = y;
            for _ in 0..length {
                y = step(y);
            }
            let mut done = 0;
            while found == 1 && done < length {
                before = y;
                for _ in 0..BATCH.min(length - done) {
                    y = step(y);
                    product = multiply(product, x.abs_diff(y));
                }
                found = gcd(product, pq);
                done += BATCH;
            }
            length *= 2;
        }
        if found == pq {
            found = 1;
            while found == 1 {
                before = step(before);
                found = gcd(x.abs_diff(before), pq);
            }
        }
        if found != 1 && found != pq {
            return Some((found.min(pq / found), found.max(pq / found)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn ige_follows_mtproto_and_comes_back() {
        let key = std::array::from_fn(|i| i as u8);
        let iv = std::array::from_fn(|i| (i * 5 + 1) as u8);
        let source: Vec<u8> = (0..160).map(|i| (i * 11) as u8).collect();
        let mut data = source.clone();
        ige_encrypt(&mut data, &key, &iv);
        assert_ne!(data, source);
        ige_decrypt(&mut data, &key, &iv);
        assert_eq!(data, source);

        // With an empty IV the first block is plain AES, by FIPS 197.
        let mut data = bytes("00112233445566778899aabbccddeeff");
        ige_encrypt(&mut data, &key, &[0; 32]);
        assert_eq!(data, bytes("8ea2b7ca516745bfeafc49904b496089"));
    }

    #[test]
    fn ctr_can_be_cut_anywhere() {
        // NIST SP 800-38A, F.5.5.
        let key: [u8; 32] =
            bytes("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4")
                .try_into()
                .unwrap();
        let start: Block = bytes("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff").try_into().unwrap();
        let source = bytes(
            "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51\
             30c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710",
        );
        let expected = bytes(
            "601ec313775789a5b7a7f504bbf3d228f443e3ca4d62b59aca84e990cacaf5c5\
             2b0930daa23de94ce87017ba2d84988ddfc9c58db67aada613c2dd08457941a6",
        );
        for size in 1..=64 {
            let (mut iv, mut used, mut last) = (start, 0, [0; 16]);
            let mut data = source.clone();
            for part in data.chunks_mut(size) {
                ctr(part, &key, &mut iv, &mut used, &mut last);
            }
            assert_eq!(data, expected, "{size}");
        }
        let (mut iv, mut used, mut last) = ([0xff; 16], 0, [0; 16]);
        ctr(&mut [0; 16], &key, &mut iv, &mut used, &mut last);
        assert_eq!((iv, used), ([0; 16], 0));
    }

    #[test]
    fn reads_packet_lengths() {
        for (data, length) in [
            (&[][..], Length::Unknown),
            (&[0], Length::Invalid),
            (&[1], Length::Full(5)),
            (&[0x7e, 9], Length::Full(505)),
            (&[0x7f, 0x7f, 0], Length::Unknown),
            (&[0x7f, 0x7e, 0, 0], Length::Invalid),
            (&[0x7f, 0x7f, 0, 0], Length::Full(512)),
            (&[0x7f, 0xff, 0xff, 0xff], Length::Full(0x0400_0000)),
            (&[0x80], Length::Invalid),
        ] {
            assert_eq!(abridged_length(data), length, "{data:?}");
        }
        for (data, length) in [
            (&[1, 0, 0][..], Length::Unknown),
            (&[3, 0, 0, 0], Length::Invalid),
            (&[4, 0, 0, 0, 7], Length::Full(8)),
            (&[0xfb, 0xff, 0xff, 3], Length::Full(0x03ff_ffff)),
            (&[0xfc, 0xff, 0xff, 3], Length::Invalid),
            (&[0xff, 0xff, 0xff, 0xff], Length::Invalid),
        ] {
            assert_eq!(padded_length(data), length, "{data:?}");
        }
        for count in [1, 0x7e, 0x7f, 0x1234, 0x00ff_ffff] {
            let (header, size) = abridged_header(count);
            let full = Length::Full((count * 4) as i32 + size as i32);
            assert_eq!(abridged_length(&header[4 - size..]), full);
        }
    }

    #[test]
    fn reads_web_frames() {
        let mut data = vec![2, 0, 1, 2, 0, 0, 0, 3, 7, 8, 9, 5, 0, 0, 0, 0, 0, 0, 0];
        let first = Frame { kind: 2, stream: 0x102, payload: 8..11 };
        let second = Frame { kind: 5, stream: 0, payload: 19..19 };
        assert_eq!(frames(&data, 9).unwrap(), (vec![first, second], 19));
        assert!(frames(&data, 1).is_none());
        assert_eq!(frames(&data[..10], 9).unwrap(), (vec![], 0));
        assert_eq!(frames(&data[..18], 9).unwrap().1, 11);
        data[11] = 7;
        assert!(frames(&data, 9).is_none());
        assert!(frames(&[2, 0, 0, 0, 0, 0x10, 0, 1], 9).is_none());
        assert_eq!(frames(&[2, 0, 0, 0, 0, 0x10, 0, 0], 9).unwrap().1, 0);
    }

    #[test]
    fn factorizes() {
        for (p, q) in [
            (3, 5),
            (7, 7),
            (65537, 65539),
            (1_229_739_323, 1_402_015_859),
            (2_147_483_629, 2_147_483_647),
            (4_294_967_279, 4_294_967_291),
        ] {
            assert_eq!(factorize(p * q), Some((p, q)));
        }
        assert_eq!(factorize(0x17ed_4894_1a08_f981), Some((0x494c_553b, 0x5391_1073)));
        for prime in [0, 1, 2, 3, 13] {
            assert_eq!(factorize(prime), None);
        }
    }
}

//! What an MTProto session receives: encrypted messages, containers, packed
//! data and the ids of the messages that were already handled.

use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};

use crate::mtproto::{ige_decrypt, message_keys, AuthKey, MessageKey};

const OUTER: usize = 24;
const INNER: usize = 32;
const MAX_LENGTH: usize = 16 * 1024 * 1024;
const IDS: usize = 400;

/// The middle of the SHA256 of the data and a part of the key.
pub fn message_key(key: &AuthKey, data: &[u8], send: bool) -> MessageKey {
    let part = if send { 88 } else { 96 };
    let mut hash = Sha256::new();
    hash.update(&key[part..part + 32]);
    hash.update(data);
    let mut result = [0; 16];
    result.copy_from_slice(&hash.finalize()[8..24]);
    result
}

fn same(a: &MessageKey, b: &MessageKey) -> bool {
    let different = a.iter().zip(b).fold(0, |already, (a, b)| already | (a ^ b));
    std::hint::black_box(different) == 0
}

fn int(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([data[offset], data[offset + 1], data[offset + 2], data[offset + 3]])
}

fn long(data: &[u8], offset: usize) -> u64 {
    u64::from(int(data, offset)) | (u64::from(int(data, offset + 4)) << 32)
}

/// Only the server's ids, replies and all others.
fn from_server(id: u64) -> bool {
    matches!(id & 3, 1 | 3)
}

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    Size,
    KeyId,
    Hash,
    Length,
    Session,
    Id,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Opened {
    pub salt: u64,
    pub id: u64,
    pub seq: u32,
    /// Without the header of 32 bytes and the padding.
    pub length: u32,
}

/// How much space the decrypted packet takes.
pub fn opened_size(packet: usize) -> usize {
    packet.saturating_sub(OUTER) & !15
}

/// Decrypts a packet into the target and checks everything in its header.
pub fn open(
    packet: &[u8],
    key: &AuthKey,
    key_id: u64,
    session: u64,
    target: &mut [u8],
) -> Result<Opened, OpenError> {
    if packet.len() < OUTER + INNER + 16
        || packet.len() > MAX_LENGTH
        || packet.len() % 4 != 0
        || target.len() != opened_size(packet.len())
    {
        return Err(OpenError::Size);
    } else if long(packet, 0) != key_id {
        return Err(OpenError::KeyId);
    }
    let mut message = [0; 16];
    message.copy_from_slice(&packet[8..OUTER]);
    target.copy_from_slice(&packet[OUTER..OUTER + target.len()]);
    let (aes_key, aes_iv) = message_keys(key, &message, false);
    ige_decrypt(target, &aes_key, &aes_iv);
    if !same(&message, &message_key(key, target, false)) {
        return Err(OpenError::Hash);
    }
    let length = int(target, 28);
    let padding = target.len().checked_sub(INNER + length as usize);
    if length < 4 || length % 4 != 0 || !padding.is_some_and(|size| (12..=1024).contains(&size)) {
        return Err(OpenError::Length);
    } else if long(target, 8) != session {
        return Err(OpenError::Session);
    }
    let id = long(target, 16);
    if !from_server(id) {
        return Err(OpenError::Id);
    }
    Ok(Opened { salt: long(target, 0), id, seq: int(target, 24), length })
}

#[derive(Debug, PartialEq, Eq)]
pub enum PartError {
    Parse,
    Id,
    Length,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    pub id: u64,
    pub seq: u32,
    pub length: u32,
}

/// The next message of a container, its data goes after 16 bytes.
pub fn next_part(data: &[u8]) -> Result<Part, PartError> {
    if data.len() <= 16 {
        return Err(PartError::Parse);
    }
    let part = Part { id: long(data, 0), seq: int(data, 8), length: int(data, 12) };
    if !from_server(part.id) {
        Err(PartError::Id)
    } else if part.length % 4 != 0 || !(4..=i32::MAX as u32).contains(&part.length) {
        Err(PartError::Length)
    } else if part.length as usize > data.len() - 16 {
        Err(PartError::Parse)
    } else {
        Ok(part)
    }
}

/// Bytes written by the TL rules, without the padding, and what goes next.
pub fn tl_bytes(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (start, size) = match *data.first()? {
        254 => (4, (int(data.get(..4)?, 0) >> 8) as usize),
        255 => return None,
        size => (1, usize::from(size)),
    };
    let next = data.get((start + size).next_multiple_of(4)..)?;
    Some((&data[start..start + size], next))
}

#[derive(Debug, PartialEq, Eq)]
pub enum UnpackError {
    Parse,
    Limit,
    Data,
    Length,
}

/// The content of gzip_packed.
pub fn unpack(data: &[u8], limit: usize) -> Result<Vec<u8>, UnpackError> {
    if limit == 0 {
        return Err(UnpackError::Limit);
    }
    let (packed, _) = tl_bytes(data).ok_or(UnpackError::Parse)?;
    let mut result = Vec::new();
    GzDecoder::new(packed)
        .take(limit as u64 + 1)
        .read_to_end(&mut result)
        .map_err(|_| UnpackError::Data)?;
    if result.len() > limit {
        Err(UnpackError::Limit)
    } else if result.is_empty() || result.len() % 4 != 0 {
        Err(UnpackError::Length)
    } else {
        Ok(result)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Registered {
    Success,
    Duplicate,
    TooOld,
}

/// The last messages received and whether they need an ack.
#[derive(Default)]
pub struct ReceivedIds(BTreeMap<u64, bool>);

impl ReceivedIds {
    pub fn register(&mut self, id: u64, need_ack: bool) -> Registered {
        let first = self.0.first_key_value().map_or(0, |(&id, _)| id);
        if self.0.contains_key(&id) {
            Registered::Duplicate
        } else if self.0.len() < IDS || id > first {
            self.0.insert(id, need_ack);
            Registered::Success
        } else {
            Registered::TooOld
        }
    }

    pub fn lookup(&self, id: u64) -> Option<bool> {
        self.0.get(&id).copied()
    }

    pub fn shrink(&mut self) {
        while self.0.len() > IDS {
            self.0.pop_first();
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mtproto::ige_encrypt;
    use std::io::Write;

    fn packet(key: &AuthKey, id: u64, length: u32, data: usize) -> Vec<u8> {
        let mut plain = Vec::new();
        plain.extend(5u64.to_le_bytes());
        plain.extend(6u64.to_le_bytes());
        plain.extend(id.to_le_bytes());
        plain.extend(7u32.to_le_bytes());
        plain.extend(length.to_le_bytes());
        plain.resize(INNER + data, 9);
        let message = message_key(key, &plain, false);
        let (aes_key, aes_iv) = message_keys(key, &message, false);
        ige_encrypt(&mut plain, &aes_key, &aes_iv);
        [&8u64.to_le_bytes()[..], &message, &plain].concat()
    }

    #[test]
    fn opens_messages() {
        let key: AuthKey = std::array::from_fn(|i| (i * 7) as u8);
        let read = |packet: &[u8], session| {
            let mut target = vec![0; opened_size(packet.len())];
            open(packet, &key, 8, session, &mut target).map(|opened| (opened, target))
        };
        let good = packet(&key, 0x101, 20, 32);
        let (opened, data) = read(&good, 6).unwrap();
        assert_eq!(opened, Opened { salt: 5, id: 0x101, seq: 7, length: 20 });
        assert_eq!(data[INNER..], [9; 32]);
        // Some transports add up to 15 bytes to a packet.
        assert!(read(&[&good[..], &[1; 12]].concat(), 6).is_ok());

        assert_eq!(read(&good, 7).unwrap_err(), OpenError::Session);
        assert_eq!(read(&good[..68], 6).unwrap_err(), OpenError::Size);
        for (id, length, size, error) in [
            (0x100, 20, 32, OpenError::Id),
            (0x102, 20, 32, OpenError::Id),
            (0x101, 0, 32, OpenError::Length),
            (0x101, 18, 32, OpenError::Length),
            (0x101, 24, 32, OpenError::Length),
            (0x101, 0xffff_fffc, 32, OpenError::Length),
            (0x101, 4, 1040, OpenError::Length),
        ] {
            assert_eq!(read(&packet(&key, id, length, size), 6).unwrap_err(), error);
        }
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 1;
            let error = if i < 8 { OpenError::KeyId } else { OpenError::Hash };
            assert_eq!(read(&bad, 6).unwrap_err(), error);
        }
    }

    #[test]
    fn walks_containers() {
        let mut data = vec![1, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 8, 0, 0, 0];
        assert_eq!(next_part(&data), Err(PartError::Parse));
        data.resize(24, 0);
        assert_eq!(next_part(&data), Ok(Part { id: 1, seq: 3, length: 8 }));
        assert_eq!(next_part(&data[..20]), Err(PartError::Parse));
        data[12] = 6;
        assert_eq!(next_part(&data), Err(PartError::Length));
        data[12] = 0;
        assert_eq!(next_part(&data), Err(PartError::Length));
        data[0] = 2;
        assert_eq!(next_part(&data), Err(PartError::Id));
    }

    #[test]
    fn unpacks() {
        let pack = |data: &[u8]| {
            let mut encoder = flate2::write::GzEncoder::new(vec![], Default::default());
            encoder.write_all(data).unwrap();
            let packed = encoder.finish().unwrap();
            let size = (packed.len() as u32) << 8 | 254;
            let mut result = [&size.to_le_bytes()[..], &packed].concat();
            result.resize(result.len().next_multiple_of(4), 0);
            result
        };
        let source = vec![3; 4000];
        let packed = pack(&source);
        assert_eq!(unpack(&packed, 4000).unwrap(), source);
        assert_eq!(unpack(&packed, 3996), Err(UnpackError::Limit));
        assert_eq!(unpack(&packed, 0), Err(UnpackError::Limit));
        assert_eq!(unpack(&packed[..packed.len() - 4], 4000), Err(UnpackError::Parse));
        assert_eq!(unpack(&pack(&[1; 6]), 4000), Err(UnpackError::Length));
        assert_eq!(unpack(&pack(&[]), 4000), Err(UnpackError::Length));
        assert_eq!(unpack(&[3, 1, 2, 3], 4000), Err(UnpackError::Data));
        assert_eq!(unpack(&[], 4000), Err(UnpackError::Parse));

        assert_eq!(tl_bytes(&[2, 7, 8, 0, 5]), Some((&[7, 8][..], &[5][..])));
        assert_eq!(tl_bytes(&[0, 0, 0, 0]), Some((&[][..], &[][..])));
        assert_eq!(tl_bytes(&[2, 7, 8]), None);
        assert_eq!(tl_bytes(&[254, 1, 0]), None);
    }

    #[test]
    fn remembers_ids() {
        let mut ids = ReceivedIds::default();
        for id in 1..=IDS as u64 {
            assert_eq!(ids.register(id * 2, id % 2 == 0), Registered::Success);
        }
        assert_eq!(ids.register(4, true), Registered::Duplicate);
        assert_eq!(ids.register(1, true), Registered::TooOld);
        assert_eq!(ids.register(3, true), Registered::Success);
        assert_eq!((ids.lookup(2), ids.lookup(4), ids.lookup(5)), (Some(false), Some(true), None));
        ids.shrink();
        assert_eq!((ids.lookup(2), ids.lookup(3)), (None, Some(true)));
        ids.clear();
        assert_eq!(ids.register(1, true), Registered::Success);
    }
}

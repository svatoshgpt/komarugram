//! The files of tdata: a header, the data and an MD5 signature. Most of the
//! data is encrypted with the local key.

use std::ops::Range;

use md5::{Digest, Md5};

use crate::mtproto::{ige_decrypt, ige_encrypt, message_keys_old, AuthKey, MessageKey};

const MAGIC: [u8; 4] = *b"TDF$";
const HEADER: usize = 8;
const SIGNATURE: usize = 16;

/// Goes to the end of the file, the version is from its header.
pub fn signature(data: &[u8], version: i32) -> [u8; SIGNATURE] {
    let mut hash = Md5::new();
    hash.update(data);
    hash.update((data.len() as i32).to_le_bytes());
    hash.update(version.to_le_bytes());
    hash.update(MAGIC);
    hash.finalize().into()
}

#[derive(Debug, PartialEq, Eq)]
pub enum FileError {
    Magic,
    Version,
    Size,
    Signature,
}

/// The version and the place of the data in the file.
pub fn open(file: &[u8], max_version: i32) -> Result<(i32, Range<usize>), FileError> {
    if !file.starts_with(&MAGIC) {
        return Err(FileError::Magic);
    }
    let version = file.get(4..HEADER).ok_or(FileError::Version)?;
    let version = i32::from_le_bytes(version.try_into().map_err(|_| FileError::Version)?);
    if version > max_version {
        return Err(FileError::Version);
    }
    let size = file.len() - HEADER;
    if size < SIGNATURE || size - SIGNATURE > i32::MAX as usize {
        return Err(FileError::Size);
    }
    let end = file.len() - SIGNATURE;
    if signature(&file[HEADER..end], version) != file[end..] {
        return Err(FileError::Signature);
    }
    Ok((version, HEADER..end))
}

fn message_key(data: &[u8]) -> MessageKey {
    let mut result = [0; 16];
    result.copy_from_slice(&sha1_smol::Sha1::from(data).digest().bytes()[..16]);
    result
}

/// How long the data becomes before the encryption.
pub fn padded(size: usize) -> usize {
    size.next_multiple_of(16)
}

/// The target starts with 16 bytes for the key, then goes the data, where
/// the first four bytes are left for its size, then random bytes up to a
/// full block.
pub fn encrypt(target: &mut [u8], size: u32, key: &AuthKey) -> bool {
    let Some((sign, data)) = target.split_first_chunk_mut::<16>() else {
        return false;
    };
    if size < 4 || data.len() != padded(size as usize) {
        return false;
    }
    data[..4].copy_from_slice(&size.to_le_bytes());
    *sign = message_key(data);
    let (aes_key, aes_iv) = message_keys_old(key, sign, false);
    ige_encrypt(data, &aes_key, &aes_iv);
    true
}

#[derive(Debug, PartialEq, Eq)]
pub enum DecryptError {
    Size,
    Key,
    Length,
}

/// Decrypts in place all but the first 16 bytes and gives the size of the
/// data there, together with the four bytes of the size itself.
pub fn decrypt(source: &mut [u8], key: &AuthKey) -> Result<u32, DecryptError> {
    if source.len() <= 16 || source.len() % 16 != 0 {
        return Err(DecryptError::Size);
    }
    let (sign, data) = source.split_first_chunk_mut::<16>().ok_or(DecryptError::Size)?;
    let (aes_key, aes_iv) = message_keys_old(key, sign, false);
    ige_decrypt(data, &aes_key, &aes_iv);
    if message_key(data) != *sign {
        return Err(DecryptError::Key);
    }
    let size = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    if size < 4 || padded(size as usize) != data.len() {
        return Err(DecryptError::Length);
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_files() {
        let data = b"some data";
        let mut file = [&MAGIC[..], &7_004_006i32.to_le_bytes(), data].concat();
        file.extend(signature(data, 7_004_006));
        assert_eq!(open(&file, 7_004_006), Ok((7_004_006, 8..17)));
        assert_eq!(open(&file, 7_004_005), Err(FileError::Version));
        assert_eq!(open(&file[..23], 7_004_006), Err(FileError::Size));
        assert_eq!(open(&file[..7], 7_004_006), Err(FileError::Version));
        assert_eq!(open(&file[..3], 7_004_006), Err(FileError::Magic));
        for i in 0..file.len() {
            file[i] ^= 1;
            assert!(open(&file, i32::MAX).is_err(), "{i}");
            file[i] ^= 1;
        }
    }

    #[test]
    fn encrypts_and_decrypts() {
        let key: AuthKey = std::array::from_fn(|i| (i * 3) as u8);
        for size in 4..70u32 {
            let mut source = vec![0; 16 + padded(size as usize)];
            for (i, byte) in source.iter_mut().enumerate().skip(20) {
                *byte = i as u8;
            }
            let mut data = source.clone();
            assert!(encrypt(&mut data, size, &key));
            assert_ne!(data[16..], source[16..]);
            let mut other = data.clone();
            assert_eq!(decrypt(&mut other, &[1; 256]), Err(DecryptError::Key));
            let mut short = data.clone();
            assert_eq!(decrypt(&mut short[1..], &key), Err(DecryptError::Size));
            assert_eq!(decrypt(&mut data, &key), Ok(size));
            assert_eq!(data[20..], source[20..]);
        }
        assert!(!encrypt(&mut [0; 32], 3, &key));
        assert!(!encrypt(&mut [0; 32], 17, &key));
        assert!(!encrypt(&mut [0; 15], 4, &key));
        assert_eq!(decrypt(&mut [0; 16], &key), Err(DecryptError::Size));
    }
}

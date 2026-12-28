//! The start of an MTProto connection: the obfuscated header and the
//! encryption around the exchange of an authorization key.
//! RSA and Diffie-Hellman stay in OpenSSL.

use sha1_smol::Sha1;
use sha2::{Digest, Sha256};

use crate::mtproto::{ctr, ige_encrypt, message_keys_old, AuthKey};
use crate::ws::{forbidden, materials, HEADER};

const SHA1: usize = 20;
const INNER: usize = 192;

fn sha1(parts: &[&[u8]]) -> [u8; SHA1] {
    let mut hash = Sha1::new();
    parts.iter().for_each(|part| hash.update(part));
    hash.digest().bytes()
}

/// The key and the position of AES-CTR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub key: [u8; 32],
    pub iv: [u8; 16],
}

/// Makes the first bytes of a connection from random ones and gives the
/// states to send and to receive with. Nothing when the random bytes look
/// like another protocol.
pub fn obfuscate(
    header: &mut [u8; HEADER],
    protocol: u32,
    dc: i16,
    secret: Option<&[u8; 16]>,
) -> Option<[State; 2]> {
    if forbidden(header) {
        return None;
    }
    let [mut send, receive] = materials(header, secret).map(|(key, iv)| State { key, iv });
    header[56..60].copy_from_slice(&protocol.to_le_bytes());
    header[60..62].copy_from_slice(&dc.to_le_bytes());
    let mut encrypted = *header;
    ctr(&mut encrypted, &send.key, &mut send.iv, &mut 0, &mut [0; 16]);
    header[56..].copy_from_slice(&encrypted[56..]);
    Some([send, receive])
}

/// The data of p_q_inner_data for raw RSA, by a random key. Another key is
/// needed when the result is over the modulus.
pub fn wrap_inner(data: &[u8; INNER], key: &[u8; 32]) -> [u8; 256] {
    let mut result = [0; 256];
    let (start, body) = result.split_at_mut(32);
    body[..INNER].copy_from_slice(data);
    body[..INNER].reverse();
    let hash = Sha256::new().chain_update(key).chain_update(data).finalize();
    body[INNER..].copy_from_slice(&hash);
    ige_encrypt(body, key, &[0; 32]);
    let hash = Sha256::digest(&body[..]);
    for ((byte, key), hash) in start.iter_mut().zip(key).zip(hash) {
        *byte = key ^ hash;
    }
    result
}

/// The AES key and IV of the Diffie-Hellman answers.
pub fn answer_keys(new_nonce: &[u8; 32], server_nonce: &[u8; 16]) -> ([u8; 32], [u8; 32]) {
    let a = sha1(&[new_nonce, server_nonce]);
    let b = sha1(&[server_nonce, new_nonce]);
    let c = sha1(&[new_nonce, new_nonce]);
    let (mut key, mut iv) = ([0; 32], [0; 32]);
    key[..20].copy_from_slice(&a);
    key[20..].copy_from_slice(&b[..12]);
    iv[..8].copy_from_slice(&b[12..]);
    iv[8..28].copy_from_slice(&c);
    iv[28..].copy_from_slice(&new_nonce[..4]);
    (key, iv)
}

/// Encrypts in place. The buffer has 20 free bytes, the data and random
/// bytes up to a full block.
pub fn seal_answer(buffer: &mut [u8], size: usize, key: &[u8; 32], iv: &[u8; 32]) -> bool {
    if buffer.len() % 16 != 0 || buffer.len() < SHA1 + size {
        return false;
    }
    let hash = sha1(&[&buffer[SHA1..SHA1 + size]]);
    buffer[..SHA1].copy_from_slice(&hash);
    ige_encrypt(buffer, key, iv);
    true
}

/// Encrypts a message by MTProto 1.0 in place and gives its key. The size is
/// without the padding.
pub fn seal_old(buffer: &mut [u8], size: usize, key: &AuthKey) -> Option<[u8; 16]> {
    if buffer.len() % 16 != 0 || buffer.len() < size {
        return None;
    }
    let mut message = [0; 16];
    message.copy_from_slice(&sha1(&[&buffer[..size]])[4..]);
    let (aes_key, aes_iv) = message_keys_old(key, &message, true);
    ige_encrypt(buffer, &aes_key, &aes_iv);
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mtproto::ige_decrypt;
    use crate::ws::Session;

    #[test]
    fn proxies_understand_the_header() {
        let secret = [7; 16];
        let mut header: [u8; HEADER] = std::array::from_fn(|i| i as u8 + 1);
        let [mut send, receive] = obfuscate(&mut header, 0xdddd_dddd, -4, Some(&secret)).unwrap();
        let mut session = Session::accept(&secret, &header);
        assert_eq!((session.dc(), session.media()), (4, true));

        let mut data = *b"some bytes";
        ctr(&mut data, &send.key, &mut send.iv, &mut 0, &mut [0; 16]);
        session.from_client(&mut data);
        assert_eq!(&data, b"some bytes");

        let mut reversed: Vec<u8> = header[8..56].to_vec();
        reversed.reverse();
        let hash = Sha256::new().chain_update(&reversed[..32]).chain_update(secret).finalize();
        assert_eq!((&receive.key[..], &receive.iv[..]), (&hash[..], &reversed[32..]));

        for start in [&b"\xef"[..], b"HEAD", b"POST", b"GET ", b"\x16\x03\x01\x02"] {
            let mut header = [1; HEADER];
            header[..start.len()].copy_from_slice(start);
            assert_eq!(obfuscate(&mut header, 0, 1, None), None);
        }
        header[4..8].fill(0);
        assert_eq!(obfuscate(&mut header, 0, 1, None), None);
    }

    #[test]
    fn wraps_and_seals() {
        let data = std::array::from_fn(|i| i as u8);
        let key = [5; 32];
        let wrapped = wrap_inner(&data, &key);
        let hash = Sha256::digest(&wrapped[32..]);
        assert!(wrapped[..32].iter().zip(hash).all(|(byte, hash)| byte ^ hash == 5));
        let mut body = wrapped[32..].to_vec();
        ige_decrypt(&mut body, &key, &[0; 32]);
        body[..INNER].reverse();
        assert_eq!(body[..INNER], data);

        let (key, iv) = answer_keys(&[1; 32], &[2; 16]);
        let mut buffer = [3; 48];
        assert!(seal_answer(&mut buffer, 25, &key, &iv));
        ige_decrypt(&mut buffer, &key, &iv);
        assert_eq!(buffer[..20], sha1(&[&[3; 25]]));
        assert_eq!(buffer[20..], [3; 28]);
        assert!(!seal_answer(&mut buffer, 29, &key, &iv));

        let key = [9; 256];
        let mut buffer = [3; 32];
        let message = seal_old(&mut buffer, 30, &key).unwrap();
        assert_eq!(message, sha1(&[&[3; 30]])[4..]);
        assert_eq!(seal_old(&mut buffer, 33, &key), None);
    }
}

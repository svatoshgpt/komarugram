//! The local MTProto bridge to Telegram's WebSocket servers: Obfuscated2 on
//! both sides, server names and the endpoint settings.

use aes::Aes256;
use ctr::cipher::{KeyIvInit, StreamCipher};
use regex::Regex;
use sha2::{Digest, Sha256};

type Cipher = ctr::Ctr128BE<Aes256>;

pub const HEADER: usize = 64;

struct Upstream {
    encrypt: Cipher,
    decrypt: Cipher,
}

pub struct Session {
    from_client: Cipher,
    to_client: Cipher,
    upstream: Option<Upstream>,
    tag: [u8; 4],
    dc: i16,
}

pub type Material = ([u8; 32], [u8; 16]);

fn material(source: &[u8], secret: Option<&[u8; 16]>) -> Material {
    let mut key = [0; 32];
    match secret {
        Some(secret) => {
            let hash = Sha256::new().chain_update(&source[..32]).chain_update(secret);
            key.copy_from_slice(&hash.finalize());
        }
        None => key.copy_from_slice(&source[..32]),
    }
    let mut iv = [0; 16];
    iv.copy_from_slice(&source[32..48]);
    (key, iv)
}

/// Keys and positions from the client's header, its own go first.
pub fn materials(header: &[u8; HEADER], secret: Option<&[u8; 16]>) -> [Material; 2] {
    let mut reversed = [0; 48];
    reversed.copy_from_slice(&header[8..56]);
    reversed.reverse();
    [material(&header[8..56], secret), material(&reversed, secret)]
}

fn ciphers(header: &[u8; HEADER], secret: Option<&[u8; 16]>) -> (Cipher, Cipher) {
    let [first, second] =
        materials(header, secret).map(|(key, iv)| Cipher::new(&key.into(), &iv.into()));
    (first, second)
}

/// Encrypts or decrypts a stream with one of the materials.
pub fn stream((key, iv): Material) -> impl FnMut(&mut [u8]) {
    let mut cipher = Cipher::new(&key.into(), &iv.into());
    move |data| cipher.apply_keystream(data)
}

/// Whether the start of a connection looks like another protocol.
pub fn forbidden(header: &[u8; HEADER]) -> bool {
    header[0] == 0xef
        || matches!(
            &header[..4],
            b"HEAD" | b"POST" | b"GET " | [0xee, 0xee, 0xee, 0xee] | [0xdd, 0xdd, 0xdd, 0xdd]
                | [0x16, 0x03, 0x01, 0x02]
        )
        || header[4..8] == [0; 4]
}

impl Session {
    pub fn accept(secret: &[u8; 16], header: &[u8; HEADER]) -> Self {
        let (mut from_client, to_client) = ciphers(header, Some(secret));
        let mut plain = *header;
        from_client.apply_keystream(&mut plain);
        Self {
            from_client,
            to_client,
            upstream: None,
            tag: [plain[56], plain[57], plain[58], plain[59]],
            dc: i16::from_le_bytes([plain[60], plain[61]]),
        }
    }

    /// The data center from 1 to 5.
    pub fn dc(&self) -> i32 {
        match i32::from(self.dc).abs() {
            dc @ 1..=5 => dc,
            _ => 2,
        }
    }

    pub fn media(&self) -> bool {
        self.dc < 0
    }

    /// Starts a new upstream connection, gives the header to send first or
    /// nothing when other random bytes are needed.
    pub fn connect(&mut self, random: &[u8; HEADER]) -> Option<[u8; HEADER]> {
        if forbidden(random) {
            return None;
        }
        let mut header = *random;
        header[56..60].copy_from_slice(&self.tag);
        header[60..62].copy_from_slice(&self.dc.to_le_bytes());
        let (mut encrypt, decrypt) = ciphers(&header, None);
        let mut encrypted = header;
        encrypt.apply_keystream(&mut encrypted);
        header[56..].copy_from_slice(&encrypted[56..]);
        self.upstream = Some(Upstream { encrypt, decrypt });
        Some(header)
    }

    pub fn from_client(&mut self, data: &mut [u8]) {
        self.from_client.apply_keystream(data);
    }

    pub fn to_upstream(&mut self, data: &mut [u8]) -> bool {
        self.upstream.as_mut().map(|up| up.encrypt.apply_keystream(data)).is_some()
    }

    pub fn to_client(&mut self, data: &mut [u8]) -> bool {
        let Some(upstream) = &mut self.upstream else {
            return false;
        };
        upstream.decrypt.apply_keystream(data);
        self.to_client.apply_keystream(data);
        true
    }
}

/// Server names to try in order, the preferred one first if it is known.
pub fn hosts(
    dc: i32,
    media: bool,
    prefix: &str,
    media_suffix: &str,
    domain: &str,
    preferred: &str,
) -> Vec<String> {
    const NAMES: [&str; 5] = ["pluto", "venus", "aurora", "vesta", "flora"];
    let dc = dc.clamp(1, 5);
    let name = NAMES[dc as usize - 1];
    let base = format!("{prefix}{dc}.{domain}");
    let base_media = format!("{prefix}{dc}{media_suffix}.{domain}");
    let named = format!("{name}.{domain}");
    let candidates = if media {
        vec![base_media, base, format!("{name}{media_suffix}.{domain}"), named]
    } else {
        vec![base, base_media, named]
    };
    let mut result = Vec::<String>::new();
    for host in candidates {
        if !result.contains(&host) {
            result.push(host);
        }
    }
    if media {
        if let Some(index) = result.iter().position(|host| host == preferred) {
            result[..=index].rotate_right(1);
        }
    }
    result
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Endpoint {
    pub path: Option<String>,
    pub server: Option<(String, String)>,
}

/// Finds the WebSocket path and server names in the tg-ws-proxy source.
pub fn endpoint(source: &str) -> Endpoint {
    let find = |pattern: &str| Regex::new(pattern).ok()?.captures(source);
    Endpoint {
        path: find("(/apiws[a-zA-Z0-9_-]*)").map(|m| m[1].to_owned()),
        server: find(r"([a-z]+)\{?dc\}?[-0-9]*\.(web\.telegram\.org|telegram\.org)")
            .map(|m| (m[1].to_owned(), m[2].to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: [u8; 16] = *b"0123456789abcdef";

    fn header(dc: i16) -> [u8; HEADER] {
        let mut header: [u8; HEADER] = std::array::from_fn(|i| (i * 7 + 1) as u8);
        let mut plain = [0; HEADER];
        ciphers(&header, Some(&SECRET)).0.apply_keystream(&mut plain);
        let tail = [0xdd, 0xdd, 0xdd, 0xdd, dc.to_le_bytes()[0], dc.to_le_bytes()[1]];
        for (i, byte) in tail.into_iter().enumerate() {
            header[56 + i] = plain[56 + i] ^ byte;
        }
        header
    }

    #[test]
    fn relays_both_directions() {
        let header = header(-4);
        let mut session = Session::accept(&SECRET, &header);
        assert_eq!((session.dc(), session.media()), (4, true));
        assert!(!session.to_upstream(&mut [0; 4]) && !session.to_client(&mut [0; 4]));

        let (mut client_encrypt, mut client_decrypt) = ciphers(&header, Some(&SECRET));
        client_encrypt.apply_keystream(&mut [0; HEADER]);
        for start in [9, 90] {
            let random = std::array::from_fn(|i| (i * 3 + start) as u8);
            let sent = session.connect(&random).unwrap();
            assert_eq!(sent[..56], random[..56]);
            let (mut server_decrypt, mut server_encrypt) = ciphers(&sent, None);
            let mut plain = sent;
            server_decrypt.apply_keystream(&mut plain);
            assert_eq!(plain[56..62], [0xdd, 0xdd, 0xdd, 0xdd, 0xfc, 0xff]);

            for size in [1, 15, 4096] {
                let text = vec![size as u8; size];
                let mut data = text.clone();
                client_encrypt.apply_keystream(&mut data);
                session.from_client(&mut data);
                assert_eq!(data, text);
                assert!(session.to_upstream(&mut data));
                server_decrypt.apply_keystream(&mut data);
                assert_eq!(data, text);
                server_encrypt.apply_keystream(&mut data);
                assert!(session.to_client(&mut data));
                client_decrypt.apply_keystream(&mut data);
                assert_eq!(data, text);
            }
        }
    }

    #[test]
    fn maps_data_centers_and_rejects_reserved_headers() {
        for (raw, dc, media) in [
            (1, 1, false), (5, 5, false), (-3, 3, true), (203, 2, false), (-203, 2, true),
            (0, 2, false), (6, 2, false), (i16::MIN, 2, true),
        ] {
            let session = Session::accept(&SECRET, &header(raw));
            assert_eq!((session.dc(), session.media()), (dc, media), "{raw}");
        }
        let mut session = Session::accept(&SECRET, &header(1));
        for prefix in [
            &b"HEAD"[..], b"POST", b"GET ", &[0xef], &[0xee; 4], &[0xdd; 4], &[0x16, 3, 1, 2],
            &[1, 2, 3, 4, 0, 0, 0, 0],
        ] {
            let mut random = [1; HEADER];
            random[..prefix.len()].copy_from_slice(prefix);
            assert!(session.connect(&random).is_none());
        }
        assert!(session.connect(&[1; HEADER]).is_some());
    }

    #[test]
    fn orders_hosts_and_reads_endpoint() {
        let list = |dc, media, preferred| {
            hosts(dc, media, "kws", "-1", "web.telegram.org", preferred)
                .iter()
                .map(|host| host.trim_end_matches(".web.telegram.org").to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(list(2, false, "venus.web.telegram.org"), ["kws2", "kws2-1", "venus"]);
        assert_eq!(list(9, true, ""), ["kws5-1", "kws5", "flora-1", "flora"]);
        assert_eq!(
            list(1, true, "pluto-1.web.telegram.org"),
            ["pluto-1", "kws1-1", "kws1", "pluto"]
        );
        assert_eq!(hosts(1, true, "kws", "", "a.org", ""), ["kws1.a.org", "pluto.a.org"]);

        let found = endpoint("x = f'wss://zws{dc}-1.web.telegram.org/apiws_test?'\n'/apiws'");
        assert_eq!(found.path.as_deref(), Some("/apiws_test"));
        assert_eq!(found.server, Some(("zws".into(), "web.telegram.org".into())));
        assert_eq!(endpoint("https://evil.example/{dc}.telegram.org.evil"), Endpoint::default());
    }
}

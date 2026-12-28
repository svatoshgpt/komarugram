//! The addresses Telegram gives through other services when its own can't be
//! reached, and the answers of DNS over HTTPS. RSA stays in OpenSSL.

use std::cmp::Reverse;
use std::sync::OnceLock;

use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, KeyInit};
use aes::Aes256;
use regex::Regex;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::json;
use crate::log::log;
use crate::session::tl_bytes;

const TXT: i64 = 16;
const SIZE: usize = 256;
const BASE64_SIZE: usize = 344;

const CONFIG: u32 = 0x5a59_2a6c;
const RULE: u32 = 0x4679_b65f;
const IP_PORT: u32 = 0xd433_ad73;
const IP_PORT_SECRET: u32 = 0x3798_2646;
const VECTOR: u32 = 0x1cb5_c415;

#[derive(Debug, PartialEq)]
pub struct Answer {
    pub data: String,
    /// In seconds.
    pub ttl: i64,
}

/// The records of a DNS answer in JSON, of one type or all of them.
pub fn dns(data: &[u8], kind: Option<i64>) -> Vec<Answer> {
    if data.is_empty() {
        return vec![];
    }
    let root = json::object(data);
    let Some(list) = root.as_ref().and_then(|root| root["Answer"].as_array()) else {
        log!("Config Error: Could not find Answer in dns response JSON.");
        return vec![];
    };
    let round = |value: &Value| value.as_f64().map(|value| value.round() as i64);
    list.iter()
        .filter(|entry| kind.is_none() || round(&entry["type"]) == kind)
        .filter_map(|entry| {
            let data = entry["data"].as_str()?.to_owned();
            Some(Answer { data, ttl: round(&entry["TTL"]).unwrap_or(0) })
        })
        .collect()
}

#[derive(Clone, Copy)]
pub enum Source {
    Dns,
    Remote,
    Realtime,
    FireStore,
}

fn encoded(source: Source, data: &[u8]) -> Vec<u8> {
    let text = |value: Option<&Value>| {
        value.and_then(Value::as_str).unwrap_or_default().as_bytes().to_vec()
    };
    match source {
        Source::Dns => {
            // Of parts with the same length the last one goes first.
            let mut parts = dns(data, Some(TXT));
            parts.reverse();
            parts.sort_by_key(|part| Reverse(part.data.encode_utf16().count()));
            parts.into_iter().flat_map(|part| part.data.into_bytes()).collect()
        }
        Source::Remote => {
            text(json::object(data).as_ref().map(|root| &root["entries"]["ipconfigv3"]))
        }
        Source::Realtime => {
            let inner = data.strip_prefix(b"\"").and_then(|data| data.strip_suffix(b"\""));
            inner.unwrap_or_default().to_vec()
        }
        Source::FireStore => {
            text(json::object(data).as_ref().map(|root| &root["fields"]["data"]["stringValue"]))
        }
    }
}

/// The encrypted config from a service's answer.
pub fn extract(source: Source, data: &[u8]) -> Option<[u8; SIZE]> {
    let encoded = encoded(source, data);
    let mut size = 0;
    let mut bits = 0u32;
    let mut count = 0;
    let mut result = Vec::with_capacity(SIZE + 2);
    for byte in encoded {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                size += 1;
                continue;
            }
            _ => continue,
        };
        size += 1;
        if size > BASE64_SIZE {
            break;
        }
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            result.push((bits >> count) as u8);
        }
    }
    if size != BASE64_SIZE {
        log!("Config Error: Bad data size {size} required {BASE64_SIZE}");
        return None;
    }
    let result = result.try_into().ok();
    if result.is_none() {
        log!("Config Error: Bad decoded size, required {SIZE}");
    }
    result
}

#[derive(Debug, PartialEq, Eq)]
pub struct Address {
    pub dc: i32,
    pub ip: String,
    pub port: i32,
    pub secret: Vec<u8>,
}

/// Rules like "+7,-79,", an empty one is for all phones.
fn phone_matches(phone: &str, rules: &str) -> bool {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    let mut result = false;
    for rule in rules.split(',') {
        if rule.is_empty() {
            result = true;
        } else if rule.strip_prefix('+').is_some_and(|prefix| digits.starts_with(prefix)) {
            result = true;
        } else if rule.strip_prefix('-').is_some_and(|prefix| digits.starts_with(prefix)) {
            return false;
        }
    }
    result
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn id(&mut self) -> Option<u32> {
        let (now, later) = self.0.split_first_chunk::<4>()?;
        self.0 = later;
        Some(u32::from_le_bytes(*now))
    }

    fn int(&mut self) -> Option<i32> {
        self.id().map(|value| value as i32)
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let (now, later) = tl_bytes(self.0)?;
        self.0 = later;
        Some(now)
    }

    fn vector<T>(&mut self, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = match self.id()? {
            VECTOR => self.id()?,
            count => count,
        };
        (0..count).map(|_| read(self)).collect()
    }
}

struct Rule {
    phones: String,
    addresses: Vec<Address>,
}

fn read_address(from: &mut Reader, dc: i32) -> Option<Address> {
    let kind = from.id()?;
    let ip = std::net::Ipv4Addr::from(from.id()?).to_string();
    let port = from.int()?;
    let secret = match kind {
        IP_PORT => vec![],
        IP_PORT_SECRET => from.bytes()?.to_vec(),
        _ => return None,
    };
    Some(Address { dc, ip, port, secret })
}

fn read_rule(from: &mut Reader) -> Option<Rule> {
    if from.id()? != RULE {
        return None;
    }
    let phones = String::from_utf8_lossy(from.bytes()?).into_owned();
    let dc = from.int()?;
    let addresses = from.vector(|from| read_address(from, dc))?;
    Some(Rule { phones, addresses })
}

fn read(from: &mut Reader) -> Option<(i32, i32, Vec<Rule>)> {
    if from.id()? != CONFIG {
        return None;
    }
    Some((from.int()?, from.int()?, from.vector(read_rule)?))
}

/// The addresses for that phone from the config after RSA, nothing when the
/// config is wrong or old.
pub fn open(source: &[u8; SIZE], now: i32, phone: &str) -> Option<Vec<Address>> {
    const DATA: usize = SIZE - 32 - 16;

    let cipher = Aes256::new(GenericArray::from_slice(&source[..32]));
    let mut data = [0; SIZE - 32];
    for (i, block) in data.chunks_exact_mut(16).enumerate() {
        block.copy_from_slice(&source[32 + i * 16..48 + i * 16]);
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
        // The first block is mixed with the end of the key.
        for (byte, before) in block.iter_mut().zip(&source[16 + i * 16..]) {
            *byte ^= before;
        }
    }
    let (data, digest) = data.split_at(DATA);
    if Sha256::digest(data)[..16] != *digest {
        log!("Config Error: Bad digest.");
        return None;
    }
    let mut from = Reader(data);
    let length = from.id()? as usize;
    if length == 0 || length > DATA || length % 4 != 0 {
        log!("Config Error: Bad length {length}.");
        return None;
    }
    let Some((date, expires, rules)) = read(&mut from) else {
        log!("Config Error: Could not read configSimple.");
        return None;
    };
    if from.0.len() != DATA - length {
        log!("Config Error: Bad read length {}, should be {}.", from.0.len(), DATA - length);
        return None;
    } else if now > expires {
        log!("Config Error: Bad date frame for simple config: {date}-{expires}, our time is {now}.");
        return None;
    } else if rules.is_empty() {
        log!("Config Error: Empty simple config received.");
        return None;
    }
    let matching = rules.into_iter().filter(|rule| phone_matches(phone, &rule.phones));
    Some(matching.flat_map(|rule| rule.addresses).collect())
}

/// The unix time from "Wed, 10 Jul 2019 14:33:38 GMT".
pub fn http_date(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    static DATE: OnceLock<Regex> = OnceLock::new();
    let date = DATE.get_or_init(|| {
        Regex::new(r"(?-u:\w\w\w, (\d\d) (\w\w\w) (\d\d\d\d) (\d\d):(\d\d):(\d\d) GMT)")
            .expect("the date pattern is right")
    });
    let found = date.captures(text)?;
    let number = |i: usize| found[i].parse::<i64>().ok();
    let month = MONTHS.iter().position(|name| *name == &found[2])? as i64 + 1;
    let (day, year) = (number(1)?, number(3)?);
    let (hour, minute, second) = (number(4)?, number(5)?, number(6)?);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if year == 0 || !(1..=days).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    // Years start in March, so a leap day is the last one.
    let shifted = if month > 2 { year } else { year - 1 };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let since = shifted * 365 + shifted / 4 - shifted / 100 + shifted / 400 + in_year - 719_468;
    Some(((since * 24 + hour) * 60 + minute) * 60 + second)
}

/// The type and the description of an RPC error, nothing when the text is
/// something else.
pub fn rpc_error(text: &str) -> Option<(&str, &str)> {
    static ERROR: OnceLock<Regex> = OnceLock::new();
    let error = ERROR.get_or_init(|| {
        Regex::new(r"(?ms)^([A-Z0-9_]+)(: .*)?$").expect("the error pattern is right")
    });
    let found = error.captures(text)?;
    let kind = found.get(1)?.as_str();
    Some((kind, found.get(2).map_or("", |description| &description.as_str()[2..])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockEncrypt;

    fn tl(data: &mut Vec<u8>, value: &[u8]) {
        data.push(value.len() as u8);
        data.extend(value);
        data.resize(data.len().next_multiple_of(4), 0);
    }

    fn ints(data: &mut Vec<u8>, values: &[u32]) {
        values.iter().for_each(|value| data.extend(value.to_le_bytes()));
    }

    fn sealed(change: impl FnOnce(&mut Vec<u8>)) -> [u8; SIZE] {
        let mut data = vec![];
        ints(&mut data, &[0, CONFIG, 100, 200, 2, RULE]);
        tl(&mut data, b"+7,-79");
        ints(&mut data, &[2, 1, IP_PORT, 0x0102_0304, 443, RULE]);
        tl(&mut data, b"");
        ints(&mut data, &[4, 1, IP_PORT_SECRET, 0xff00_0001, 80]);
        tl(&mut data, b"0123456789abcdef");
        let length = data.len() as u32;
        data[..4].copy_from_slice(&length.to_le_bytes());
        change(&mut data);
        data.resize(208, 5);
        let digest = Sha256::digest(&data);
        data.extend(&digest[..16]);
        let mut result: [u8; SIZE] = std::array::from_fn(|i| i as u8);
        let cipher = Aes256::new(GenericArray::from_slice(&result[..32]));
        for i in 0..14 {
            let mut block: [u8; 16] = std::array::from_fn(|j| data[i * 16 + j] ^ result[16 + i * 16 + j]);
            cipher.encrypt_block(GenericArray::from_mut_slice(&mut block));
            result[32 + i * 16..48 + i * 16].copy_from_slice(&block);
        }
        result
    }

    #[test]
    fn opens_configs() {
        let first = Address { dc: 2, ip: "1.2.3.4".into(), port: 443, secret: vec![] };
        let second =
            Address { dc: 4, ip: "255.0.0.1".into(), port: 80, secret: b"0123456789abcdef".into() };
        let config = sealed(|_| ());
        assert_eq!(open(&config, 200, "+7 (800)"), Some(vec![first, second]));
        assert_eq!(open(&config, 0, "+79").unwrap().len(), 1);
        assert_eq!(open(&config, 201, "+7"), None);
        assert_eq!(open(&sealed(|data| data[0] += 4), 0, ""), None);
        assert_eq!(open(&sealed(|data| data[0] = 255), 0, ""), None);
        assert_eq!(open(&sealed(|data| data[4] = 1), 0, ""), None);
        assert_eq!(open(&sealed(|data| data[16] = 200), 0, ""), None);
        let mut broken = config;
        broken[100] ^= 1;
        assert_eq!(open(&broken, 0, ""), None);
        for (phone, rules, good) in [
            ("7", "", true),
            ("7", "+8", false),
            ("7", "+8,+7", true),
            ("+7 9", "+7,-79,+", false),
            ("", "+", true),
            ("7", "7", false),
        ] {
            assert_eq!(phone_matches(phone, rules), good, "{phone} {rules}");
        }
    }

    #[test]
    fn extracts_configs() {
        let long = format!("{}==", "QUJD".repeat(85) + "QU");
        let expected: Vec<u8> = b"ABC".iter().copied().cycle().take(255).chain(*b"A").collect();
        let check = |source, data: String| {
            assert_eq!(extract(source, data.as_bytes()).unwrap()[..], expected);
        };
        check(Source::Realtime, format!("\"{long}\""));
        check(Source::Remote, format!(r#"{{"entries":{{"ipconfigv3":"{long}"}}}}"#));
        check(Source::FireStore, format!(r#"{{"fields":{{"data":{{"stringValue":"{long}"}}}}}}"#));
        let (a, b) = long.split_at(200);
        check(
            Source::Dns,
            format!(
                r#"{{"Answer":[{{"type":16,"data":"\"{b}\""}},{{"type":5,"data":"x"}},
                {{"data":"y"}},{{"type":16}},7,{{"type":16.0,"data":"{a}","TTL":9}}]}}"#
            ),
        );
        for wrong in ["", "\"", "\"QUJD\"", "{}", "[]"] {
            assert!(extract(Source::Realtime, wrong.as_bytes()).is_none());
            assert!(extract(Source::Dns, wrong.as_bytes()).is_none());
        }
        assert!(extract(Source::Realtime, format!("\"{}\"", "QUJD".repeat(86)).as_bytes()).is_none());

        let data = br#"{"Answer":[{"data":"1.1.1.1","TTL":59.6},{"data":"b","TTL":"5"},{"TTL":5}]}"#;
        let one = Answer { data: "1.1.1.1".into(), ttl: 60 };
        assert_eq!(dns(data, None), [one, Answer { data: "b".into(), ttl: 0 }]);
        assert_eq!(dns(data, Some(1)), []);
    }

    #[test]
    fn reads_dates() {
        for (text, time) in [
            ("Wed, 10 Jul 2019 14:33:38 GMT", Some(1_562_769_218)),
            ("Thu, 01 Jan 1970 00:00:00 GMT", Some(0)),
            ("Thu, 29 Feb 2024 23:59:59 GMT", Some(1_709_251_199)),
            ("Thu, 29 Feb 2023 23:59:59 GMT", None),
            ("Thu, 31 Dec 2026 24:00:00 GMT", None),
            ("Thu, 31 Foo 2026 20:00:00 GMT", None),
            ("Thu, 1 Dec 2026 20:00:00 GMT", None),
            ("", None),
        ] {
            assert_eq!(http_date(text), time, "{text}");
        }
    }

    #[test]
    fn splits_errors() {
        assert_eq!(rpc_error("FLOOD_WAIT_5"), Some(("FLOOD_WAIT_5", "")));
        assert_eq!(rpc_error("CLIENT_X: some\ntext"), Some(("CLIENT_X", "some\ntext")));
        assert_eq!(rpc_error("bad text"), None);
        assert_eq!(rpc_error("bad\nGOOD"), Some(("GOOD", "")));
        assert_eq!(rpc_error("GOOD:x"), None);
        assert_eq!(rpc_error(""), None);
    }
}

//! The addresses of Telegram data centers. The public keys stay in C++.

use std::collections::BTreeMap;
use std::net::IpAddr;

const VERSION: i32 = 2;
const SHIFT: i32 = 10_000;
const TEMPORARY: i32 = 1_000;
const MAX_IP: usize = 45;
const MAX_SECRET: usize = 32;

pub const IPV6: i32 = 1;
pub const MEDIA_ONLY: i32 = 1 << 1;
pub const TCPO_ONLY: i32 = 1 << 2;
pub const CDN: i32 = 1 << 3;
pub const STATIC: i32 = 1 << 4;
pub const SECRET: i32 = 1 << 10;

type BuiltIn = [(i32, &'static str)];

const MAIN: &BuiltIn = &[
    (1, "149.154.175.50"),
    (2, "149.154.167.51"),
    (2, "95.161.76.100"),
    (3, "149.154.175.100"),
    (4, "149.154.167.91"),
    (5, "149.154.171.5"),
    (1, "2001:0b28:f23d:f001:0000:0000:0000:000a"),
    (2, "2001:067c:04e8:f002:0000:0000:0000:000a"),
    (3, "2001:0b28:f23d:f003:0000:0000:0000:000a"),
    (4, "2001:067c:04e8:f004:0000:0000:0000:000a"),
    (5, "2001:0b28:f23f:f005:0000:0000:0000:000a"),
];

const TEST: &BuiltIn = &[
    (1, "149.154.175.10"),
    (2, "149.154.167.40"),
    (3, "149.154.175.117"),
    (1, "2001:0b28:f23d:f001:0000:0000:0000:000e"),
    (2, "2001:067c:04e8:f002:0000:0000:0000:000e"),
    (3, "2001:0b28:f23d:f003:0000:0000:0000:000e"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub id: i32,
    pub flags: i32,
    pub port: i32,
    pub ip: Vec<u8>,
    pub secret: Vec<u8>,
}

impl Endpoint {
    fn same_address(&self, other: &Endpoint) -> bool {
        self.ip == other.ip && self.port == other.port
    }
}

/// A public key of a CDN data center.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key<'a> {
    pub id: i32,
    pub n: &'a [u8],
    pub e: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Regular,
    Temporary,
    MediaCluster,
    Cdn,
}

pub fn valid_secret(secret: &[u8]) -> bool {
    match secret.len() {
        0 | 16 => true,
        17 => secret[0] == 0xdd,
        size => size >= 21 && secret[0] == 0xee,
    }
}

fn is_temporary(id: i32) -> bool {
    id % SHIFT >= TEMPORARY
}

/// Downloads, group call streams, media exports and updates.
fn is_media_cluster(shifted: i32) -> bool {
    matches!(shifted / SHIFT, 0x10..=0x1f | 0x06 | 0x05 | 0x03)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, size: usize) -> Option<&'a [u8]> {
        let (now, later) = self.0.split_at_checked(size)?;
        self.0 = later;
        Some(now)
    }

    fn int(&mut self) -> Option<i32> {
        self.bytes(4)?.try_into().ok().map(i32::from_be_bytes)
    }

    fn limited(&mut self, limit: usize) -> Option<&'a [u8]> {
        let size = usize::try_from(self.int()?).ok().filter(|&size| size <= limit)?;
        self.bytes(size)
    }

    fn array(&mut self) -> Option<&'a [u8]> {
        match self.int()? {
            -1 => Some(&[]),
            size => self.bytes(size as u32 as usize),
        }
    }
}

#[derive(Clone, Default)]
pub struct Options(BTreeMap<i32, Vec<Endpoint>>);

impl Options {
    pub fn built_in(test: bool) -> Options {
        let mut result = Options::default();
        for &(id, ip) in if test { TEST } else { MAIN } {
            let flags = if ip.contains(':') { STATIC | IPV6 } else { STATIC };
            result.add(Endpoint { id, flags, port: 443, ip: ip.into(), secret: vec![] });
        }
        result
    }

    pub fn add(&mut self, endpoint: Endpoint) -> bool {
        let list = self.0.entry(endpoint.id).or_default();
        let added = !list.iter().any(|known| known.same_address(&endpoint));
        if added {
            list.push(endpoint);
        }
        added
    }

    /// Gives ids of data centers with other addresses. Nothing changes when
    /// the addresses are the same.
    pub fn update(&mut self, list: Vec<Endpoint>, overwrite: bool) -> Vec<i32> {
        if list.is_empty() {
            return vec![];
        }
        let mut next = if overwrite { Options::default() } else { self.clone() };
        for endpoint in list {
            next.add(endpoint);
        }
        let result = self.difference(&next);
        if !result.is_empty() {
            *self = next;
        }
        result
    }

    fn difference(&self, other: &Options) -> Vec<i32> {
        let same = |a: &Vec<Endpoint>, b: &Vec<Endpoint>| {
            a.len() == b.len() && a.iter().all(|one| b.iter().any(|two| one.same_address(two)))
        };
        let changed = |(id, list): (&i32, &Vec<Endpoint>)| {
            let equal = other.0.get(id).is_some_and(|now| same(list, now));
            (!equal).then_some(*id)
        };
        let added = other.0.keys().copied().filter(|id| !self.0.contains_key(id));
        let mut result: Vec<i32> = self.0.iter().filter_map(changed).chain(added).collect();
        result.sort_unstable();
        result
    }

    /// Takes everything from the other options, gives the changed ids.
    pub fn merge(&mut self, other: &mut Options) -> Vec<i32> {
        let mut result = vec![];
        for (id, list) in std::mem::take(&mut other.0) {
            let added = list.into_iter().filter(|one| self.add(one.clone())).count();
            if added > 0 {
                result.push(id);
            }
        }
        result
    }

    pub fn serialize(&self, keys: &[Key]) -> Vec<u8> {
        let saved = || self.0.iter().filter(|(&id, _)| !is_temporary(id)).flat_map(|(_, list)| list);
        let mut result = vec![];
        let int = |result: &mut Vec<u8>, value: i32| result.extend(value.to_be_bytes());
        int(&mut result, -VERSION);
        int(&mut result, saved().count() as i32);
        for endpoint in saved() {
            int(&mut result, endpoint.id);
            int(&mut result, endpoint.flags);
            int(&mut result, endpoint.port);
            for bytes in [&endpoint.ip, &endpoint.secret] {
                int(&mut result, bytes.len() as i32);
                result.extend(bytes);
            }
        }
        int(&mut result, keys.len() as i32);
        for key in keys {
            int(&mut result, key.id);
            for bytes in [key.n, key.e] {
                int(&mut result, if bytes.is_empty() { -1 } else { bytes.len() as i32 });
                result.extend(bytes);
            }
        }
        result
    }

    /// Replaces the addresses and gives the keys. The addresses before the
    /// wrong place stay when the data is wrong.
    pub fn read<'a>(&mut self, data: &'a [u8]) -> Option<Vec<Key<'a>>> {
        let mut from = Reader(data);
        let first = from.int()?;
        let version = if first < 0 { first.wrapping_neg() } else { 0 };
        let count = if version > 0 { from.int()? } else { first };
        self.0.clear();
        for _ in 0..u32::try_from(count).ok()? {
            let (id, flags, port) = (from.int()?, from.int()?, from.int()?);
            let ip = from.limited(MAX_IP).filter(|ip| !ip.is_empty())?.to_vec();
            let secret = if version > 0 { from.limited(MAX_SECRET)?.to_vec() } else { vec![] };
            self.add(Endpoint { id, flags, port, ip, secret });
        }
        let mut keys = vec![];
        if version > 1 && !from.0.is_empty() {
            for _ in 0..u32::try_from(from.int()?).ok()? {
                keys.push(Key { id: from.int()?, n: from.array()?, e: from.array()? });
            }
        }
        Some(keys)
    }

    /// Data centers that are worth a config request.
    pub fn config_ids(&self) -> Vec<i32> {
        self.0
            .iter()
            .filter(|(&id, list)| list[0].flags & CDN == 0 && !is_temporary(id))
            .map(|(&id, _)| id)
            .collect()
    }

    pub fn kind(&self, shifted: i32) -> Kind {
        let id = shifted % SHIFT;
        let is_cdn = || self.0.iter().any(|(key, list)| key % SHIFT == id && list[0].flags & CDN != 0);
        let has_media = || {
            self.0.get(&id).is_some_and(|list| list.iter().any(|one| one.flags & MEDIA_ONLY != 0))
        };
        if is_temporary(shifted) {
            Kind::Temporary
        } else if is_cdn() {
            Kind::Cdn
        } else if is_media_cluster(shifted) && has_media() {
            Kind::MediaCluster
        } else {
            Kind::Regular
        }
    }

    /// Where to connect, by [IPv6][HTTP].
    pub fn lookup(&self, id: i32, kind: Kind, through_proxy: bool) -> [[Vec<&Endpoint>; 2]; 2] {
        let mut result: [[Vec<&Endpoint>; 2]; 2] = Default::default();
        for endpoint in self.0.get(&id).into_iter().flatten() {
            let has = |flag: i32| endpoint.flags & flag != 0;
            if (kind == Kind::Cdn && !has(CDN))
                || (kind != Kind::MediaCluster && has(MEDIA_ONLY))
                || !valid_secret(&endpoint.secret)
            {
                continue;
            }
            let list = &mut result[usize::from(has(IPV6))];
            list[0].push(endpoint);
            if !has(TCPO_ONLY | SECRET) {
                list[1].push(endpoint);
            }
        }
        for list in result.iter_mut().flatten() {
            let mut prefer = |flag: i32| {
                if list.iter().any(|endpoint| endpoint.flags & flag != 0) {
                    list.retain(|endpoint| endpoint.flags & flag != 0);
                }
            };
            if kind == Kind::MediaCluster {
                prefer(MEDIA_ONLY);
            }
            if through_proxy {
                prefer(STATIC);
            }
        }
        result
    }

    /// The .tdesktop-endpoints format.
    pub fn to_text(&self) -> String {
        let mut result = String::new();
        for endpoint in self.0.values().flatten() {
            let ip = String::from_utf8_lossy(&endpoint.ip);
            result += &format!("{} {ip} {}", endpoint.id, endpoint.port);
            for (flag, name) in [(TCPO_ONLY, " tcpo_only"), (MEDIA_ONLY, " media_only")] {
                if endpoint.flags & flag != 0 {
                    result += name;
                }
            }
            result.push('\n');
        }
        result
    }
}

fn parse_line(line: &str) -> Option<Option<Endpoint>> {
    let mut parts =
        line.split(|c: char| c.is_ascii_whitespace() || c == '\x0b').filter(|part| !part.is_empty());
    let id = match parts.next() {
        None => return Some(None),
        Some(comment) if comment.starts_with('#') => return Some(None),
        Some(id) => id.parse().ok().filter(|id| (1..SHIFT).contains(id))?,
    };
    let ip = parts.next()?;
    let port = parts.next()?.parse().ok().filter(|&port: &i32| port > 0)?;
    let address: IpAddr = match ip.split_once('%') {
        Some((address, _)) if address.contains(':') => address.parse().ok()?,
        _ => ip.parse().ok()?,
    };
    let mut flags = if address.is_ipv6() { IPV6 } else { 0 };
    for option in parts.take_while(|part| !part.starts_with('#')) {
        flags |= match option {
            "tcpo_only" => TCPO_ONLY,
            "media_only" => MEDIA_ONLY,
            _ => return None,
        };
    }
    Some(Some(Endpoint { id, flags, port, ip: ip.into(), secret: vec![] }))
}

/// Gives the wrong line when there is one, an empty one when there are no
/// addresses.
pub fn parse_text(text: &str) -> Result<Vec<Endpoint>, &str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut result = vec![];
    for line in text.lines() {
        result.extend(parse_line(line).ok_or(line)?);
    }
    if result.is_empty() {
        return Err("");
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(id: i32, flags: i32, ip: &str, port: i32, secret: &[u8]) -> Endpoint {
        Endpoint { id, flags, port, ip: ip.into(), secret: secret.into() }
    }

    #[test]
    fn built_in_addresses() {
        let main = Options::built_in(false);
        assert_eq!(main.config_ids(), [1, 2, 3, 4, 5]);
        assert_eq!(main.lookup(2, Kind::Regular, false).map(|x| x.map(|x| x.len())), [[2, 2], [1, 1]]);
        assert_eq!(Options::built_in(true).config_ids(), [1, 2, 3]);
        for list in main.0.values() {
            for one in list {
                let ip: IpAddr = std::str::from_utf8(&one.ip).unwrap().parse().unwrap();
                assert_eq!(ip.is_ipv6(), one.flags & IPV6 != 0);
            }
        }
    }

    #[test]
    fn notices_changes() {
        let mut options = Options::default();
        let a = endpoint(1, 0, "1.1.1.1", 443, &[]);
        let b = endpoint(1, 0, "1.1.1.1", 80, &[]);
        let c = endpoint(7, 0, "1.1.1.1", 443, &[]);
        assert_eq!(options.update(vec![a.clone(), c.clone(), a.clone()], true), [1, 7]);
        assert!(options.update(vec![], true).is_empty());
        assert!(options.update(vec![c.clone(), a.clone()], true).is_empty());
        assert_eq!(options.update(vec![b.clone()], false), [1]);
        assert_eq!(options.update(vec![b.clone(), a.clone()], true), [7]);
        let mut other = Options::default();
        other.update(vec![b, c], true);
        assert_eq!(options.merge(&mut other), [7]);
        assert!(other.0.is_empty());
        assert_eq!(options.config_ids(), [1, 7]);
    }

    #[test]
    fn keeps_the_file_format() {
        let mut options = Options::default();
        options.add(endpoint(2, SECRET, "1.2.3.4", 443, &[9; 16]));
        options.add(endpoint(1002, 0, "1.2.3.4", 443, &[]));
        let key = Key { id: 203, n: &[1, 2], e: &[] };
        let data = options.serialize(&[key]);
        let expected = [
            &[0xff, 0xff, 0xff, 0xfe, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 4, 0, 0, 0, 1, 0xbb, 0, 0, 0, 7][..],
            b"1.2.3.4",
            &[0, 0, 0, 16],
            &[9; 16],
            &[0, 0, 0, 1, 0, 0, 0, 203, 0, 0, 0, 2, 1, 2, 0xff, 0xff, 0xff, 0xff],
        ]
        .concat();
        assert_eq!(data, expected);

        let mut other = Options::built_in(false);
        assert_eq!(other.read(&data), Some(vec![key]));
        assert_eq!(other.0.into_values().flatten().collect::<Vec<_>>(), options.0[&2]);
        for size in 0..data.len() {
            // Older versions wrote no keys.
            let good = size == data.len() - 18;
            assert_eq!(Options::default().read(&data[..size]).is_some(), good, "{size}");
        }
        let old = [&[0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 80, 0, 0, 0, 1][..], b"x"].concat();
        assert_eq!(options.read(&old), Some(vec![]));
        assert_eq!(options.config_ids(), [3]);
    }

    #[test]
    fn chooses_addresses() {
        let mut options = Options::default();
        options.add(endpoint(2, 0, "a", 1, &[]));
        options.add(endpoint(2, MEDIA_ONLY, "b", 1, &[]));
        options.add(endpoint(2, STATIC | TCPO_ONLY, "c", 1, &[]));
        options.add(endpoint(2, SECRET, "d", 1, &[1; 17]));
        options.add(endpoint(203, CDN, "e", 1, &[]));
        let names = |kind, proxy| {
            let found = options.lookup(2, kind, proxy);
            let name = |list: &Vec<&Endpoint>| list.iter().map(|x| x.ip[0] as char).collect::<String>();
            [name(&found[0][0]), name(&found[0][1])]
        };
        assert_eq!(names(Kind::Regular, false), ["ac", "a"]);
        assert_eq!(names(Kind::Regular, true), ["c", "a"]);
        assert_eq!(names(Kind::MediaCluster, false), ["b", "b"]);
        assert_eq!(names(Kind::Cdn, false), ["", ""]);
        for (id, kind) in [
            (2, Kind::Regular),
            (1002, Kind::Temporary),
            (203, Kind::Cdn),
            (100_203, Kind::Cdn),
            (160_002, Kind::MediaCluster),
            (310_002, Kind::MediaCluster),
            (320_002, Kind::Regular),
            (160_004, Kind::Regular),
        ] {
            assert_eq!(options.kind(id), kind, "{id}");
        }
        assert_eq!(options.config_ids(), [2]);
    }

    #[test]
    fn reads_endpoints_text() {
        let text = "\u{feff}# list\r\n\r\n2 1.2.3.4 443 tcpo_only # x\n 3\t::1  80 media_only\n";
        let mut options = Options::default();
        options.update(parse_text(text).unwrap(), true);
        assert_eq!(options.to_text(), "2 1.2.3.4 443 tcpo_only\n3 ::1 80 media_only\n");
        assert_eq!(options.0[&3][0].flags, IPV6 | MEDIA_ONLY);
        for line in ["2 1.2.3.4", "0 1.2.3.4 1", "10000 1.2.3.4 1", "1 host 1", "1 1.2.3.4 0", "1 1.2.3.4 1 x"] {
            assert_eq!(parse_text(line), Err(line));
        }
        assert_eq!(parse_text("# nothing"), Err(""));
    }
}

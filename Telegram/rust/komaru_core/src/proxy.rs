//! Proxy secrets, WEB proxy paths and proxy links.

use hmac::{Hmac, Mac};
use sha2::Sha256;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Valid = 0,
    Unsupported = 1,
    IncorrectSecret = 2,
    Invalid = 3,
}

fn ascii(c: u16) -> u8 {
    u8::try_from(c).unwrap_or(0)
}

fn is_hex(text: &[u16]) -> bool {
    text.len() >= 32 && text.len() % 2 == 0 && text.iter().all(|&c| ascii(c).is_ascii_hexdigit())
}

fn base64_inner(text: &[u16]) -> Option<&[u16]> {
    if text.len() < 22 || text.len() % 4 == 1 {
        return None;
    }
    let padding = text.iter().rev().take(2).take_while(|&&c| c == u16::from(b'=')).count();
    let inner = &text[..text.len() - padding];
    inner
        .iter()
        .all(|&c| ascii(c).is_ascii_alphanumeric() || matches!(ascii(c), b'_' | b'-'))
        .then_some(inner)
}

pub fn status(text: &[u16]) -> Status {
    if is_hex(text) {
        let prefix = [ascii(text[0]).to_ascii_lowercase(), ascii(text[1]).to_ascii_lowercase()];
        return match (text.len() / 2, &prefix) {
            (16, _) | (17, b"dd") | (21.., b"ee") => Status::Valid,
            _ => Status::Unsupported,
        };
    }
    let Some(inner) = base64_inner(text) else {
        return Status::Invalid;
    };
    match (inner.len() * 3 / 4, ascii(text[0]), ascii(text[1])) {
        (..=15, ..) => Status::Invalid,
        (16, ..) | (17, b'3', b'Q'..=b'Z' | b'a'..=b'f') | (21.., b'7', b'g'..=b'v') => {
            Status::Valid
        }
        (21.., b'e' | b'E', b'e' | b'E') => Status::IncorrectSecret,
        _ => Status::Unsupported,
    }
}

pub fn secret(text: &[u16]) -> Vec<u8> {
    let digit = |c: u16| char::from(ascii(c)).to_digit(16).unwrap_or(0) as u8;
    if is_hex(text) {
        return text.chunks_exact(2).map(|c| digit(c[0]) * 16 + digit(c[1])).collect();
    }
    base64_inner(text).and_then(decode_base64).unwrap_or_default()
}

fn decode_base64(text: &[u16]) -> Option<Vec<u8>> {
    let mut result = Vec::new();
    let (mut buffer, mut bits) = (0u32, 0);
    for &c in text {
        let value = match ascii(c) {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'a'..=b'z' => c - b'a' + 26,
            c @ b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            result.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(result)
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut result = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().fold(0, |value, &byte| (value << 8) | usize::from(byte))
            << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            result.push(char::from(ALPHABET[(value >> (18 - 6 * i)) & 63]));
        }
    }
    result
}

/// Whether an ASCII host after IDNA may serve a WEB proxy: a domain name with
/// a dot and never an IP address, by the WHATWG "ends in a number" rule.
pub fn web_host(host: &[u16]) -> bool {
    let label = |label: &[u16]| {
        let dash = |c: Option<&u16>| c == Some(&u16::from(b'-'));
        (1..=63).contains(&label.len())
            && !dash(label.first())
            && !dash(label.last())
            && label.iter().all(|&c| ascii(c).is_ascii_alphanumeric() || ascii(c) == b'-')
    };
    let mut labels = host.split(|&c| c == u16::from(b'.'));
    let last = labels.clone().next_back().unwrap_or_default();
    let numeric = match last {
        [zero, x, hex @ ..] if ascii(*zero) == b'0' && matches!(ascii(*x), b'x' | b'X') => {
            hex.iter().all(|&c| ascii(c).is_ascii_hexdigit())
        }
        digits => digits.iter().all(|&c| ascii(c).is_ascii_digit()),
    };
    host.len() <= 253 && labels.clone().count() > 1 && labels.all(label) && !numeric
}

/// The key a WEB proxy bridge asks for. A base path has its own context, so a
/// key for one path does not open another.
pub fn capability(host: &str, path: &str, key: &[u8]) -> Option<String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).ok()?;
    if path.is_empty() {
        mac.update(b"tdesktop-web-proxy-bridge-v1\n");
        mac.update(host.as_bytes());
    } else {
        mac.update(b"tdesktop-web-proxy-bridge-v2\n");
        mac.update(host.as_bytes());
        mac.update(b"\n");
        mac.update(path.as_bytes());
    }
    Some(base64(&mac.finalize().into_bytes()))
}

const LINK_MARKER: u8 = 0x70;

/// The marked form of a secret for a link that carries a base path.
pub fn encode_link_secret(text: &[u16]) -> Option<String> {
    let mut bytes = secret(text);
    if bytes.is_empty() {
        return None;
    }
    bytes.insert(0, LINK_MARKER);
    Some(base64(&bytes))
}

/// The secret in hex behind a marked link value.
pub fn decode_link_secret(text: &[u16]) -> Option<String> {
    let padding = text.iter().rev().take(2).take_while(|&&c| c == u16::from(b'=')).count();
    if padding > 0 && text.len() % 4 != 0 {
        return None;
    }
    let bytes = decode_base64(&text[..text.len() - padding])?;
    match bytes.split_first() {
        Some((&LINK_MARKER, secret)) if secret.len() >= 16 => {
            Some(secret.iter().map(|byte| format!("{byte:02x}")).collect())
        }
        _ => None,
    }
}

/// The canonical part of a WEB proxy base path, empty for the host root.
pub fn base_path(text: &[u16]) -> Option<std::ops::Range<usize>> {
    let space = |c: &u16| char::from_u32(u32::from(*c)).is_some_and(char::is_whitespace);
    let slash = u16::from(b'/');
    let Some(mut start) = text.iter().position(|c| !space(c)) else {
        return Some(0..0);
    };
    let mut end = text.iter().rposition(|c| !space(c)).map_or(start, |i| i + 1);
    if text[start] == slash {
        start += 1;
    }
    if start < end && text[end - 1] == slash {
        end -= 1;
    }
    let path = &text[start..end];
    let segment = |part: &[u16]| {
        part.first().is_some_and(|&c| ascii(c).is_ascii_alphanumeric())
            && part
                .iter()
                .all(|&c| ascii(c).is_ascii_alphanumeric() || matches!(ascii(c), b'-' | b'_'))
    };
    (path.is_empty() || (path.len() <= 128 && path.split(|&c| c == slash).all(segment)))
        .then_some(start..end)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Mtproto { secret: String },
    Socks5 { user: String, password: String },
    Http { user: String, password: String },
    /// The server is a site and may have a path on it.
    Web { path: String, secret: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    pub server: String,
    pub port: u16,
    pub kind: Kind,
}

fn decode(text: &str) -> Option<String> {
    let mut result = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            result.push(byte);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        result.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(result).ok()
}

fn strip<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())?
        .eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn endpoint(text: &str) -> Option<(&str, &str)> {
    if let Some(rest) = text.strip_prefix('[') {
        let (host, port) = rest.split_once("]:")?;
        return Some((host, port));
    }
    text.split_once(':')
}

/// Checks what was entered by hand.
pub fn build(server: &str, port: &str, kind: Kind) -> Option<Proxy> {
    let port = port.parse().ok().filter(|&port| port != 0)?;
    let bad = |c: char| c.is_whitespace() || c.is_control() || "/?#@".contains(c);
    if server.is_empty() || server.contains(bad) {
        return None;
    }
    if let Kind::Mtproto { secret } | Kind::Web { secret, .. } = &kind {
        if status(&secret.encode_utf16().collect::<Vec<_>>()) != Status::Valid {
            return None;
        }
    }
    Some(Proxy { server: server.to_owned(), port, kind })
}

fn mtproto(secret: &str) -> Kind {
    Kind::Mtproto { secret: secret.replace('+', "-").replace('/', "_") }
}

/// The address of a site with an optional path, for a WEB proxy.
pub fn web(address: &str, secret: &str) -> Option<Proxy> {
    let address = address.trim();
    let address =
        strip(address, "https://").or_else(|| strip(address, "http://")).unwrap_or(address);
    let (host, path) = address.split_once('/').unwrap_or((address, ""));
    let host = host.to_lowercase();
    if !web_host(&host.encode_utf16().collect::<Vec<_>>()) {
        return None;
    }
    let path: Vec<u16> = path.encode_utf16().collect();
    let path = String::from_utf16(&path[base_path(&path)?]).ok()?;
    build(&host, "443", Kind::Web { path, secret: secret.trim().to_owned() })
}

fn web_query(query: &str) -> Option<Proxy> {
    let query = query.split('#').next()?;
    let field = |name: &str| {
        let mut parts = query.split('&').filter_map(|part| part.split_once('='));
        parts.find(|(key, _)| key.eq_ignore_ascii_case(name)).and_then(|(_, value)| decode(value))
    };
    let server = field("server").or_else(|| field("host"))?;
    let secret = field("secret")?.replace('+', "-").replace('/', "_");
    // A marked secret is for a site with a path, a plain one is for the root.
    let marked = decode_link_secret(&secret.encode_utf16().collect::<Vec<_>>());
    let proxy = web(&server, marked.as_deref().unwrap_or(&secret))?;
    let with_path = matches!(&proxy.kind, Kind::Web { path, .. } if !path.is_empty());
    (marked.is_some() || !with_path).then_some(proxy)
}

fn encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut result, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            result.push(char::from(byte));
        } else {
            result += &format!("%{byte:02X}");
        }
        result
    })
}

/// What goes after `tg://` or `https://t.me/`, HTTP proxies have no links.
pub fn link(proxy: &Proxy) -> Option<String> {
    let Proxy { server, port, kind } = proxy;
    Some(match kind {
        Kind::Mtproto { secret } => format!("proxy?server={server}&port={port}&secret={secret}"),
        Kind::Socks5 { user, password } => {
            let mut result = format!("socks?server={server}&port={port}");
            for (name, value) in [("user", user), ("pass", password)] {
                if !value.is_empty() {
                    result += &format!("&{name}={}", encode(value));
                }
            }
            result
        }
        Kind::Http { .. } => return None,
        Kind::Web { path, secret } if path.is_empty() => {
            format!("webproxy?server={server}&secret={secret}")
        }
        Kind::Web { path, secret } => {
            let secret = encode_link_secret(&secret.encode_utf16().collect::<Vec<_>>())?;
            format!("webproxy?server={}&secret={secret}", encode(&format!("{server}/{path}")))
        }
    })
}

/// All the links in a text.
pub fn links(text: &str) -> Vec<Proxy> {
    text.split_whitespace().filter(|word| word.contains('?')).filter_map(parse).collect()
}

fn from_query(query: &str, socks: bool) -> Option<Proxy> {
    let query = query.split('#').next()?;
    let field = |name: &str| {
        query
            .split('&')
            .filter_map(|part| part.split_once('='))
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map_or(Some(String::new()), |(_, value)| decode(value))
    };
    let kind = if socks {
        Kind::Socks5 { user: field("user")?, password: field("pass")? }
    } else {
        mtproto(&field("secret")?)
    };
    build(&field("server")?, &field("port")?, kind)
}

/// Reads a Telegram proxy link, a socks5:// or http:// address,
/// "server:port:secret" or a bare SOCKS5 "server:port".
pub fn parse(text: &str) -> Option<Proxy> {
    let text = text.trim();
    let web = strip(text, "https://").or_else(|| strip(text, "http://")).unwrap_or(text);
    let link = strip(text, "tg://").or_else(|| {
        ["t.me/", "telegram.me/", "telegram.dog/"].iter().find_map(|host| strip(web, host))
    });
    if let Some(link) = link {
        if let Some(query) = strip(link, "webproxy?") {
            return web_query(query);
        }
        return strip(link, "proxy?")
            .map(|query| from_query(query, false))
            .or_else(|| strip(link, "socks?").map(|query| from_query(query, true)))?;
    }
    let socks = strip(text, "socks5://");
    if let Some(address) = socks.or_else(|| strip(text, "http://")) {
        let address = address.strip_suffix('/').unwrap_or(address);
        let (login, address) = address.rsplit_once('@').unwrap_or(("", address));
        let (user, password) = login.split_once(':').unwrap_or((login, ""));
        let (user, password) = (decode(user)?, decode(password)?);
        let (server, port) = endpoint(address)?;
        let kind = if socks.is_some() {
            Kind::Socks5 { user, password }
        } else {
            Kind::Http { user, password }
        };
        return build(server, port, kind);
    }
    let (server, rest) = endpoint(text)?;
    match rest.split_once(|c: char| c == ':' || c.is_whitespace()) {
        Some((port, secret)) => build(server, port, mtproto(secret.trim())),
        None => {
            let kind = Kind::Socks5 { user: String::new(), password: String::new() };
            build(server, rest, kind)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = "8561944064fc730cbfa4473562d8ec59";

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn classifies_and_decodes_secrets() {
        let check = |text: &str| status(&units(text));
        assert_eq!(check(PLAIN), Status::Valid);
        assert_eq!(check(&format!("DD{PLAIN}")), Status::Valid);
        assert_eq!(check(&format!("ee{PLAIN}676f6f676c65")), Status::Valid);
        assert_eq!(check(&format!("ab{PLAIN}")), Status::Unsupported);
        assert_eq!(check("cIVhlEBk_HMMv6RHNWLY7Fk"), Status::Unsupported);
        assert_eq!(check("7oVhlEBk_HMMv6RHNWLY7FlnLmNv"), Status::Valid);
        assert_eq!(check("eeVhlEBk_HMMv6RHNWLY7FlnLmNv"), Status::IncorrectSecret);
        for bad in ["", "abc", "ы561944064fc730cbfa4473562d8ec59", "ĳ561944064fc730cbfa4473562d8ec59"] {
            assert_eq!(check(bad), Status::Invalid);
            assert!(secret(&units(bad)).is_empty());
        }
        let bytes = secret(&units(PLAIN));
        assert_eq!((bytes.len(), bytes[0], bytes[15]), (16, 0x85, 0x59));
        assert_eq!(secret(&units("hWGUQGT8cwy_pEc1YtjsWQ==")), bytes);
        assert_eq!(secret(&units("cIVhlEBk_HMMv6RHNWLY7Fk"))[1..], bytes);
    }

    #[test]
    fn checks_web_hosts() {
        let long = format!("{}.example", "a".repeat(63));
        for host in ["proxy.example.com", "xn--bcher-kva.de", "1.example", "a.0xz", &long] {
            assert!(web_host(&units(host)), "{host}");
        }
        let label = format!("{}.example", "a".repeat(64));
        let total = format!("{}example", "abcdefgh.".repeat(28));
        for host in [
            "", "localhost", "127.0.0.1", "127.1", "0x7f.1", "0177.0.0.1", "1.2.3", "a.0x", "a.0xF",
            "site..example", ".example", "example.", "-a.example", "a-.example", "a_b.example",
            "site.example:443", "b\u{fc}cher.de", &label, &total,
        ] {
            assert!(!web_host(&units(host)), "{host}");
        }
    }

    #[test]
    fn computes_capabilities_and_link_secrets() {
        let plain: Vec<u8> = (0..16).collect();
        let padded = [&[0xdd], &plain[..]].concat();
        let path = "dobry-cola-super-app";
        for (path, key, expected) in [
            ("", &plain, "MHLEY5PmW1GWqJkSrlmJpvJUiLhBH_QKy6yKg8a0JPk"),
            ("", &padded, "IpJrt3e7sKtzPyoXy6w-Zj6GGEvsvclN66JzQEfPYLA"),
            (path, &plain, "hHz99Xs93EN1j91G9gpNepXwGNNt5YdAFkEVk_LlqdQ"),
            (path, &padded, "TGUkZaevsavLbHvlNWipnRoYxgzZ51ioWvbxgGT3wHo"),
        ] {
            assert_eq!(capability("proxy.example.com", path, key).unwrap(), expected);
        }

        let marked = "cIVhlEBk_HMMv6RHNWLY7Fk";
        assert_eq!(encode_link_secret(&units(PLAIN)).unwrap(), marked);
        assert_eq!(encode_link_secret(&units("bad")), None);
        assert_eq!(decode_link_secret(&units(marked)).as_deref(), Some(PLAIN));
        assert_eq!(decode_link_secret(&units(&format!("{marked}="))).as_deref(), Some(PLAIN));
        for bad in ["", PLAIN, "cIVh", "cIVhlEBk_HMMv6RHNWLY7Fk==", "cIVhlEBk=HMMv6RHNWLY7Fk="] {
            assert_eq!(decode_link_secret(&units(bad)), None, "{bad}");
        }
    }

    #[test]
    fn normalizes_web_paths() {
        let check = |text: &str| {
            let units = units(text);
            base_path(&units).map(|range| String::from_utf16(&units[range]).unwrap())
        };
        for (text, path) in [
            ("", ""),
            ("  ", ""),
            ("/", ""),
            ("//", ""),
            (" /dobry-cola-super-app/ ", "dobry-cola-super-app"),
            ("MixedCase", "MixedCase"),
            (" /two/segments/ ", "two/segments"),
        ] {
            assert_eq!(check(text).as_deref(), Some(path), "{text}");
        }
        for text in ["-lead", "with space", "empty//segment", "trailing//", "a/-lead", "dot.ted", ".."] {
            assert_eq!(check(text), None, "{text}");
        }
        assert!(check(&"a".repeat(128)).is_some());
        assert!(check(&"a".repeat(129)).is_none());
    }

    #[test]
    fn reads_links_and_addresses() {
        let local = Proxy {
            server: "127.0.0.1".into(),
            port: 666,
            kind: Kind::Mtproto { secret: PLAIN.into() },
        };
        for text in [
            format!("tg://proxy?server=127.0.0.1&port=666&secret={PLAIN}"),
            format!(" https://t.me/proxy?server=127.0.0.1&port=666&secret={PLAIN} "),
            format!("T.ME/proxy?port=666&server=127%2E0.0.1&secret={PLAIN}#x"),
            format!("127.0.0.1:666:{PLAIN}"),
            format!("127.0.0.1:666  {PLAIN}"),
        ] {
            assert_eq!(parse(&text).as_ref(), Some(&local), "{text}");
        }
        let login = |user: &str, password: &str| (user.to_owned(), password.to_owned());
        let (user, password) = login("me", "p@ss");
        assert_eq!(
            parse("socks5://me:p%40ss@[::1]:1080").unwrap(),
            Proxy { server: "::1".into(), port: 1080, kind: Kind::Socks5 { user, password } }
        );
        let (user, password) = login("", "");
        assert_eq!(
            parse("http://proxy.example:8080/").unwrap().kind,
            Kind::Http { user: user.clone(), password: password.clone() }
        );
        assert_eq!(parse("localhost:1080").unwrap().kind, Kind::Socks5 { user, password });
        for (address, secret) in [("site.example", PLAIN), ("site.example/some/path", PLAIN)] {
            let proxy = web(&format!("https://{address}/"), secret).unwrap();
            assert_eq!((&*proxy.server, proxy.port), ("site.example", 443));
            let shared = format!("https://t.me/{}", link(&proxy).unwrap());
            assert_eq!(parse(&shared), Some(proxy), "{shared}");
        }
        assert_eq!(parse(&format!("tg://webproxy?server=site.example/path&secret={PLAIN}")), None);
        assert!(web("127.0.0.1", PLAIN).is_none() && web("site.example", "zz").is_none());
        for text in [
            format!("proxy?server=127.0.0.1&port=666&secret={PLAIN}"),
            "socks?server=a.b&port=1080&user=me&pass=p%40ss%20%D1%8B".to_owned(),
            "socks?server=a.b&port=1080".to_owned(),
        ] {
            assert_eq!(link(&parse(&format!("tg://{text}")).unwrap()), Some(text));
        }
        assert_eq!(link(&parse("http://a.b:80").unwrap()), None);
        let list = format!("раз tg://socks?server=a&port=1\nдва t.me/proxy?server=b&port=2&secret={PLAIN} 1:2?");
        assert_eq!(links(&list).len(), 2);
        for bad in [
            "", "ы", "localhost", "localhost:0", "localhost:99999", ":1080", "https://example.com/",
            "tg://proxy?server=a&port=1", "tg://proxy?server=a&port=1&secret=zz",
            "tg://resolve?domain=a", "127.0.0.1:666:abc", "socks5://%zz@a:1", "a b:1",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}

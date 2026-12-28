//! Text clean-up and links with better previews.

use std::sync::OnceLock;

use regex::Regex;

/// Piles of combining marks and direction overrides, in UTF-16 units.
pub fn zalgo(units: &[u16]) -> Vec<(usize, usize)> {
    if units.iter().all(|&unit| unit < 0x300) {
        return Vec::new();
    }
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(
            r"\p{Mn}{3,}|[\u{202A}-\u{202E}\u{2066}-\u{2069}\u{200E}\u{200F}\u{061C}]",
        )
        .ok()
    });
    let Some(pattern) = pattern else {
        return Vec::new();
    };
    let text = String::from_utf16_lossy(units);
    let length = |part: &str| part.encode_utf16().count();
    let (mut offset, mut end) = (0, 0);
    pattern
        .find_iter(&text)
        .map(|found| {
            offset += length(&text[end..found.start()]);
            end = found.end();
            let result = (offset, length(found.as_str()));
            offset += result.1;
            result
        })
        .collect()
}

/// The mirror that gives a better preview for links to the host.
pub fn preview_host(host: &str) -> Option<String> {
    let host = host.to_lowercase();
    let mirror = match host.as_str() {
        "twitter.com" | "x.com" => "fixupx.com",
        "reddit.com" | "www.reddit.com" => "vxreddit.com",
        "instagram.com" | "www.instagram.com" => "kkclip.com",
        "pixiv.net" | "www.pixiv.net" => "phixiv.net",
        host if host == "tiktok.com" || host.ends_with(".tiktok.com") => {
            return Some(host.replace("tiktok.com", "kktiktok.com"));
        }
        _ => return None,
    };
    Some(mirror.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_zalgo() {
        let find = |text: &str| zalgo(&text.encode_utf16().collect::<Vec<_>>());
        assert!(find("plain й e\u{301}\u{302}").is_empty());
        assert_eq!(find("\u{1f600}a\u{301}\u{302}\u{303}\u{304}b\u{202e}\u{200f}"), [(3, 4), (8, 1), (9, 1)]);
        assert_eq!(zalgo(&[0xd800, 0x301, 0x301, 0x301, 0x41]), [(1, 3)]);
    }

    #[test]
    fn maps_preview_hosts() {
        for (host, mirror) in [
            ("X.com", "fixupx.com"),
            ("vm.tiktok.com", "vm.kktiktok.com"),
            ("www.reddit.com", "vxreddit.com"),
            ("instagram.com", "kkclip.com"),
            ("pixiv.net", "phixiv.net"),
        ] {
            assert_eq!(preview_host(host).as_deref(), Some(mirror));
        }
        for host in ["", "old.reddit.com", "nottiktok.com", "x.com.evil"] {
            assert_eq!(preview_host(host), None);
        }
    }
}

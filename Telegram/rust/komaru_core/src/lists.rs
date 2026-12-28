//! Badge and status lists of KomaruGram and the badge map of AyuGram.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::json::{self, id, list, strip_bom, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub rgb: u32,
    pub theme: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Badge {
    pub id: u64,
    pub alpha: u8,
    pub particles: Color,
    pub face: Color,
}

const DEFAULT_FACE: Color = Color { rgb: 0xffad32, theme: false };

fn lines(data: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(strip_bom(data))
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn color(text: Option<&&str>, fallback: Color) -> Color {
    let text = text.copied().unwrap_or_default().trim();
    if text.eq_ignore_ascii_case("#md3") {
        return Color { theme: true, ..fallback };
    }
    text.strip_prefix('#')
        .filter(|hex| hex.len() == 6 && hex.bytes().all(|c| c.is_ascii_hexdigit()))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map_or(fallback, |rgb| Color { rgb, theme: false })
}

/// Lines of "id,#particles,#face,alpha".
pub fn badges(data: &[u8]) -> Vec<Badge> {
    let mut result = Vec::new();
    for line in lines(data) {
        let parts: Vec<&str> = line.split(',').collect();
        let Some(id) = parts[0].trim().parse().ok().filter(|&id| id != 0) else {
            continue;
        };
        let particles = color(parts.get(1), DEFAULT_FACE);
        let face = color(parts.get(2), particles);
        let alpha = parts
            .get(3)
            .and_then(|text| text.trim().parse::<i32>().ok())
            .map_or(255, |alpha| alpha.clamp(0, 255) as u8);
        result.push(Badge { id, alpha, particles, face });
    }
    result
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct StatusRef {
    pub set: String,
    pub index: i32,
    pub id: u64,
    pub random: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    pub id: u64,
    pub refs: Vec<StatusRef>,
    pub period: i64,
    pub text: String,
}

fn status_ref(text: &str) -> Option<StatusRef> {
    if let Some(id) = text.parse().ok().filter(|&id| id != 0) {
        return Some(StatusRef { id, ..Default::default() });
    }
    static PACK: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = PACK.get_or_init(|| {
        Regex::new(
            "^(?:(?:https?://)?(?:t|telegram)\\.me/addemoji/)?([A-Za-z0-9_]+)/([0-9]+|random)/?$",
        )
        .ok()
    });
    let found = pattern.as_ref()?.captures(text)?;
    let set = found[1].to_owned();
    if &found[2] == "random" {
        return Some(StatusRef { set, index: 1, random: true, ..Default::default() });
    }
    let index = found[2].parse().ok().filter(|&index| index > 0)?;
    Some(StatusRef { set, index, ..Default::default() })
}

/// A rotation period like "10s" in milliseconds.
fn period(text: &str) -> Option<i64> {
    let digits = text.trim().strip_suffix('s')?;
    if !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i32>().ok().filter(|&n| n > 0).map(|n| i64::from(n) * 1000)
}

/// Lines of "id,status|Pack/3|Pack/random...[,10s][,popup text]".
pub fn statuses(data: &[u8], limit: usize) -> Vec<Status> {
    let mut result = Vec::new();
    for line in lines(data) {
        let parts: Vec<&str> = line.split(',').collect();
        let Some(id) = parts[0].trim().parse().ok().filter(|&id| id != 0) else {
            continue;
        };
        let Some((refs, mut rest)) = parts[1..].split_first() else {
            continue;
        };
        let refs: Vec<_> =
            refs.split('|').filter_map(|text| status_ref(text.trim())).take(limit).collect();
        if refs.is_empty() {
            continue;
        }
        let mut time = 0;
        if let Some((value, left)) = rest.split_first().and_then(|(v, r)| Some((period(v)?, r))) {
            (time, rest) = (value, left);
        } else if let Some((value, left)) =
            rest.split_last().and_then(|(v, r)| Some((period(v)?, r)))
        {
            (time, rest) = (value, left);
        }
        result.push(Status { id, refs, period: time, text: rest.join(",").trim().to_owned() });
    }
    result
}

#[derive(Debug, PartialEq, Eq)]
pub struct CustomBadge {
    pub id: i64,
    pub document_id: i64,
    pub text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// Developers, official channels, supporters and supporter channels.
    pub ids: [Vec<i64>; 4],
    pub badges: Vec<CustomBadge>,
    /// The donation username and its amounts in USD, TON and RUB.
    pub donate: [String; 4],
}

pub fn map(data: &[u8]) -> Option<Map> {
    let root = json::object(data)?;
    let ids = |name: &str| list(&root[name]).iter().map(id).filter(|&id| id != 0).collect();
    let badge = |value: &Value| {
        let badge = &value["badge"];
        let result = CustomBadge {
            id: id(&value["id"]),
            document_id: id(&badge["documentId"]),
            text: text(&badge["text"]).to_owned(),
        };
        (result.id != 0 && result.document_id != 0).then_some(result)
    };
    Some(Map {
        ids: ["developers", "officialChannels", "supporters", "supporterChannels"].map(ids),
        badges: list(&root["customBadges"]).iter().filter_map(badge).collect(),
        donate: ["donateUsername", "donateAmountUsd", "donateAmountTon", "donateAmountRub"]
            .map(|name| text(&root[name]).to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_badges() {
        let list = badges(
            b"\xef\xbb\xbf# people\r\n 5 , #010203 , #MD3 , 300 \r\n6\n7,#md3,#ffffff,-1\n\
              8,red,#12345,x\nx,#010203\n0,#010203\n",
        );
        let plain = |rgb| Color { rgb, theme: false };
        assert_eq!(
            list,
            [
                Badge {
                    id: 5,
                    alpha: 255,
                    particles: plain(0x010203),
                    face: Color { rgb: 0x010203, theme: true },
                },
                Badge { id: 6, alpha: 255, particles: DEFAULT_FACE, face: DEFAULT_FACE },
                Badge {
                    id: 7,
                    alpha: 0,
                    particles: Color { theme: true, ..DEFAULT_FACE },
                    face: plain(0xffffff),
                },
                Badge { id: 8, alpha: 255, particles: DEFAULT_FACE, face: DEFAULT_FACE },
            ]
        );
    }

    #[test]
    fn reads_statuses() {
        let list = statuses(
            "1,55|Pack/3|https://t.me/addemoji/Cats/random/|bad|Pack/0,10s,Привет, мир\n\
             2,Pack/1,text, 5s \n3,Pack/1,0s\n4,bad\n5\n6,Pack/99999999999\n7,1|2|3\n8,9,3s,4s"
                .as_bytes(),
            3,
        );
        let find = |id| list.iter().find(|status| status.id == id).unwrap();
        assert_eq!(list.iter().map(|status| status.id).collect::<Vec<_>>(), [1, 2, 3, 7, 8]);
        let pack = |set: &str, index, random| StatusRef { set: set.into(), index, id: 0, random };
        assert_eq!(
            find(1).refs,
            [
                StatusRef { id: 55, ..Default::default() },
                pack("Pack", 3, false),
                pack("Cats", 1, true),
            ]
        );
        let line = |id| (find(id).period, find(id).text.as_str());
        assert_eq!(line(1), (10000, "Привет, мир"));
        assert_eq!(line(2), (5000, "text"));
        assert_eq!(line(3), (0, "0s"));
        assert_eq!(line(8), (3000, "4s"));
        assert_eq!(statuses(b"7,1|2|3", 2)[0].refs.len(), 2);
    }

    #[test]
    fn reads_the_badge_map() {
        let found = map(
            br#"{"developers":[1,"2",0,"x",null],"officialChannels":[3.0],"supporters":5,
            "customBadges":[{"id":"7","badge":{"documentId":"5368324170671202286","text":"hi"}},
            {"id":8,"badge":{}},{"id":9},4],"donateUsername":"me","donateAmountUsd":4}"#,
        )
        .unwrap();
        assert_eq!(found.ids, [vec![1, 2], vec![3], vec![], vec![]]);
        assert_eq!(
            found.badges,
            [CustomBadge { id: 7, document_id: 5368324170671202286, text: "hi".into() }]
        );
        assert_eq!(found.donate, ["me", "", "", ""]);
        assert!(map(b"[1]").is_none() && map(b"<html>").is_none());
    }
}

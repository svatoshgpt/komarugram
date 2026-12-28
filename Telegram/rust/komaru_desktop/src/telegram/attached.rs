//! Contacts and places in messages, by `data/data_media_types.cpp`.

use super::{Media, Session, Stage, Kind, number};
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_VCARD_BYTES: usize = 64 * 1024;
const MAX_VCARD_ITEMS: usize = 100;
const UNTIL_OFF_PERIOD: i64 = i32::MAX as i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    Phone,
    PhoneMain,
    PhoneHome,
    PhoneMobile,
    PhoneWork,
    PhoneOther,
    Email,
    Address,
    Url,
    Note,
    Birthday,
    Organization,
    Nickname,
    JobTitle,
    Role,
    Messenger,
    Social,
    Name,
}

impl Detail {
    pub fn is_phone(self) -> bool {
        matches!(
            self,
            Detail::Phone
                | Detail::PhoneMain
                | Detail::PhoneHome
                | Detail::PhoneMobile
                | Detail::PhoneWork
                | Detail::PhoneOther
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactNote {
    pub user: i64,
    pub first: String,
    pub last: String,
    pub phone: String,
    pub phones: Vec<String>,
    pub details: Vec<(Detail, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaceNote {
    pub latitude: f64,
    pub longitude: f64,
    pub title: String,
    pub address: String,
    pub live: i64,
}

fn clamp_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_quoted_printable(input: &[u8]) -> String {
    let mut output = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'=' && i + 2 < input.len() {
            let (b1, b2) = (input[i + 1], input[i + 2]);
            if let (Some(high), Some(low)) = (hex_digit(b1), hex_digit(b2)) {
                output.push((high << 4) | low);
            } else {
                output.push(b'=');
                output.push(b1);
                output.push(b2);
            }
            i += 3;
        } else {
            output.push(input[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

/// Parses vCard items following `SharedContact::ParseVcard`.
pub fn parse_vcard(data: &str) -> Vec<(Detail, String)> {
    let data = clamp_utf8(data, MAX_VCARD_BYTES);
    let mut items = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut quoted_printable = false;

    for raw_line in data.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let folded = line.starts_with(' ') || line.starts_with('\t');
        if quoted_printable && lines.last().is_some_and(|l| l.ends_with('=')) {
            if let Some(last) = lines.last_mut() {
                last.pop();
                last.push_str(if folded { &line[1..] } else { line });
            }
        } else if !lines.is_empty() && folded {
            if let Some(last) = lines.last_mut() {
                last.push_str(&line[1..]);
            }
        } else {
            let head = line.split_once(':').map_or(line, |(h, _)| h);
            quoted_printable = head.to_uppercase().contains("ENCODING=QUOTED-PRINTABLE");
            lines.push(line.to_owned());
        }
    }

    for item in &lines {
        let Some((head, raw)) = item.split_once(':') else {
            continue;
        };
        if head.is_empty() {
            continue;
        }
        let kind = head.to_uppercase();
        let first_section = kind.split(';').next().unwrap_or("");
        let property = first_section.rsplit('.').next().unwrap_or("");
        let mut is_quoted_printable = false;
        for attribute in kind.split(';').filter(|s| !s.is_empty()) {
            let mut parts = attribute.split('=').filter(|s| !s.is_empty());
            if let (Some(key), Some(val), None) = (parts.next(), parts.next(), parts.next()) {
                if key.starts_with("ENCODING") {
                    is_quoted_printable = val.starts_with("QUOTED-PRINTABLE");
                    break;
                }
            }
        }

        let decoded = if is_quoted_printable {
            decode_quoted_printable(raw.as_bytes())
        } else {
            raw.to_owned()
        };
        let structured = matches!(property, "N" | "ORG" | "ADR");
        let mut value = String::with_capacity(decoded.len());
        let mut chars = decoded.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(escaped) = chars.next() {
                    if escaped.eq_ignore_ascii_case(&'n') {
                        value.push('\n');
                    } else {
                        value.push(escaped);
                    }
                } else {
                    value.push('\\');
                }
            } else if structured && ch == ';' {
                if !value.is_empty() && !value.ends_with(' ') {
                    value.push(' ');
                }
            } else {
                value.push(ch);
            }
        }
        let value = value.trim().to_owned();
        if value.is_empty() {
            continue;
        }

        let detail = match property {
            "TEL" => {
                if kind.contains("PREF") {
                    Detail::PhoneMain
                } else if kind.contains("HOME") {
                    Detail::PhoneHome
                } else if kind.contains("WORK") {
                    Detail::PhoneWork
                } else if kind.contains("CELL") || kind.contains("MOBILE") {
                    Detail::PhoneMobile
                } else if kind.contains("OTHER") {
                    Detail::PhoneOther
                } else {
                    Detail::Phone
                }
            }
            "EMAIL" => Detail::Email,
            "URL" => Detail::Url,
            "NOTE" => Detail::Note,
            "ORG" => Detail::Organization,
            "ADR" => Detail::Address,
            "BDAY" => Detail::Birthday,
            "NICKNAME" => Detail::Nickname,
            "TITLE" => Detail::JobTitle,
            "ROLE" => Detail::Role,
            "IMPP" => Detail::Messenger,
            "X-SOCIALPROFILE" => Detail::Social,
            "N" => Detail::Name,
            _ => continue,
        };
        items.push((detail, value));
        if items.len() >= MAX_VCARD_ITEMS {
            break;
        }
    }

    items
}

impl ContactNote {
    /// Parses a TDLib `messageContact` content object.
    pub fn parse(content: &Value) -> Option<Self> {
        if let Some(kind) = content.get("@type").and_then(Value::as_str) {
            if kind != "messageContact" {
                return None;
            }
        }
        let contact = content.get("contact")?.as_object()?;
        let user = contact.get("user_id").and_then(Value::as_i64).unwrap_or(0);
        let first = contact
            .get("first_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let last = contact
            .get("last_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let phone = contact
            .get("phone_number")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let vcard = contact.get("vcard").and_then(Value::as_str).unwrap_or("");
        let details = parse_vcard(vcard);

        let mut seen = HashSet::new();
        let mut phones = Vec::new();
        let mut add_phone = |raw: &str| {
            let number = raw.trim();
            if number.is_empty() {
                return;
            }
            let digits: String = number.chars().filter(|ch| ch.is_ascii_digit()).collect();
            let key = if digits.is_empty() {
                number.to_owned()
            } else {
                digits
            };
            if seen.insert(key) {
                phones.push(number.to_owned());
            }
        };
        for (detail, value) in &details {
            if detail.is_phone() {
                add_phone(value);
            }
        }
        add_phone(&phone);

        Some(Self {
            user,
            first,
            last,
            phone,
            phones,
            details,
        })
    }
}

fn parse_coords(location: &Value) -> Option<(f64, f64)> {
    let latitude = location.get("latitude")?.as_f64()?;
    let longitude = location.get("longitude")?.as_f64()?;
    if !latitude.is_finite()
        || !longitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        return None;
    }
    Some((latitude, longitude))
}

impl PlaceNote {
    /// Parses a TDLib `messageLocation` or `messageVenue` content object.
    pub fn parse(content: &Value) -> Option<Self> {
        let kind = content.get("@type").and_then(Value::as_str);
        match kind {
            Some("messageLocation" | "messageLiveLocation") => {
                let (latitude, longitude) = parse_coords(content.get("location")?)?;
                let live = content
                    .get("live_period")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0);
                Some(Self {
                    latitude,
                    longitude,
                    title: String::new(),
                    address: String::new(),
                    live,
                })
            }
            Some("messageVenue") => {
                let venue = content.get("venue")?;
                let (latitude, longitude) = parse_coords(venue.get("location")?)?;
                let title = venue
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let address = venue
                    .get("address")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                Some(Self {
                    latitude,
                    longitude,
                    title,
                    address,
                    live: 0,
                })
            }
            None => {
                if let Some(venue) = content.get("venue") {
                    let (latitude, longitude) = parse_coords(venue.get("location")?)?;
                    let title = venue
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let address = venue
                        .get("address")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    Some(Self {
                        latitude,
                        longitude,
                        title,
                        address,
                        live: 0,
                    })
                } else if let Some(location) = content.get("location") {
                    let (latitude, longitude) = parse_coords(location)?;
                    let live = content
                        .get("live_period")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                        .max(0);
                    Some(Self {
                        latitude,
                        longitude,
                        title: String::new(),
                        address: String::new(),
                        live,
                    })
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Maps URL matching `LocationClickHandler::Url`.
    pub fn url(&self) -> String {
        let place = format!("{:.6},{:.6}", self.latitude, self.longitude);
        format!("https://maps.google.com/maps?q={place}&ll={place}&z=16")
    }

    /// Remaining live location text and progress matching `RemainingTimeText` and
    /// `RemainingTimeProgress`. Returns `None` when not live or already finished.
    pub fn left(&self, sent: i64, now: i64) -> Option<(String, f32)> {
        if self.live <= 0 {
            return None;
        }
        if self.live == UNTIL_OFF_PERIOD {
            return Some(("\u{221E}".to_owned(), 1.0));
        }
        let elapsed = now.saturating_sub(sent);
        if elapsed >= self.live {
            return None;
        }
        let remaining = self.live.saturating_sub(elapsed).clamp(0, self.live);
        let text = if remaining < 10 {
            format!("{remaining}с")
        } else if remaining < 600 {
            format!("{}м", remaining / 60)
        } else if remaining < 3600 {
            format!("{}", remaining / 60)
        } else if remaining < 86400 {
            format!("{}ч", remaining / 3600)
        } else {
            format!("{}д", remaining / 86400)
        };
        let progress = (remaining as f64 / self.live as f64) as f32;
        Some((text, progress))
    }
}

impl PlaceNote {
    fn key(&self) -> (i64, i64) {
        ((self.latitude * 1e6) as i64, (self.longitude * 1e6) as i64)
    }
}

impl Session {
    /// A picture of the map, it is given by the servers of Telegram.
    pub fn map_of(&self, place: &PlaceNote) -> Option<&Media> {
        self.maps.get(&place.key())?.as_ref()
    }

    /// Asks for maps of the messages that are open, by `ComputeLocation`.
    pub fn ask_maps(&mut self, (width, height): (i64, i64), scale: f32) {
        let scale = (1 + (scale * 100.) as i64 / 200).clamp(1, 3);
        if self.stage != Stage::Ready {
            return;
        }
        for row in self.history.rows.values() {
            let Some(place) = &row.place else { continue };
            let key = place.key();
            if self.maps.contains_key(&key) {
                continue;
            }
            self.maps.insert(key, None);
            self.requests.push(json!({"@type":"getMapThumbnailFile",
                "location":{"@type":"location","latitude":place.latitude,"longitude":place.longitude,"horizontal_accuracy":0},
                "zoom":12 + scale,"width":width / scale,"height":height / scale,"scale":scale,"chat_id":self.history.chat,
                "@extra":{"kind":"map","place":[key.0, key.1]}}));
        }
    }

    pub(super) fn map_reply(&mut self, event: &Value) {
        let place = &event["@extra"]["place"];
        let id = number(&event["id"]);
        if event["@type"] == "file" && id > 0 {
            let map = Media { id, spoiler: false, kind: Kind::Photo, thumb: Some(id), view: Some(id), mini: None, duration: 0, width: 320, height: 240,
                bytes: number(&event["size"]), title: String::new(), note: false, secret: false, lottie: false, webm: false, wave: None };
            self.maps.insert((number(&place[0]), number(&place[1])), Some(map));
        }
    }

    pub fn add_shared_contact(&mut self, contact: &ContactNote) {
        if self.stage == Stage::Ready && contact.user > 0 {
            self.requests.push(json!({"@type":"addContact","user_id":contact.user,"share_phone_number":false,
                "contact":{"@type":"importedContact","phone_number":contact.phone,"first_name":contact.first,"last_name":contact.last},
                "@extra":{"kind":"poll","part":"contact"}}));
        }
    }
}

#[test]
fn a_map_is_asked_for_once() {
    let mut s = Session { stage: Stage::Ready, ..Default::default() };
    s.history.chat = 4;
    s.apply(&json!({"@type":"updateNewMessage","message":{"id":7,"chat_id":4,"content":{"@type":"messageLocation",
        "location":{"latitude":55.75,"longitude":37.61}}}}));
    s.take_requests();
    s.ask_maps((320, 240), 1.);
    s.ask_maps((320, 240), 1.);
    let requests = s.take_requests();
    assert_eq!((requests.len(), &requests[0]["zoom"], &requests[0]["width"]), (1, &json!(13), &json!(320)));
    let place = s.history.rows[&7].place.clone().unwrap();
    s.apply(&json!({"@type":"error","code":400,"@extra":requests[0]["@extra"]}));
    assert!(s.map_of(&place).is_none());
    s.apply(&json!({"@type":"file","id":90,"size":1000,"@extra":requests[0]["@extra"]}));
    assert_eq!(s.map_of(&place).unwrap().view, Some(90));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn contact_parse_and_dedup_phones() {
        let vcard = "BEGIN:VCARD\r\n\
            VERSION:3.0\r\n\
            N:Ivanov;Ivan;;;\r\n\
            item1.TEL;TYPE=CELL:+7 (999) 000-11-22\r\n\
            TEL;TYPE=WORK,PREF:+1 202 555 0123\r\n\
            TEL;TYPE=HOME:+79990001122\r\n\
            EMAIL:ivan@example.com\r\n\
            ORG:Acme;Corp\r\n\
            ADR:;;Main St;City;;12345;Country\r\n\
            NOTE;ENCODING=QUOTED-PRINTABLE:Line1\\n=D0=9F=\r\n\
            =D1=80=D0=B8=D0=B2=D0=B5=D1=82\r\n\
            END:VCARD\r\n";
        let value = json!({
            "@type": "messageContact",
            "contact": {
                "phone_number": "79990001122",
                "first_name": "Ivan",
                "last_name": "Ivanov",
                "vcard": vcard,
                "user_id": 42
            }
        });
        let note = ContactNote::parse(&value).unwrap();
        assert_eq!(note.user, 42);
        assert_eq!(note.first, "Ivan");
        assert_eq!(note.last, "Ivanov");
        assert_eq!(note.phone, "79990001122");
        assert_eq!(note.phones, vec!["+7 (999) 000-11-22", "+1 202 555 0123"]);
        assert!(note.details.contains(&(Detail::PhoneMobile, "+7 (999) 000-11-22".into())));
        assert!(note.details.contains(&(Detail::PhoneMain, "+1 202 555 0123".into())));
        assert!(note.details.contains(&(Detail::Email, "ivan@example.com".into())));
        assert!(note.details.contains(&(Detail::Organization, "Acme Corp".into())));
        assert!(note.details.contains(&(Detail::Address, "Main St City 12345 Country".into())));
        assert!(note.details.contains(&(Detail::Note, "Line1\nПривет".into())));
        assert!(note.details.contains(&(Detail::Name, "Ivanov Ivan".into())));
    }

    #[test]
    fn vcard_folding_and_types() {
        let vcard = "BEGIN:VCARD\n\
            TEL;TYPE=MOBILE:111\n\
            TEL;TYPE=OTHER:222\n\
            TEL:333\n\
            URL:https://example.com\n\
            BDAY:1990-01-01\n\
            NICKNAME:cat\n\
            TITLE:Engineer\n\
            ROLE:Lead\n\
            IMPP:xmpp:a@b.c\n\
            X-SOCIALPROFILE:https://t.me/a\n\
            NOTE:hello\n\x20world\n\t!\n\
            END:VCARD";
        let items = parse_vcard(vcard);
        assert!(items.contains(&(Detail::PhoneMobile, "111".into())));
        assert!(items.contains(&(Detail::PhoneOther, "222".into())));
        assert!(items.contains(&(Detail::Phone, "333".into())));
        assert!(items.contains(&(Detail::Url, "https://example.com".into())));
        assert!(items.contains(&(Detail::Birthday, "1990-01-01".into())));
        assert!(items.contains(&(Detail::Nickname, "cat".into())));
        assert!(items.contains(&(Detail::JobTitle, "Engineer".into())));
        assert!(items.contains(&(Detail::Role, "Lead".into())));
        assert!(items.contains(&(Detail::Messenger, "xmpp:a@b.c".into())));
        assert!(items.contains(&(Detail::Social, "https://t.me/a".into())));
        assert!(items.contains(&(Detail::Note, "helloworld!".into())));
    }

    #[test]
    fn vcard_limits_and_malformed() {
        let mut big = String::new();
        for i in 0..200 {
            big.push_str(&format!("NOTE:item {i}\n"));
        }
        assert_eq!(parse_vcard(&big).len(), MAX_VCARD_ITEMS);

        let multi = "NOTE:".to_owned() + &"я".repeat(40_000);
        let parsed = parse_vcard(&multi);
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].1.len() <= MAX_VCARD_BYTES);

        let bad_qp = "NOTE;ENCODING=QUOTED-PRINTABLE:=ZZ=FF=\n";
        assert_eq!(parse_vcard(bad_qp).len(), 1);

        let bad_esc = "NOTE:trail\\";
        assert_eq!(parse_vcard(bad_esc), vec![(Detail::Note, "trail\\".into())]);
    }

    #[test]
    fn place_parse_and_url() {
        let loc = json!({
            "@type": "messageLocation",
            "location": { "latitude": 55.7558, "longitude": 37.6173 },
            "live_period": 900,
            "expires_in": 600
        });
        let place = PlaceNote::parse(&loc).unwrap();
        assert_eq!(place.live, 900);
        assert_eq!(
            place.url(),
            "https://maps.google.com/maps?q=55.755800,37.617300&ll=55.755800,37.617300&z=16"
        );

        let venue = json!({
            "@type": "messageVenue",
            "venue": {
                "location": { "latitude": 51.5, "longitude": -0.1 },
                "title": "Cafe",
                "address": "Street 1"
            }
        });
        let v = PlaceNote::parse(&venue).unwrap();
        assert_eq!(v.title, "Cafe");
        assert_eq!(v.address, "Street 1");
        assert_eq!(v.live, 0);

        let bad_lat = json!({
            "@type": "messageLocation",
            "location": { "latitude": 91.0, "longitude": 0.0 }
        });
        assert!(PlaceNote::parse(&bad_lat).is_none());

        let bad_lon = json!({
            "@type": "messageLocation",
            "location": { "latitude": 0.0, "longitude": -181.0 }
        });
        assert!(PlaceNote::parse(&bad_lon).is_none());

        let wrong_type = json!({
            "@type": "messageContact",
            "contact": { "user_id": 1 }
        });
        assert!(PlaceNote::parse(&wrong_type).is_none());
        assert!(ContactNote::parse(&loc).is_none());
    }

    #[test]
    fn place_left_states() {
        let base = PlaceNote {
            latitude: 0.0,
            longitude: 0.0,
            title: String::new(),
            address: String::new(),
            live: 0,
        };
        assert_eq!(base.left(100, 100), None);

        let until_off = PlaceNote { live: i32::MAX as i64, ..base.clone() };
        assert_eq!(until_off.left(100, 999_999), Some(("\u{221E}".into(), 1.0)));

        let live = PlaceNote { live: 100_000, ..base };
        assert_eq!(live.left(0, 100_000), None);
        assert_eq!(live.left(0, 100_001), None);
        assert_eq!(live.left(0, 99_995).unwrap().0, "5с");
        assert_eq!(live.left(0, 99_990).unwrap().0, "0м");
        assert_eq!(live.left(0, 99_700).unwrap().0, "5м");
        assert_eq!(live.left(0, 99_100).unwrap().0, "15");
        assert_eq!(live.left(0, 92_800).unwrap().0, "2ч");
        assert_eq!(live.left(0, 0).unwrap().0, "1д");
        assert!((live.left(0, 50_000).unwrap().1 - 0.5).abs() < 1e-6);
        assert_eq!(live.left(100, 50).unwrap().1, 1.0);
    }
}

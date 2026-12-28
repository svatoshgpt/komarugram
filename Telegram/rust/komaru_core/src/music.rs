//! Now playing: answers of Last.fm and stats.fm, comparing songs, the profile
//! bio and covers from iTunes.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::json::{self, list, strip_bom, text};
use crate::translit::spell;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub platform: &'static str,
    pub url: String,
    pub cover: String,
    pub duration: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Playing {
    Failed,
    Nothing,
    Track(Track),
}

fn pattern(cell: &'static OnceLock<Option<Regex>>, source: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(source).ok()).as_ref()
}

fn trimmed(value: &Value) -> String {
    text(value).trim().to_owned()
}

fn integer(value: &Value) -> i64 {
    value
        .as_i64()
        .or_else(|| value.as_f64().filter(|v| v.fract() == 0.0).map(|v| v as i64))
        .unwrap_or(0)
}

fn answer(data: &[u8]) -> Option<Value> {
    json::object(data)
        .filter(|root| root.as_object().is_some_and(|fields| !fields.is_empty()))
        .filter(|root| root.get("error").is_none())
}

fn complete(track: Track) -> Playing {
    if track.title.is_empty() || track.artist.is_empty() {
        Playing::Nothing
    } else {
        Playing::Track(track)
    }
}

pub fn last_fm(data: &[u8]) -> Playing {
    let Some(root) = answer(data) else {
        return Playing::Failed;
    };
    let tracks = &root["recenttracks"]["track"];
    let first = if tracks.is_array() { &tracks[0] } else { tracks };
    if first["@attr"]["nowplaying"] != "true" {
        return Playing::Nothing;
    }
    complete(Track {
        title: trimmed(&first["name"]),
        artist: trimmed(&first["artist"]["#text"]),
        album: trimmed(&first["album"]["#text"]),
        platform: "LAST_FM",
        url: text(&first["url"]).to_owned(),
        cover: list(&first["image"])
            .iter()
            .map(|image| text(&image["#text"]))
            .rfind(|url| !url.is_empty())
            .unwrap_or_default()
            .to_owned(),
        duration: 0,
    })
}

pub fn stats_fm(data: &[u8]) -> Playing {
    let Some(root) = answer(data) else {
        return Playing::Failed;
    };
    let item = &root["item"];
    if item["isPlaying"] != true {
        return Playing::Nothing;
    }
    let track = &item["track"];
    let artists: Vec<&str> = list(&track["artists"])
        .iter()
        .map(|artist| text(&artist["name"]).trim())
        .filter(|name| !name.is_empty())
        .collect();
    let album = &track["albums"][0];
    let spotify = text(&track["externalIds"]["spotify"][0]);
    let (platform, url) = if spotify.is_empty() {
        ("STATS_FM", format!("https://stats.fm/track/{}", integer(&track["id"])))
    } else {
        ("SPOTIFY", format!("https://open.spotify.com/track/{spotify}"))
    };
    complete(Track {
        title: trimmed(&track["name"]),
        artist: artists.join(", "),
        album: trimmed(&album["name"]),
        platform,
        url,
        cover: text(&album["image"]).to_owned(),
        duration: (integer(&track["durationMs"]) / 1000) as i32,
    })
}

/// The length of a song in seconds by Last.fm, 0 when unknown.
pub fn last_fm_duration(data: &[u8]) -> i32 {
    let root = json::object(data).unwrap_or_default();
    let duration: i64 = text(&root["track"]["duration"]).trim().parse().unwrap_or(0);
    (duration / 1000) as i32
}

fn normalize(text: &str) -> String {
    static OTHER: OnceLock<Option<Regex>> = OnceLock::new();
    let text = text.to_lowercase();
    match pattern(&OTHER, r"[^\p{L}\p{N}]|[\u{10000}-\u{10FFFF}]") {
        Some(other) => other.replace_all(&text, "").into_owned(),
        None => text,
    }
}

/// The title without "(feat. X)", "[Remastered]" and what follows a dash.
fn title_core(text: &str) -> String {
    static BRACKETS: OnceLock<Option<Regex>> = OnceLock::new();
    let text = match pattern(&BRACKETS, r"[(\[][^)\]]*[)\]]") {
        Some(brackets) => brackets.replace_all(text, "").into_owned(),
        None => text.to_owned(),
    };
    normalize(match text.find(" - ") {
        Some(dash) if dash > 0 => &text[..dash],
        _ => &text,
    })
}

/// The first of several artists, like "A" of "A, B & C feat. D".
fn first_artist(text: &str) -> String {
    static SEPARATOR: OnceLock<Option<Regex>> = OnceLock::new();
    let separator =
        pattern(&SEPARATOR, r"(?i)\s*(?:,|&|(?-u:\b)feat(?-u:\b)|(?-u:\b)ft(?-u:\b)|(?-u:\b)x(?-u:\b))");
    let end = separator.and_then(|separator| separator.find(text)).map(|found| found.start());
    normalize(match end {
        Some(end) if end > 0 => &text[..end],
        _ => text,
    })
}

fn overlap(a: &str, b: &str) -> bool {
    a.contains(b) || b.contains(a)
}

/// Whether a song found in Telegram is the one that plays.
pub fn matches(song: (&str, &str), wanted: (&str, &str), loose: bool) -> bool {
    let performer = normalize(song.1);
    if loose {
        let title = title_core(song.0);
        let artist = first_artist(wanted.1);
        return !title.is_empty()
            && !performer.is_empty()
            && !artist.is_empty()
            && title == title_core(wanted.0)
            && overlap(&performer, &artist);
    }
    let title = normalize(wanted.0);
    !title.is_empty()
        && !performer.is_empty()
        && normalize(song.0).starts_with(&title)
        && overlap(&performer, &normalize(wanted.1))
}

const BIO_MARK: &str = "🎧 ";

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

fn shorten(text: &str, limit: usize) -> String {
    if length(text) <= limit {
        return text.to_owned();
    }
    let mut left = limit.saturating_sub(1);
    let fits: String = text
        .chars()
        .take_while(|letter| {
            let size = letter.len_utf16();
            let fits = size <= left;
            left = if fits { left - size } else { 0 };
            fits
        })
        .collect();
    format!("{}\u{2026}", fits.trim())
}

/// "🎧 Artist — Title | bio", the bio is shortened first when it's too long.
pub fn bio(artist: &str, title: &str, about: &str, limit: usize) -> String {
    let song = shorten(&format!("{BIO_MARK}{artist} — {title}"), limit);
    let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
    let room = limit.saturating_sub(length(&song) + 3);
    if about.is_empty() || room < 2 {
        return song;
    }
    format!("{song} | {}", shorten(&about, room))
}

fn backups(data: &[u8]) -> BTreeMap<u64, String> {
    static ENTRY: OnceLock<Option<Regex>> = OnceLock::new();
    let text = String::from_utf8_lossy(strip_bom(data));
    let entry = pattern(&ENTRY, r"(?s)<!-- user ([0-9]+) -->\n(.*?)\n<!-- end -->");
    entry
        .into_iter()
        .flat_map(|entry| entry.captures_iter(&text))
        .map(|found| (found[1].parse().unwrap_or(0), found[2].to_owned()))
        .collect()
}

pub fn find_backup(data: &[u8], user: u64) -> Option<String> {
    backups(data).remove(&user)
}

/// The backup file with the bio in it, nothing when it wouldn't change.
pub fn update_backup(data: &[u8], user: u64, bio: &str) -> Option<String> {
    let mut all = backups(data);
    if bio.starts_with(BIO_MARK) || all.get(&user).is_some_and(|saved| saved == bio) {
        return None;
    }
    all.insert(user, bio.to_owned());
    let mut result = String::from(
        "# KomaruGram bio backup\n\nThe profile bio saved before Now Playing replaced it.\n\n",
    );
    for (user, bio) in all {
        result.push_str(&format!("<!-- user {user} -->\n{bio}\n<!-- end -->\n\n"));
    }
    Some(result)
}

fn artists(text: &str) -> Vec<String> {
    static SEPARATOR: OnceLock<Option<Regex>> = OnceLock::new();
    let spelling = |name: &str| spell(&name.trim().to_lowercase());
    match pattern(&SEPARATOR, r"(?i)[ \t-\r]*(?:,|&|feat\.?|ft\.?)[ \t-\r]*") {
        Some(separator) => {
            separator.split(text).filter(|name| !name.is_empty()).map(spelling).collect()
        }
        None => vec![spelling(text)],
    }
}

/// The cover of a song in an iTunes answer, else of its first result.
pub fn cover(data: &[u8], performer: &str, title: &str, large: bool) -> Option<String> {
    let root = json::object(data)?;
    let results = list(&root["results"]);
    let (performers, title) = (artists(performer), title.to_lowercase());
    let same = |item: &&Value| {
        text(&item["trackName"]).to_lowercase() == title
            && artists(text(&item["artistName"])).iter().any(|name| performers.contains(name))
    };
    let item = results.iter().find(same).or(results.first())?;
    let size = if large { "600x600" } else { "300x300" };
    Some(text(&item["artworkUrl100"]).replace("100x100", size)).filter(|url| !url.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_services() {
        let track = br##"{"recenttracks":{"track":[{"@attr":{"nowplaying":"true"},"name":" S ",
            "artist":{"#text":"A"},"album":{"#text":"L"},"url":"u",
            "image":[{"#text":"small"},{"#text":"big"},{"#text":""}]}]}}"##;
        assert_eq!(
            last_fm(track),
            Playing::Track(Track {
                title: "S".into(),
                artist: "A".into(),
                album: "L".into(),
                platform: "LAST_FM",
                url: "u".into(),
                cover: "big".into(),
                duration: 0,
            })
        );
        assert_eq!(last_fm(br#"{"recenttracks":{"track":[]}}"#), Playing::Nothing);
        for bad in [&b""[..], b"{}", b"[]", br#"{"error":6,"item":{}}"#] {
            assert_eq!(last_fm(bad), Playing::Failed);
            assert_eq!(stats_fm(bad), Playing::Failed);
        }
        let Playing::Track(track) = stats_fm(
            br#"{"item":{"isPlaying":true,"track":{"id":12,"name":"S","durationMs":61999,
            "artists":[{"name":"A"},{"name":" "},{"name":"B"}],"albums":[{"name":"L","image":"i"}],
            "externalIds":{"spotify":["xyz"]}}}}"#,
        ) else {
            panic!();
        };
        assert_eq!((track.artist.as_str(), track.duration, track.platform), ("A, B", 61, "SPOTIFY"));
        assert_eq!(track.url, "https://open.spotify.com/track/xyz");
        let silent = br#"{"item":{"isPlaying":true,"track":{"id":12,"name":"S"}}}"#;
        assert_eq!(stats_fm(silent), Playing::Nothing);
        assert_eq!(last_fm_duration(br#"{"track":{"duration":"215999"}}"#), 215);
        assert_eq!(last_fm_duration(b"{}"), 0);
    }

    #[test]
    fn compares_songs() {
        let wanted = ("Song Two - Remastered 2011", "Blur, X & Y");
        assert!(!matches(("Song Two (Live)", "Blur"), wanted, false));
        assert!(matches(("Song Two (Live)", "Blur"), wanted, true));
        assert!(matches(("Привет, мир! (Remix)", "Группа"), ("привет мир", "ГРУППА"), false));
        assert!(!matches(("Other", "Blur"), wanted, true));
        assert!(!matches(("Song Two", ""), wanted, true));
        assert_eq!(first_artist("Malcolm X feat. Y"), "malcolm");
        assert_eq!(first_artist("& Co"), "co");
        assert_eq!(title_core(" - x"), "x");
    }

    #[test]
    fn writes_the_bio() {
        assert_eq!(bio("A", "B", " my \n bio ", 70), "🎧 A — B | my bio");
        assert_eq!(bio("A", "B", "", 70), "🎧 A — B");
        assert_eq!(bio("A", "B", "long bio", 14), "🎧 A — B | lo…");
        assert_eq!(bio("A", "B", "long bio", 13), "🎧 A — B | l…");
        assert_eq!(bio("A", "B", "long bio", 12), "🎧 A — B");
        assert_eq!(bio("Artist", "Title", "x", 10), "🎧 Artist…");
        for limit in 0..40 {
            assert!(length(&bio("😀😀😀", "😀😀", "😀😀😀 b", limit)) <= limit.max(1));
        }
    }

    #[test]
    fn keeps_bio_backups() {
        let first = update_backup(b"", 7, "line\n\nline").unwrap();
        let both = update_backup(first.as_bytes(), 5, "").unwrap();
        assert_eq!(find_backup(both.as_bytes(), 7).as_deref(), Some("line\n\nline"));
        assert_eq!(find_backup(both.as_bytes(), 5).as_deref(), Some(""));
        assert_eq!(find_backup(both.as_bytes(), 6), None);
        assert_eq!(update_backup(both.as_bytes(), 5, ""), None);
        assert_eq!(update_backup(both.as_bytes(), 5, "🎧 A — B"), None);
    }

    #[test]
    fn picks_covers() {
        let data = r#"{"results":[{"trackName":"No","artworkUrl100":"a/100x100bb"},
            {"trackName":"HEY","artistName":"Кино feat. Björk","artworkUrl100":"b/100x100bb"}]}"#;
        let find = |performer, title| cover(data.as_bytes(), performer, title, false).unwrap();
        assert_eq!(find("bjork & Z", "hey"), "b/300x300bb");
        assert_eq!(find("Kino", "hey"), "b/300x300bb");
        assert_eq!(find("Other", "hey"), "a/300x300bb");
        assert_eq!(cover(data.as_bytes(), "", "", true).unwrap(), "a/600x600bb");
        assert_eq!(cover(br#"{"results":[{}]}"#, "", "", true), None);
    }
}

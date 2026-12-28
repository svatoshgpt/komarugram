//! Answers of the services behind now playing, rates and the translator.

use serde_json::{json, Value};

use crate::json::{self, list, text};

/// Title, artist, album, platform, song and cover, nothing when it's silent.
pub fn now_playing(data: &[u8]) -> Option<[String; 6]> {
    let root = json::object(data)?;
    if root["isPlaying"] != true {
        return None;
    }
    let artists: Vec<&str> = list(&root["artists"])
        .iter()
        .map(|artist| text(artist).trim())
        .filter(|artist| !artist.is_empty())
        .collect();
    let trimmed = |name: &str| text(&root[name]).trim().to_owned();
    Some([
        trimmed("trackName"),
        artists.join(", "),
        trimmed("albumName"),
        trimmed("platform"),
        text(&root["songUrl"]).to_owned(),
        text(&root["coverUrl"]).to_owned(),
    ])
}

fn simple(text: &str) -> String {
    text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first iTunes result with the same title and a shared artist, else the
/// first one with a cover.
pub fn artwork(data: &[u8], title: &str, artist: &str) -> Option<String> {
    let root = json::object(data)?;
    let (title, artist) = (simple(title), simple(artist));
    let found = || {
        list(&root["results"]).iter().filter(|item| !text(&item["artworkUrl100"]).is_empty())
    };
    let same = |item: &&Value| {
        let name = simple(text(&item["artistName"]));
        simple(text(&item["trackName"])) == title
            && !name.is_empty()
            && (name.contains(&artist) || artist.contains(&name))
    };
    let item = found().find(same).or_else(|| found().next())?;
    Some(text(&item["artworkUrl100"]).replace("100x100bb", "300x300bb"))
}

fn price(value: &Value) -> Option<f64> {
    value.as_f64().filter(|price| *price > 0.0 && price.is_finite())
}

const COINS: [(&str, &str); 14] = [
    ("the-open-network", "TON"),
    ("notcoin", "NOT"),
    ("bitcoin", "BTC"),
    ("ethereum", "ETH"),
    ("solana", "SOL"),
    ("tether", "USDT"),
    ("usd-coin", "USDC"),
    ("litecoin", "LTC"),
    ("dogecoin", "DOGE"),
    ("ripple", "XRP"),
    ("tron", "TRX"),
    ("binancecoin", "BNB"),
    ("cardano", "ADA"),
    ("monero", "XMR"),
];

/// Dollar prices of currencies. The flag marks coins that have live prices.
pub fn currencies(data: &[u8]) -> Vec<(String, f64, bool)> {
    let root = json::object(data).unwrap_or_default();
    root["usd"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(code, value)| {
            let code = code.to_uppercase();
            let live = code == "GRAM" || COINS.iter().any(|coin| coin.1 == code);
            Some((code, 1.0 / price(value)?, live))
        })
        .collect()
}

/// Live dollar prices of coins.
pub fn coins(data: &[u8]) -> Vec<(&'static str, f64)> {
    let root = json::object(data).unwrap_or_default();
    let mut result = Vec::new();
    for (name, code) in COINS {
        if let Some(price) = price(&root[name]["usd"]) {
            result.push((code, price));
            if code == "TON" {
                result.push(("GRAM", price));
            }
        }
    }
    result
}

/// The Gram price from OKX, CoinGecko or CoinMarketCap.
pub fn gram(source: i32, data: &[u8]) -> Option<f64> {
    let root = json::object(data)?;
    let value = match source {
        0 => text(&root["data"][0]["last"]).trim().parse().ok()?,
        1 => root["the-open-network"]["usd"].as_f64()?,
        2 => root["data"]["statistics"]["price"].as_f64()?,
        _ => return None,
    };
    (value > 0.0 && value.is_finite()).then_some(value)
}

pub fn google_request(text: &str, from: &str, to: &str) -> String {
    json!([[[text.replace('\n', "<br>")], from, to], "wt_lib"]).to_string()
}

fn collect<'a>(value: &'a Value, result: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => result.push(text),
        Value::Array(items) => items.iter().for_each(|item| collect(item, result)),
        Value::Object(fields) => ["text", "trans"]
            .iter()
            .filter_map(|name| fields.get(*name))
            .for_each(|field| collect(field, result)),
        _ => {}
    }
}

/// The translation as HTML.
pub fn google(data: &[u8]) -> Option<String> {
    let root = json::parse(data)?;
    let mut parts = Vec::new();
    collect(root.as_array()?.first()?, &mut parts);
    let result = parts.join(" ");
    (!result.trim().is_empty()).then_some(result)
}

pub fn yandex(data: &[u8]) -> Option<String> {
    let root = json::object(data)?;
    let part = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(fields) => {
            fields.get("trans").or_else(|| fields.get("text")).map(|v| text(v).to_owned())
        }
        _ => None,
    };
    match &root["text"] {
        Value::Array(items) => Some(items.iter().filter_map(part).collect()),
        value => part(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_now_playing_and_artwork() {
        let track = now_playing(
            br#"{"isPlaying":true,"trackName":" Song ","artists":["A"," ",3,"B "],"songUrl":"u"}"#,
        );
        assert_eq!(track.unwrap(), ["Song", "A, B", "", "", "u", ""]);
        for silent in [&br#"{"isPlaying":1,"trackName":"x"}"#[..], b"{}", b"[]", b""] {
            assert!(now_playing(silent).is_none());
        }
        let results = br#"{"results":[{"trackName":"Song"},
            {"trackName":"Other","artistName":"A","artworkUrl100":"o/100x100bb.jpg"},
            {"trackName":"sOng  one","artistName":"The A","artworkUrl100":"s/100x100bb.jpg"}]}"#;
        assert_eq!(artwork(results, "Song One", "a").unwrap(), "s/300x300bb.jpg");
        assert_eq!(artwork(results, "None", "a").unwrap(), "o/300x300bb.jpg");
        assert!(artwork(b"{}", "a", "b").is_none());
    }

    #[test]
    fn reads_rates() {
        let list = currencies(br#"{"usd":{"eur":0.5,"ton":0.25,"bad":0,"neg":-1,"text":"1"}}"#);
        assert_eq!(list, [("EUR".into(), 2.0, false), ("TON".into(), 4.0, true)]);
        assert!(currencies(b"oops").is_empty());
        let list = coins(br#"{"the-open-network":{"usd":3.5},"bitcoin":{"usd":0},"monero":{}}"#);
        assert_eq!(list, [("TON", 3.5), ("GRAM", 3.5)]);
        assert_eq!(gram(0, br#"{"data":[{"last":"1.25"}]}"#), Some(1.25));
        assert_eq!(gram(0, br#"{"data":[]}"#), None);
        assert_eq!(gram(1, br#"{"the-open-network":{"usd":2}}"#), Some(2.0));
        assert_eq!(gram(2, br#"{"data":{"statistics":{"price":1.5}}}"#), Some(1.5));
        assert_eq!(gram(3, b"{}"), None);
    }

    #[test]
    fn talks_to_translators() {
        let request: Value =
            serde_json::from_str(&google_request("a\n\"b\"", "auto", "ru")).unwrap();
        assert_eq!(request, json!([[["a<br>\"b\""], "auto", "ru"], "wt_lib"]));
        assert_eq!(google(br#"[["one",{"trans":"3","text":["2"]}],"en"]"#).unwrap(), "one 2 3");
        for bad in [&b"[]"[..], b"{}", b"[[\" \"]]", b"[5]", b"<html>"] {
            assert!(google(bad).is_none());
        }
        assert_eq!(yandex(br#"{"text":["a","b",{"text":"c"},4]}"#).unwrap(), "abc");
        assert_eq!(yandex(br#"{"text":"a"}"#).unwrap(), "a");
        assert_eq!(yandex(br#"{"text":[]}"#).unwrap(), "");
        for bad in [&br#"{"text":null}"#[..], br#"{"text":5}"#, b"{}", b"[]"] {
            assert!(yandex(bad).is_none());
        }
    }
}

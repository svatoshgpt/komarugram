//! Import and export of message filters in AyuGram's format.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::db::{self, Bytes, FilterQuery};
use crate::json::{self, id, list, text};

const VERSION: i64 = 2;

type Id = [u8; 16];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub id: Vec<u8>,
    pub text: Vec<u8>,
    pub enabled: bool,
    pub reversed: bool,
    pub case_insensitive: bool,
    pub dialog_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exclusion {
    pub dialog_id: i64,
    pub filter_id: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub dialog_id: Option<i64>,
    pub hint: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub new_filters: Vec<Filter>,
    pub removed_filters: Vec<Id>,
    pub updated_filters: Vec<Filter>,
    pub new_exclusions: Vec<Exclusion>,
    pub removed_exclusions: Vec<Exclusion>,
    pub peers: Vec<Peer>,
}

fn parse_id(value: &Value) -> Option<Id> {
    let hex: Vec<u8> = text(value).bytes().filter(|&c| c != b'-').collect();
    if hex.len() != 32 {
        return None;
    }
    let digit = |c: u8| char::from(c).to_digit(16).map(|d| d as u8);
    let mut result = [0; 16];
    for (byte, pair) in result.iter_mut().zip(hex.chunks_exact(2)) {
        *byte = digit(pair[0])? * 16 + digit(pair[1])?;
    }
    Some(result)
}

/// The id written like a UUID in Java.
fn format_id(id: &[u8]) -> String {
    let mut result: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
    if result.len() == 32 {
        for at in [8, 13, 18, 23] {
            result.insert(at, '-');
        }
    }
    result
}

pub fn stored() -> (Vec<Filter>, Vec<Exclusion>) {
    let mut filters = Vec::new();
    db::filters(FilterQuery::All, &mut |row| {
        filters.push(Filter {
            id: unsafe { row.id.get() }.to_vec(),
            text: unsafe { row.text.get() }.to_vec(),
            enabled: row.enabled != 0,
            reversed: row.reversed != 0,
            case_insensitive: row.case_insensitive != 0,
            dialog_id: (row.has_dialog_id != 0).then_some(row.dialog_id),
        });
    });
    let mut exclusions = Vec::new();
    db::exclusions(&mut |row| {
        exclusions.push(Exclusion {
            dialog_id: row.dialog_id,
            filter_id: unsafe { row.filter_id.get() }.to_vec(),
        });
    });
    (filters, exclusions)
}

fn compare(root: &Value, filters: &[Filter], exclusions: &[Exclusion]) -> Changes {
    let mut changes = Changes::default();
    let version = root["version"].as_f64().filter(|v| v.fract() == 0.0).unwrap_or(0.0);
    if version > VERSION as f64 && version <= f64::from(i32::MAX) {
        return changes;
    }

    let mut added = BTreeMap::new();
    for value in list(&root["filters"]) {
        let Some(id) = parse_id(&value["id"]) else {
            continue;
        };
        let flag = |name: &str| value[name].as_bool().unwrap_or(false);
        let filter = Filter {
            id: id.to_vec(),
            text: text(&value["text"]).into(),
            enabled: flag("enabled"),
            reversed: flag("reversed"),
            case_insensitive: flag("caseInsensitive"),
            dialog_id: match value.get("dialogId") {
                Some(Value::Null) => None,
                Some(value) => Some(json::id(value)),
                None => Some(0),
            },
        };
        match filters.iter().find(|existing| existing.id == filter.id) {
            Some(existing) if *existing == filter => {}
            Some(_) => changes.updated_filters.push(filter),
            None => {
                added.insert(id, filter);
            }
        }
    }
    changes.new_filters = added.into_values().collect();

    let read = |value: &Value| {
        Some(Exclusion {
            dialog_id: id(&value["dialogId"]),
            filter_id: parse_id(&value["filterId"])?.to_vec(),
        })
    };
    changes.new_exclusions = list(&root["exclusions"])
        .iter()
        .filter_map(read)
        .filter(|exclusion| !exclusions.contains(exclusion))
        .collect();
    changes.removed_filters = list(&root["removeFiltersById"])
        .iter()
        .filter_map(parse_id)
        .filter(|id| filters.iter().any(|filter| filter.id == id))
        .collect();
    changes.removed_exclusions = list(&root["removeExclusions"])
        .iter()
        .filter_map(read)
        .filter(|exclusion| exclusions.contains(exclusion))
        .collect();

    for (key, hint) in root["peers"].as_object().into_iter().flatten() {
        changes.peers.push(Peer {
            dialog_id: key.trim().parse().ok(),
            hint: text(hint).to_owned(),
        });
    }
    changes
}

/// What an import would change, nothing when it isn't a JSON object.
pub fn read(data: &[u8]) -> Option<Changes> {
    let root = json::object(data)?;
    let (filters, exclusions) = stored();
    Some(compare(&root, &filters, &exclusions))
}

impl Changes {
    pub fn apply(&self) {
        let row = |filter: &Filter| db::Filter {
            id: Bytes::of(&filter.id),
            text: Bytes::of(&filter.text),
            enabled: filter.enabled.into(),
            reversed: filter.reversed.into(),
            case_insensitive: filter.case_insensitive.into(),
            has_dialog_id: filter.dialog_id.is_some().into(),
            dialog_id: filter.dialog_id.unwrap_or(0),
        };
        for filter in &self.new_filters {
            db::put_filter(&row(filter));
        }
        for id in &self.removed_filters {
            db::delete_exclusions_of_filter(id);
            db::delete_filter(id);
        }
        for filter in &self.updated_filters {
            db::update_filter(&row(filter));
        }
        for exclusion in &self.new_exclusions {
            db::add_exclusion(exclusion.dialog_id, &exclusion.filter_id);
        }
        for exclusion in &self.removed_exclusions {
            db::delete_exclusion(exclusion.dialog_id, &exclusion.filter_id);
        }
    }
}

fn format(filters: &[Filter], exclusions: &[Exclusion], peers: &[(i64, String)]) -> String {
    let filters: Vec<Value> = filters
        .iter()
        .map(|filter| {
            json!({
                "caseInsensitive": filter.case_insensitive,
                "dialogId": filter.dialog_id,
                "enabled": filter.enabled,
                "id": format_id(&filter.id),
                "reversed": filter.reversed,
                "text": String::from_utf8_lossy(&filter.text),
            })
        })
        .collect();
    let exclusions: Vec<Value> = exclusions
        .iter()
        .map(|exclusion| {
            json!({
                "dialogId": exclusion.dialog_id,
                "filterId": format_id(&exclusion.filter_id),
            })
        })
        .collect();
    let peers: serde_json::Map<String, Value> =
        peers.iter().map(|(id, name)| (id.to_string(), name.as_str().into())).collect();
    json::pretty(&json!({
        "exclusions": exclusions,
        "filters": filters,
        "peers": peers,
        "removeExclusions": null,
        "removeFiltersById": null,
        "version": VERSION,
    }))
}

pub fn export(peers: &[(i64, String)]) -> String {
    let (filters, exclusions) = stored();
    format(&filters, &exclusions, peers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(byte: u8, text: &str, dialog_id: Option<i64>) -> Filter {
        Filter {
            id: vec![byte; 16],
            text: text.into(),
            enabled: true,
            reversed: false,
            case_insensitive: true,
            dialog_id,
        }
    }

    fn exclusion(dialog_id: i64, byte: u8) -> Exclusion {
        Exclusion { dialog_id, filter_id: vec![byte; 16] }
    }

    #[test]
    fn exported_filters_come_back_unchanged() {
        let filters = [filter(1, "a \"b\"\n\u{1f600}", None), filter(0xab, "x", Some(-1001234567890))];
        let exclusions = [exclusion(-5, 1)];
        let peers = [(-1001234567890, "durov".to_owned())];
        let data = format(&filters, &exclusions, &peers);
        assert!(data.contains("abababab-abab-abab-abab-abababababab"));
        let root = json::object(data.as_bytes()).unwrap();
        let same = compare(&root, &filters, &exclusions);
        let peers = vec![Peer { dialog_id: Some(-1001234567890), hint: "durov".into() }];
        assert_eq!(same, Changes { peers: peers.clone(), ..Default::default() });
        let fresh = compare(&root, &[], &[]);
        assert_eq!(fresh.new_filters, filters);
        assert_eq!(fresh.new_exclusions, exclusions);
        assert_eq!(fresh.peers, peers);
    }

    #[test]
    fn finds_updates_and_removals() {
        let hex = |byte: u8| format!("{byte:02x}").repeat(16);
        let stored = [filter(1, "old", None), filter(2, "gone", None)];
        let root = json!({
            "version": 1,
            "filters": [
                {"id": hex(1), "text": "new", "enabled": true, "caseInsensitive": true, "dialogId": null},
                {"id": hex(9), "text": "first", "dialogId": "77"},
                {"id": hex(9), "text": "last", "dialogId": 78.0},
                {"id": "zz", "text": "skipped"},
                5,
            ],
            "exclusions": [{"dialogId": -5, "filterId": hex(1)}, {"dialogId": "-6", "filterId": hex(1)}],
            "removeFiltersById": [hex(2), hex(3), "bad"],
            "removeExclusions": [{"dialogId": -5, "filterId": hex(1)}, {"dialogId": 1, "filterId": hex(1)}],
            "peers": {"name": "@who", "12": 5},
        });
        let changes = compare(&root, &stored, &[exclusion(-5, 1)]);
        assert_eq!(changes.updated_filters, [filter(1, "new", None)]);
        assert_eq!(changes.new_filters.len(), 1);
        assert_eq!(changes.new_filters[0].text, b"last");
        assert_eq!(changes.new_filters[0].dialog_id, Some(78));
        assert_eq!(changes.new_exclusions, [exclusion(-6, 1)]);
        assert_eq!(changes.removed_filters, [[2; 16]]);
        assert_eq!(changes.removed_exclusions, [exclusion(-5, 1)]);
        assert_eq!(changes.peers.len(), 2);
        assert_eq!(changes.peers[0], Peer { dialog_id: Some(12), hint: String::new() });

        let newer = json!({"version": 3, "removeFiltersById": [hex(2)]});
        assert_eq!(compare(&newer, &stored, &[]), Changes::default());
        assert!(json::object(b"[]").is_none() && json::object(b"{").is_none());
    }
}

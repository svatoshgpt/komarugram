//! What plugins may do: the user's lasting answers and those for this run.

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

use crate::json;

#[derive(Default)]
struct Store {
    granted: BTreeMap<String, BTreeMap<String, bool>>,
    once: HashSet<(String, String)>,
}

impl Store {
    fn read(&mut self, data: &[u8]) {
        let root = json::object(data).unwrap_or_default();
        self.granted = root
            .as_object()
            .into_iter()
            .flatten()
            .map(|(plugin, actions)| {
                let actions = actions.as_object().into_iter().flatten();
                let actions = actions.map(|(key, value)| (key.clone(), *value == true));
                (plugin.clone(), actions.collect())
            })
            .collect();
    }

    fn write(&self) -> String {
        json::pretty(&self.granted)
    }

    fn get(&self, plugin: &str, action: &str) -> Option<bool> {
        let saved = self.granted.get(plugin).and_then(|actions| actions.get(action)).copied();
        saved.or_else(|| self.once.contains(&(plugin.into(), action.into())).then_some(true))
    }
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    let mut store = STORE.lock().unwrap_or_else(|e| e.into_inner());
    f(store.get_or_insert_with(Store::default))
}

pub fn read(data: &[u8]) {
    with(|store| store.read(data))
}

pub fn get(plugin: &str, action: &str) -> Option<bool> {
    with(|store| store.get(plugin, action))
}

/// Gives the file to save.
pub fn set(plugin: &str, action: &str, allowed: bool) -> String {
    with(|store| {
        store.granted.entry(plugin.into()).or_default().insert(action.into(), allowed);
        store.write()
    })
}

pub fn allow_once(plugin: &str, action: &str) {
    with(|store| store.once.insert((plugin.into(), action.into())));
}

/// Gives the file to save when the plugin had lasting answers.
pub fn forget(plugin: &str) -> Option<String> {
    with(|store| store.granted.remove(plugin).map(|_| store.write()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_answers() {
        read(br#"{"a":{"messages.read":true,"messages.send":false,"x":1},"b":5}"#);
        assert_eq!(get("a", "messages.read"), Some(true));
        assert_eq!(get("a", "messages.send"), Some(false));
        assert_eq!(get("a", "x"), Some(false));
        assert_eq!(get("b", "messages.read"), None);
        allow_once("a", "messages.send");
        allow_once("b", "messages.read");
        assert_eq!(get("a", "messages.send"), Some(false));
        assert_eq!(get("b", "messages.read"), Some(true));
        let saved = set("c", "gifts.buy", false);
        assert!(!saved.contains("once") && saved.contains("gifts.buy"));
        assert!(forget("a").is_some() && forget("a").is_none());
        assert_eq!(get("a", "messages.read"), None);
        read(saved.as_bytes());
        assert_eq!(get("a", "messages.read"), Some(true));
        assert_eq!(get("c", "gifts.buy"), Some(false));
        read(b"broken");
        assert_eq!(get("c", "gifts.buy"), None);
    }
}

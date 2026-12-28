//! Message filters: regular expressions run over the text of every message.
//!
//! The `regex` crate matches in linear time, so no filter can hang the
//! client the way a backtracking engine can. Patterns it cannot express,
//! such as lookaround or backreferences, are left to ICU on the C++ side.

use std::collections::{HashMap, HashSet};

use regex::bytes::{Regex, RegexBuilder};

use crate::backup::{Exclusion, Filter};

// Bounds the compiled program, so a huge repetition fails to compile
// instead of taking memory.
const SIZE_LIMIT: usize = 8 << 20;

pub struct Pattern(Regex);

impl Pattern {
    /// The pattern with ICU's multiline flag, or None when this engine
    /// cannot run it.
    pub fn compile(pattern: &str, case_insensitive: bool) -> Option<Pattern> {
        RegexBuilder::new(pattern)
            .multi_line(true)
            .case_insensitive(case_insensitive)
            .size_limit(SIZE_LIMIT)
            .build()
            .ok()
            .map(Pattern)
    }

    /// Whether the pattern occurs anywhere in UTF-8 `text`.
    pub fn find(&self, text: &[u8]) -> bool {
        self.0.is_match(text)
    }
}

struct Rule {
    id: Vec<u8>,
    pattern: Pattern,
    reversed: bool,
}

impl Rule {
    fn matches(&self, text: &[u8]) -> bool {
        self.pattern.find(text) != self.reversed
    }
}

/// All enabled filters that this engine can run.
#[derive(Default)]
pub struct Set {
    shared: Vec<Rule>,
    dialogs: HashMap<i64, Vec<Rule>>,
    excluded: HashSet<(i64, Vec<u8>)>,
}

impl Set {
    /// Also gives the filters left to ICU.
    pub fn new(filters: Vec<Filter>, exclusions: Vec<Exclusion>) -> (Set, Vec<Filter>) {
        let mut set = Set::default();
        let mut left = Vec::new();
        for filter in filters {
            if !filter.enabled || filter.text.is_empty() {
                continue;
            }
            let text = String::from_utf8_lossy(&filter.text);
            let Some(pattern) = Pattern::compile(&text, filter.case_insensitive) else {
                left.push(filter);
                continue;
            };
            let rule = Rule { id: filter.id, pattern, reversed: filter.reversed };
            match filter.dialog_id {
                Some(id) => set.dialogs.entry(id).or_default().push(rule),
                None => set.shared.push(rule),
            }
        }
        set.excluded = exclusions.into_iter().map(|e| (e.dialog_id, e.filter_id)).collect();
        (set, left)
    }

    pub fn find(&self, dialog_id: i64, text: &[u8]) -> bool {
        self.dialogs.get(&dialog_id).into_iter().flatten().any(|rule| rule.matches(text))
            || self.shared.iter().any(|rule| {
                rule.matches(text)
                    && (self.excluded.is_empty()
                        || !self.excluded.contains(&(dialog_id, rule.id.clone())))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, case_insensitive: bool, text: &str) -> bool {
        Pattern::compile(pattern, case_insensitive).unwrap().find(text.as_bytes())
    }

    #[test]
    fn matching() {
        assert!(matches("реклама", false, "Тут реклама канала"));
        assert!(!matches("реклама", false, "Тут РЕКЛАМА канала"));
        assert!(matches("реклама", true, "Тут РЕКЛАМА канала"));
        assert!(matches(r"^\d+$", false, "first line\n12345\nlast"));
        assert!(matches(r"\bt\.me/\w+", false, "join t.me/some_channel now"));
        assert!(!matches(r"\bcat\b", false, "concatenate"));
    }

    #[test]
    fn unsupported_patterns_go_to_icu() {
        assert!(Pattern::compile(r"foo(?=bar)", false).is_none());
        assert!(Pattern::compile(r"(a)\1", false).is_none());
        assert!(Pattern::compile(r"(unclosed", false).is_none());
    }

    #[test]
    fn no_catastrophic_backtracking() {
        let text = "a".repeat(5000) + "!";
        let started = std::time::Instant::now();
        assert!(!matches(r"^(a+)+$", false, &text));
        assert!(started.elapsed().as_secs() < 2);
    }

    #[test]
    fn applies_filters_to_dialogs() {
        let filter = |id: u8, text: &str, dialog_id, reversed, enabled| Filter {
            id: vec![id],
            text: text.into(),
            enabled,
            reversed,
            case_insensitive: true,
            dialog_id,
        };
        let filters = vec![
            filter(1, "spam", None, false, true),
            filter(2, "^ok$", Some(5), true, true),
            filter(3, "off", None, false, false),
            filter(4, "", None, true, true),
            filter(5, "a(?=b)", None, false, true),
        ];
        let exclusions = vec![Exclusion { dialog_id: 7, filter_id: vec![1] }];
        let (set, left) = Set::new(filters, exclusions);
        assert_eq!(left.iter().map(|filter| filter.id[0]).collect::<Vec<_>>(), [5]);
        assert!(set.find(1, b"SPAM here") && !set.find(1, b"off"));
        assert!(!set.find(7, b"spam"));
        assert!(set.find(5, b"other") && !set.find(5, b"ok"));
        assert!(!Set::default().find(1, b"x"));
    }
}

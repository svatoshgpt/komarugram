use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Unit {
    Letters,
    Words,
    Paragraphs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Copied {
    pub name: String,
    pub sent: String,
    pub text: String,
    /// Who is answered and the beginning of that text.
    pub reply: Option<(String, String)>,
    pub forwarded: Option<String>,
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut i = index.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn char_at(text: &str, pos: usize) -> Option<char> {
    text.get(pos..)?.chars().next()
}

fn prev_char_start(text: &str, pos: usize) -> usize {
    if pos == 0 {
        0
    } else {
        floor_char_boundary(text, pos - 1)
    }
}

fn clamp_range(text: &str, r: &Range<usize>) -> Option<Range<usize>> {
    let start = floor_char_boundary(text, r.start);
    let end = floor_char_boundary(text, r.end);
    (start < end).then_some(start..end)
}

fn is_word_separator(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\n'
            | '.'
            | ','
            | '?'
            | '!'
            | '@'
            | '#'
            | '$'
            | ':'
            | ';'
            | '-'
            | '<'
            | '>'
            | '['
            | ']'
            | '('
            | ')'
            | '{'
            | '}'
            | '='
            | '/'
            | '+'
            | '%'
            | '&'
            | '^'
            | '*'
            | '\''
            | '"'
            | '`'
            | '~'
            | '|'
            | '\u{2013}'
            | '\u{2014}'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{201C}'
            | '\u{201D}'
            | '\u{2026}'
            | '\u{FFFC}'
    )
}

fn is_word_separator_at(text: &str, pos: usize) -> bool {
    let Some(ch) = char_at(text, pos) else {
        return true;
    };
    let is_apostrophe = matches!(ch, '\'' | '\u{2018}' | '\u{2019}');
    if !is_apostrophe {
        return is_word_separator(ch);
    }
    let left_edge = pos == 0
        || char_at(text, prev_char_start(text, pos)).map_or(true, is_word_separator);
    let next = pos + ch.len_utf8();
    let right_edge =
        next >= text.len() || char_at(text, next).map_or(true, is_word_separator);
    left_edge || right_edge
}

fn is_paragraph_separator(ch: char) -> bool {
    ch == '\n'
}

fn is_space(ch: char) -> bool {
    ch.is_whitespace()
        || (ch as u32) < 32
        || matches!(ch, '\u{2029}' | '\u{2028}' | '\u{FFFC}')
}

fn is_diacritic(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x0674
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFC5E..=0xFC63
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xE0100..=0xE01EF
    )
}

fn snap_combining_left(text: &str, mut pos: usize) -> usize {
    while pos > 0 && char_at(text, pos).map_or(false, is_diacritic) {
        pos = prev_char_start(text, pos);
    }
    pos
}

fn snap_combining_right(text: &str, mut pos: usize) -> usize {
    while let Some(ch) = char_at(text, pos) {
        if is_diacritic(ch) {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    pos
}

fn find_object_at(text: &str, objects: &[Range<usize>], pos: usize) -> Option<Range<usize>> {
    objects
        .iter()
        .filter_map(|raw| clamp_range(text, raw))
        .find(|r| r.start <= pos && pos < r.end)
}

pub(super) fn adjust(
    text: &str,
    from: usize,
    to: usize,
    unit: Unit,
    mono: &[Range<usize>],
    objects: &[Range<usize>],
) -> Range<usize> {
    let len = text.len();
    let (from, to) = (from.min(to), from.max(to));
    let mut from = floor_char_boundary(text, from);
    let mut to = floor_char_boundary(text, to);
    if from >= len {
        return from..to;
    }

    let prev_from = from;
    from = snap_combining_left(text, from);
    if to == prev_from {
        to = from;
    } else if to > from {
        to = snap_combining_right(text, to);
    }

    if unit == Unit::Words || unit == Unit::Paragraphs {
        if let Some(r) = find_object_at(text, objects, from) {
            return r;
        }
        if to > from {
            let last = prev_char_start(text, to);
            if let Some(r) = find_object_at(text, objects, last) {
                return r;
            }
        }
    }

    if unit == Unit::Paragraphs {
        for raw in mono {
            let Some(r) = clamp_range(text, raw) else {
                continue;
            };
            if from >= r.start && to <= r.end {
                let mut mto = r.end;
                while mto > 0 {
                    let prev = prev_char_start(text, mto);
                    match char_at(text, prev) {
                        Some(ch) if is_space(ch) => mto = prev,
                        _ => break,
                    }
                }
                if mto >= r.start {
                    return r.start..mto;
                }
            }
        }

        if !char_at(text, from).map_or(false, is_paragraph_separator) {
            while from > 0 {
                let prev = prev_char_start(text, from);
                if char_at(text, prev).map_or(false, is_paragraph_separator) {
                    break;
                }
                from = prev;
            }
        }
        if to < len {
            if let Some(ch) = char_at(text, to) {
                if is_paragraph_separator(ch) {
                    to += ch.len_utf8();
                } else {
                    while to < len {
                        match char_at(text, to) {
                            Some(c) if !is_paragraph_separator(c) => to += c.len_utf8(),
                            _ => break,
                        }
                    }
                }
            }
        }
        from = snap_combining_left(text, from);
        if to > from {
            to = snap_combining_right(text, to);
        }
    } else if unit == Unit::Words {
        if !is_word_separator_at(text, from) {
            while from > 0 {
                let prev = prev_char_start(text, from);
                if is_word_separator_at(text, prev) {
                    break;
                }
                from = prev;
            }
        }
        if to < len {
            if let Some(ch) = char_at(text, to) {
                if is_word_separator_at(text, to) {
                    to += ch.len_utf8();
                } else {
                    while to < len {
                        match char_at(text, to) {
                            Some(c) if !is_word_separator_at(text, to) => to += c.len_utf8(),
                            _ => break,
                        }
                    }
                }
            }
        }
        from = snap_combining_left(text, from);
        if to > from {
            to = snap_combining_right(text, to);
        }
    }

    from..to
}

fn single_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.chars() {
        if matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            if !out.is_empty() && !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = ch == ' ';
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn wrap_item(item: &Copied, english: bool) -> String {
    let reply = item.reply.as_ref().map(|(name, quote)| (single_line(name), single_line(quote)));
    let forwarded = item
        .forwarded
        .as_deref()
        .map(single_line)
        .filter(|s| !s.is_empty());

    let mut out = String::new();
    out.push('[');
    out.push_str(&item.sent);
    out.push_str("] ");
    out.push_str(&item.name);

    if reply.is_none() && forwarded.is_none() {
        out.push_str(": ");
        out.push_str(&item.text);
        return out;
    }

    if let Some((name, _)) = &reply {
        out.push_str(if english { " in reply to " } else { " в ответ " });
        out.push_str(name);
    }
    out.push(':');

    if let Some(ref fwd) = forwarded {
        out.push('\n');
        out.push_str(if english {
            "Forwarded from "
        } else {
            "Переслано от "
        });
        out.push_str(fwd);
    }

    let quote = reply.as_ref().map(|(_, quote)| quote.as_str()).filter(|q| !q.is_empty());
    if let Some(q) = quote {
        out.push_str("\n> ");
        out.push_str(q);
        if !item.text.is_empty() {
            out.push('\n');
        }
    } else if forwarded.is_none() {
        out.push(' ');
    } else if !item.text.is_empty() {
        out.push('\n');
    }

    out.push_str(&item.text);
    out
}

pub(super) fn joined(items: &[Copied], english: bool) -> String {
    if items.is_empty() {
        return String::new();
    }
    if items.len() == 1 {
        return items[0].text.clone();
    }
    let mut out = String::new();
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&wrap_item(item, english));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_russian_and_punctuation() {
        let s = "Привет, мир!";
        assert_eq!(adjust(s, 4, 4, Unit::Words, &[], &[]), 0..12);
        assert_eq!(adjust(s, 5, 5, Unit::Words, &[], &[]), 0..12);
        assert_eq!(adjust(s, 12, 12, Unit::Words, &[], &[]), 12..13);
        assert_eq!(adjust(s, 14, 14, Unit::Words, &[], &[]), 14..20);
        assert_eq!(adjust(s, 20, 20, Unit::Words, &[], &[]), 20..21);
    }

    #[test]
    fn words_english_and_apostrophe() {
        let s = "Hello, don't stop!";
        assert_eq!(adjust(s, 0, 0, Unit::Words, &[], &[]), 0..5);
        assert_eq!(adjust(s, 5, 5, Unit::Words, &[], &[]), 5..6);
        assert_eq!(adjust(s, 8, 8, Unit::Words, &[], &[]), 7..12);
        assert_eq!(adjust(s, 10, 10, Unit::Words, &[], &[]), 7..12);

        let q = "Hi ''quoted'!";
        assert_eq!(adjust(q, 4, 4, Unit::Words, &[], &[]), 4..5);
        assert_eq!(adjust(q, 6, 6, Unit::Words, &[], &[]), 5..11);
    }

    #[test]
    fn emoji_combining_and_objects() {
        let s = "a 😀 b";
        assert_eq!(adjust(s, 4, 4, Unit::Words, &[], &[]), 2..6);
        assert_eq!(adjust(s, 4, 5, Unit::Letters, &[], &[]), 2..2);
        assert_eq!(adjust(s, 4, 6, Unit::Letters, &[], &[]), 2..6);

        let obj = "a😀b";
        assert_eq!(adjust(obj, 0, 5, Unit::Words, &[], &[1..5]), 1..5);
        assert_eq!(adjust(obj, 3, 3, Unit::Paragraphs, &[], &[1..5]), 1..5);

        let comb = "e\u{0301}x";
        assert_eq!(adjust(comb, 0, 2, Unit::Letters, &[], &[]), 0..3);
        assert_eq!(adjust(comb, 2, 4, Unit::Letters, &[], &[]), 0..4);
        assert_eq!(adjust(comb, 2, 2, Unit::Letters, &[], &[]), 0..0);
    }

    #[test]
    fn empty_and_invalid_ranges() {
        assert_eq!(adjust("", 0, 0, Unit::Words, &[], &[]), 0..0);
        assert_eq!(adjust("", 5, 10, Unit::Paragraphs, &[], &[]), 0..0);
        assert_eq!(adjust("", 10, 2, Unit::Letters, &[], &[]), 0..0);

        assert_eq!(adjust("hello", 4, 2, Unit::Words, &[], &[]), 0..5);
        assert_eq!(adjust("hello", 100, 200, Unit::Words, &[], &[]), 5..5);
        assert_eq!(adjust("hello", 1, 100, Unit::Letters, &[], &[]), 1..5);
    }

    #[test]
    fn paragraphs_and_mono() {
        let s = "first\nsecond\nthird";
        assert_eq!(adjust(s, 7, 8, Unit::Paragraphs, &[], &[]), 6..12);
        assert_eq!(adjust(s, 5, 5, Unit::Paragraphs, &[], &[]), 5..6);
        assert_eq!(adjust(s, 1, 5, Unit::Paragraphs, &[], &[]), 0..6);
        assert_eq!(adjust(s, 14, 15, Unit::Paragraphs, &[], &[]), 13..18);

        let m = "text\nline1\nline2  \nafter";
        let mono = [5..18];
        assert_eq!(adjust(m, 6, 12, Unit::Paragraphs, &mono, &[]), 5..16);
        assert_eq!(adjust(m, 0, 12, Unit::Paragraphs, &mono, &[]), 0..18);
    }

    #[test]
    fn joined_one_and_three_items() {
        let one = [Copied {
            name: "Alice".to_string(),
            sent: "12:00".to_string(),
            text: "Single message".to_string(),
            reply: Some(("Bob".to_string(), "ignored on single".to_string())),
            forwarded: Some("Bob".to_string()),
        }];
        assert_eq!(joined(&one, true), "Single message");
        assert_eq!(joined(&one, false), "Single message");
        assert_eq!(joined(&[], true), "");

        let three = [
            Copied {
                name: "Алиса".to_string(),
                sent: "12:00".to_string(),
                text: "Привет".to_string(),
                reply: None,
                forwarded: None,
            },
            Copied {
                name: "Борис".to_string(),
                sent: "12:01".to_string(),
                text: "Ответ".to_string(),
                reply: Some(("Алиса".to_string(), "Привет\nмир".to_string())),
                forwarded: None,
            },
            Copied {
                name: "Вера".to_string(),
                sent: "12:02".to_string(),
                text: "Смотри".to_string(),
                reply: None,
                forwarded: Some("Глеб".to_string()),
            },
        ];
        assert_eq!(
            joined(&three, false),
            "[12:00] Алиса: Привет\n\
             [12:01] Борис в ответ Алиса:\n> Привет мир\nОтвет\n\
             [12:02] Вера:\nПереслано от Глеб\nСмотри"
        );
        assert_eq!(
            joined(&three, true),
            "[12:00] Алиса: Привет\n\
             [12:01] Борис in reply to Алиса:\n> Привет мир\nОтвет\n\
             [12:02] Вера:\nForwarded from Глеб\nСмотри"
        );
    }
}

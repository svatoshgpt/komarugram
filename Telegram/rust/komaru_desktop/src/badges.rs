use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub color: Option<u32>,
    pub alpha: u8,
}

pub type List = HashMap<i64, Face>;

pub fn parse(data: &str) -> List {
    let mut list = List::new();
    for line in data.lines() {
        let mut fields = line.split(',').map(str::trim);
        let Some(id) = fields
            .next()
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v > 0)
        else {
            continue;
        };
        let color = |field: Option<&str>, fallback| match field.and_then(|v| v.strip_prefix('#')) {
            Some(v) if v.eq_ignore_ascii_case("md3") => None,
            Some(v) if v.len() == 6 => u32::from_str_radix(v, 16)
                .ok()
                .map(Some)
                .unwrap_or(fallback),
            _ => fallback,
        };
        let particles = color(fields.next(), Some(0xffad32));
        let color = color(fields.next(), particles);
        let alpha = fields
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(255)
            .clamp(0, 255) as u8;
        list.entry(id).or_insert(Face { color, alpha });
    }
    list
}

#[cfg(windows)]
pub fn fetch(developers: bool) -> Option<List> {
    let path = if developers {
        "/svatoshgpt/300f51e5b67854aa23ab5b592bca0aa8/raw/badges.txt"
    } else {
        "/svatoshgpt/300f51e5b67854aa23ab5b592bca0aa8/raw/donates.txt"
    };
    let mut data = Vec::new();
    crate::http::get("gist.githubusercontent.com", path, 1024 * 1024, &mut data).ok()?;
    Some(parse(std::str::from_utf8(&data).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_original_badge_colors_and_ignores_invalid_peers() {
        let list = parse("# comment\n0\n-1\nabc\n123,#00AA00,#333366,128\n123\n44,#MD3\n45,#bad\n");
        assert_eq!(list.len(), 3);
        assert_eq!(
            list[&123],
            Face {
                color: Some(0x333366),
                alpha: 128
            }
        );
        assert_eq!(list[&44].color, None);
        assert_eq!(list[&45].color, Some(0xffad32));
    }
}

//! Numbers of phones by patterns of countries, by `countries/countries_instance.cpp`.

const CODES: &[(&str, &[&str], &[&str])] = &[
    ("376", &[], &["XX XX XX"]),
    ("971", &[], &["XX XXX XXXX"]),
    ("93", &[], &["XXX XXX XXX"]),
    ("1268", &[], &["XXX XXXX"]),
    ("1264", &[], &["XXX XXXX"]),
    ("355", &[], &["XX XXX XXXX"]),
    ("374", &[], &["XX XXX XXX"]),
    ("244", &[], &["XXX XXX XXX"]),
    ("54", &[], &[]),
    ("1684", &[], &["XXX XXXX"]),
    ("43", &[], &["X XXXXXXXX"]),
    ("61", &[], &["X XXXX XXXX"]),
    ("297", &[], &["XXX XXXX"]),
    ("994", &[], &["XX XXX XXXX"]),
    ("387", &[], &["XX XXX XXX"]),
    ("1246", &[], &["XXX XXXX"]),
    ("880", &[], &["XX XXX XXX"]),
    ("32", &[], &["XXX XX XX XX"]),
    ("226", &[], &["XX XX XX XX"]),
    ("359", &[], &[]),
    ("973", &[], &["XXXX XXXX"]),
    ("257", &[], &["XX XX XXXX"]),
    ("229", &[], &["XX XXX XXX"]),
    ("1441", &[], &["XXX XXXX"]),
    ("673", &[], &["XXX XXXX"]),
    ("591", &[], &["X XXX XXXX"]),
    ("599", &[], &[]),
    ("55", &[], &["XX XXXXX XXXX"]),
    ("1242", &[], &["XXX XXXX"]),
    ("975", &[], &["XX XXX XXX"]),
    ("267", &[], &["XX XXX XXX"]),
    ("375", &[], &["XX XXX XXXX"]),
    ("501", &[], &[]),
    ("1", &["403"], &["XXX XXX XXXX"]),
    ("243", &[], &["XX XXX XXXX"]),
    ("236", &[], &["XX XX XX XX"]),
    ("242", &[], &["XX XXX XXXX"]),
    ("41", &[], &["XX XXX XXXX"]),
    ("225", &[], &["XX XX XX XXXX"]),
    ("682", &[], &[]),
    ("56", &[], &["X XXXX XXXX"]),
    ("237", &[], &["XXXX XXXX"]),
    ("86", &[], &["XXX XXXX XXXX"]),
    ("57", &[], &["XXX XXX XXXX"]),
    ("506", &[], &["XXXX XXXX"]),
    ("53", &[], &["X XXX XXXX"]),
    ("238", &[], &["XXX XXXX"]),
    ("599", &["9"], &[]),
    ("357", &[], &["XXXX XXXX"]),
    ("420", &[], &["XXX XXX XXX"]),
    ("49", &[], &["XXXX XXXXXXX"]),
    ("253", &[], &["XX XX XX XX"]),
    ("45", &[], &["XXXX XXXX"]),
    ("1767", &[], &["XXX XXXX"]),
    ("1809", &[], &["XXX XXXX"]),
    ("213", &[], &["XXX XX XX XX"]),
    ("593", &[], &["XX XXX XXXX"]),
    ("372", &[], &["XXXX XXXX"]),
    ("20", &[], &["XX XXXX XXXX"]),
    ("291", &[], &["X XXX XXX"]),
    ("34", &[], &["XXX XXX XXX"]),
    ("251", &[], &["XX XXX XXXX"]),
    ("358", &[], &[]),
    ("679", &[], &["XXX XXXX"]),
    ("500", &[], &[]),
    ("691", &[], &[]),
    ("298", &[], &["XXX XXX"]),
    ("33", &[], &["X XX XX XX XX"]),
    ("241", &[], &["X XX XX XX"]),
    ("44", &[], &["XXXX XXXXXX"]),
    ("1473", &[], &["XXX XXXX"]),
    ("995", &[], &["XXX XXX XXX"]),
    ("594", &[], &[]),
    ("233", &[], &["XX XXX XXXX"]),
    ("350", &[], &["XXXX XXXX"]),
    ("299", &[], &["XXX XXX"]),
    ("220", &[], &["XXX XXXX"]),
    ("224", &[], &["XXX XXX XXX"]),
    ("590", &[], &["XXX XX XX XX"]),
    ("240", &[], &["XXX XXX XXX"]),
    ("30", &[], &["XXX XXX XXXX"]),
    ("502", &[], &["X XXX XXXX"]),
    ("1671", &[], &["XXX XXXX"]),
    ("245", &[], &["XXX XXXX"]),
    ("592", &[], &[]),
    ("852", &[], &["X XXX XXXX"]),
    ("504", &[], &["XXXX XXXX"]),
    ("385", &[], &["XX XXX XXX"]),
    ("509", &[], &["XXXX XXXX"]),
    ("36", &[], &["XXX XXX XXX"]),
    ("62", &[], &["XXX XXXXXX"]),
    ("353", &[], &["XX XXX XXXX"]),
    ("972", &[], &["XX XXX XXXX"]),
    ("91", &[], &["XXXXX XXXXX"]),
    ("246", &[], &["XXX XXXX"]),
    ("964", &[], &["XXX XXX XXXX"]),
    ("98", &[], &["XXX XXX XXXX"]),
    ("354", &[], &["XXX XXXX"]),
    ("39", &[], &["XXX XXX XXX"]),
    ("1876", &[], &["XXX XXXX"]),
    ("962", &[], &["X XXXX XXXX"]),
    ("81", &[], &["XX XXXX XXXX"]),
    ("254", &[], &["XXX XXX XXX"]),
    ("996", &[], &["XXX XXXXXX"]),
    ("855", &[], &["XX XXX XXX"]),
    ("686", &[], &["XXXX XXXX"]),
    ("269", &[], &["XXX XXXX"]),
    ("1869", &[], &["XXX XXXX"]),
    ("850", &[], &[]),
    ("82", &[], &["XX XXXX XXX"]),
    ("965", &[], &["XXXX XXXX"]),
    ("1345", &[], &["XXX XXXX"]),
    ("7", &["6"], &["XXX XXX XX XX"]),
    ("856", &[], &["XX XX XXX XXX"]),
    ("961", &[], &["XX XXX XXX"]),
    ("1758", &[], &["XXX XXXX"]),
    ("423", &[], &["XXX XXXX"]),
    ("94", &[], &["XX XXX XXXX"]),
    ("231", &[], &["XX XXX XXXX"]),
    ("266", &[], &["XX XXX XXX"]),
    ("370", &[], &["XXX XXXXX"]),
    ("352", &[], &["XXX XXX XXX"]),
    ("371", &[], &["XXX XXXXX"]),
    ("218", &[], &["XX XXX XXXX"]),
    ("212", &[], &["XX XXX XXXX"]),
    ("377", &[], &["XXXX XXXX"]),
    ("373", &[], &["XX XXX XXX"]),
    ("382", &[], &[]),
    ("261", &[], &["XX XX XXX XX"]),
    ("692", &[], &[]),
    ("389", &[], &["XX XXX XXX"]),
    ("223", &[], &["XXXX XXXX"]),
    ("95", &[], &[]),
    ("976", &[], &["XX XX XXXX"]),
    ("853", &[], &["XXXX XXXX"]),
    ("1670", &[], &["XXX XXXX"]),
    ("596", &[], &[]),
    ("222", &[], &["XXXX XXXX"]),
    ("1664", &[], &["XXX XXXX"]),
    ("356", &[], &["XX XX XX XX"]),
    ("230", &[], &["XXXX XXXX"]),
    ("960", &[], &["XXX XXXX"]),
    ("265", &[], &["XX XXX XXXX"]),
    ("52", &[], &[]),
    ("60", &[], &["XX XXXX XXXX"]),
    ("258", &[], &["XX XXX XXXX"]),
    ("264", &[], &["XX XXX XXXX"]),
    ("687", &[], &[]),
    ("227", &[], &["XX XX XX XX"]),
    ("672", &[], &[]),
    ("234", &[], &["XX XXXX XXXX"]),
    ("505", &[], &["XXXX XXXX"]),
    ("31", &[], &["X XX XX XX XX"]),
    ("47", &[], &["XXXX XXXX"]),
    ("977", &[], &["XX XXXX XXXX"]),
    ("674", &[], &[]),
    ("683", &[], &[]),
    ("64", &[], &["XXXX XXXX"]),
    ("968", &[], &["XXXX XXXX"]),
    ("507", &[], &["XXXX XXXX"]),
    ("51", &[], &["XXX XXX XXX"]),
    ("689", &[], &[]),
    ("675", &[], &[]),
    ("63", &[], &["XXX XXX XXXX"]),
    ("92", &[], &["XXX XXX XXXX"]),
    ("48", &[], &["XXX XXX XXX"]),
    ("508", &[], &[]),
    ("1787", &[], &["XXX XXXX"]),
    ("970", &[], &["XXX XX XXXX"]),
    ("351", &[], &["XXX XXX XXX"]),
    ("680", &[], &[]),
    ("595", &[], &["XXX XXX XXX"]),
    ("974", &[], &["XX XXX XXX"]),
    ("262", &[], &["XXX XXX XXX"]),
    ("40", &[], &["XXX XXX XXX"]),
    ("381", &[], &["XX XXX XXXX"]),
    ("7", &[], &["XXX XXX XXXX"]),
    ("250", &[], &["XXX XXX XXX"]),
    ("966", &[], &["XX XXX XXXX"]),
    ("677", &[], &[]),
    ("248", &[], &["X XX XX XX"]),
    ("249", &[], &["XX XXX XXXX"]),
    ("46", &[], &["XX XXX XXXX"]),
    ("65", &[], &["XXXX XXXX"]),
    ("247", &[], &[]),
    ("386", &[], &["XX XXX XXX"]),
    ("421", &[], &["XXX XXX XXX"]),
    ("232", &[], &["XX XXX XXX"]),
    ("378", &[], &["XXX XXX XXXX"]),
    ("221", &[], &["XX XXX XXXX"]),
    ("252", &[], &["XX XXX XXX"]),
    ("597", &[], &["XXX XXXX"]),
    ("211", &[], &["XX XXX XXXX"]),
    ("239", &[], &["XX XXXXX"]),
    ("503", &[], &["XXXX XXXX"]),
    ("1721", &[], &["XXX XXXX"]),
    ("963", &[], &["XXX XXX XXX"]),
    ("268", &[], &["XXXX XXXX"]),
    ("1649", &[], &["XXX XXXX"]),
    ("235", &[], &["XX XX XX XX"]),
    ("228", &[], &["XX XXX XXX"]),
    ("66", &[], &["X XXXX XXXX"]),
    ("992", &[], &["XX XXX XXXX"]),
    ("690", &[], &[]),
    ("670", &[], &[]),
    ("993", &[], &["XX XXXXXX"]),
    ("216", &[], &["XX XXX XXX"]),
    ("676", &[], &[]),
    ("90", &[], &["XXX XXX XXXX"]),
    ("1868", &[], &["XXX XXXX"]),
    ("688", &[], &[]),
    ("886", &[], &["XXX XXX XXX"]),
    ("255", &[], &["XX XXX XXXX"]),
    ("380", &[], &["XX XXX XX XX"]),
    ("256", &[], &["XX XXX XXXX"]),
    ("1", &[], &["XXX XXX XXXX"]),
    ("598", &[], &["X XXX XXXX"]),
    ("998", &[], &["XX XXX XX XX"]),
    ("1784", &[], &["XXX XXXX"]),
    ("58", &[], &["XXX XXX XXXX"]),
    ("1284", &[], &["XXX XXXX"]),
    ("1340", &[], &["XXX XXXX"]),
    ("84", &[], &[]),
    ("678", &[], &[]),
    ("681", &[], &[]),
    ("685", &[], &[]),
    ("383", &[], &["XXXX XXXX"]),
    ("967", &[], &["XXX XXX XXX"]),
    ("27", &[], &["XX XXX XXXX"]),
    ("260", &[], &["XX XXX XXXX"]),
    ("263", &[], &["XX XXX XXXX"]),
];

pub fn format(phone: &str) -> String {
    let phone = phone.strip_prefix('+').unwrap_or(phone);
    if phone.is_empty() {
        return String::new();
    }

    let mut best: Option<(&str, &str, &[&str])> = None;
    let mut best_len = 0usize;

    for &(calling_code, prefixes, patterns) in CODES {
        if let Some(rest) = phone.strip_prefix(calling_code) {
            // CallingCodeInfo replaces empty prefixes with a single empty prefix.
            let prefixes: &[&str] = if prefixes.is_empty() { &[""] } else { prefixes };
            for &prefix in prefixes {
                let len = calling_code.len() + prefix.len();
                if len > best_len && rest.starts_with(prefix) {
                    best = Some((calling_code, rest, patterns));
                    best_len = len;
                }
            }
        }
    }

    let Some((calling_code, formatted_part, patterns)) = best else {
        return format!("+{phone}");
    };

    let mut formatted_result = formatted_part.to_string();
    let mut max_matched_digits = 0usize;

    for &pattern in patterns {
        let mut result = String::with_capacity(formatted_part.len() + pattern.len());
        let mut pat = pattern.chars().peekable();
        let mut is_failed_match = false;
        let mut matched_digits = 0usize;

        for c in formatted_part.chars() {
            while let Some(&pc) = pat.peek() {
                if pc == 'X' || pc.is_ascii_digit() {
                    break;
                }
                result.push(pc);
                pat.next();
            }
            match pat.next() {
                None | Some('X') => result.push(c),
                Some(pc) if c == pc => {
                    matched_digits += 1;
                    result.push(c);
                }
                Some(_) => {
                    is_failed_match = true;
                    break;
                }
            }
        }

        if !is_failed_match && matched_digits >= max_matched_digits {
            max_matched_digits = matched_digits;
            formatted_result = result;
        }
    }

    format!("+{calling_code} {formatted_result}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_length() {
        assert_eq!(CODES.len(), 231);
    }

    #[test]
    fn russia() {
        assert_eq!(format("79990001122"), "+7 999 000 1122");
        assert_eq!(format("+79990001122"), "+7 999 000 1122");
        assert_eq!(format("7999"), "+7 999");
        assert_eq!(format("7999000112233"), "+7 999 000 112233");
    }

    #[test]
    fn ukraine() {
        assert_eq!(format("380501234567"), "+380 50 123 45 67");
    }

    #[test]
    fn usa() {
        assert_eq!(format("12025550123"), "+1 202 555 0123");
        assert_eq!(format("12681234567"), "+1268 123 4567");
    }

    #[test]
    fn uk() {
        assert_eq!(format("447911123456"), "+44 7911 123456");
    }

    #[test]
    fn kazakhstan() {
        assert_eq!(format("76011234567"), "+7 601 123 45 67");
    }

    #[test]
    fn unknown_and_no_pattern() {
        assert_eq!(format("00012345"), "+00012345");
        assert_eq!(format("+00012345"), "+00012345");
        assert_eq!(format("541112345678"), "+54 1112345678");
    }

    #[test]
    fn empty_and_non_ascii() {
        assert_eq!(format(""), "");
        assert_eq!(format("+"), "");
        assert_eq!(format("abc"), "+abc");
        assert_eq!(format("привет"), "+привет");
        assert_eq!(format("7привет"), "+7 при вет");
        assert_eq!(format("+📞123"), "+📞123");
    }
}

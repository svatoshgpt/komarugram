const NANOS_IN_ONE: i64 = 1_000_000_000;
const GRAM_DIGITS: i32 = 9;

pub fn balance_parts(nanos: i64, separator: char, group: char) -> Option<(String, String)> {
    if nanos <= 0 {
        return None;
    }
    let mut fraction = if nanos % NANOS_IN_ONE != 0 {
        gram_minor_part(nanos, separator)
    } else {
        String::new()
    };
    if fraction.chars().count() > 3 {
        fraction = fraction.chars().take(3).collect();
    }
    let whole = format_grouped(nanos / NANOS_IN_ONE, group);
    Some((whole, fraction))
}

fn tiny_amount_fraction(units: i64, scale: i32, decimals: i32) -> String {
    if units <= 0 || decimals < 0 || scale <= decimals {
        return String::new();
    }
    let mut limit: i64 = 1;
    for _ in decimals..scale {
        limit *= 10;
    }
    if units >= limit {
        return String::new();
    }
    let mut position = decimals + 1;
    let mut step = limit / 10;
    while units < step {
        position += 1;
        step /= 10;
    }
    let mut digit = units / step;
    if (units % step) * 2 >= step {
        digit += 1;
    }
    if digit == 10 {
        digit = 1;
        position -= 1;
        if position == 0 {
            return String::new();
        }
    }
    let mut out = String::with_capacity(position as usize);
    out.extend(std::iter::repeat_n('0', (position - 1) as usize));
    out.push((b'0' + digit as u8) as char);
    out
}

fn gram_minor_part(amount_nano: i64, separator: char) -> String {
    let tiny = tiny_amount_fraction(amount_nano, GRAM_DIGITS, 0);
    if !tiny.is_empty() {
        return format!("{separator}{tiny}");
    }
    let cents = (amount_nano % NANOS_IN_ONE).abs() / (NANOS_IN_ONE / 100);
    format!("{separator}{cents:02}")
}

fn format_grouped(value: i64, group: char) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(group);
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(nanos: i64) -> Option<(String, String)> {
        balance_parts(nanos, ',', ' ')
    }

    #[test]
    fn zero_and_negative() {
        assert_eq!(parts(0), None);
        assert_eq!(parts(-1), None);
        assert_eq!(parts(-NANOS_IN_ONE), None);
        assert_eq!(parts(i64::MIN), None);
    }

    #[test]
    fn one_nano() {
        assert_eq!(parts(1), Some(("0".to_string(), ",00".to_string())));
    }

    #[test]
    fn sub_ton_amounts() {
        assert_eq!(
            parts(10_000_000),
            Some(("0".to_string(), ",01".to_string()))
        );
        assert_eq!(
            parts(19_000_000),
            Some(("0".to_string(), ",02".to_string()))
        );
    }

    #[test]
    fn whole_and_grouped_amounts() {
        assert_eq!(
            parts(1_000_000_000),
            Some(("1".to_string(), String::new()))
        );
        assert_eq!(
            parts(4_570_000_000),
            Some(("4".to_string(), ",57".to_string()))
        );
        assert_eq!(
            parts(1_234_500_000_000),
            Some(("1 234".to_string(), ",50".to_string()))
        );
        assert_eq!(
            parts(1_234_567_891_000_000),
            Some(("1 234 567".to_string(), ",89".to_string()))
        );
        assert_eq!(
            parts(i64::MAX),
            Some(("9 223 372 036".to_string(), ",85".to_string()))
        );
    }
}

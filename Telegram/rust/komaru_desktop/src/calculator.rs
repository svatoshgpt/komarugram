use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const COINS: &[(&str, &str)] = &[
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

#[derive(Default)]
pub struct Rates {
    prices: HashMap<String, f64>,
    fetched: Option<Instant>,
}

fn get(host: &str, path: &str) -> Value {
    let mut bytes = vec![];
    if crate::http::get(host, path, 512 * 1024, &mut bytes).is_err() {
        return Value::Null;
    }
    serde_json::from_slice(&bytes).unwrap_or_default()
}

impl Rates {
    pub fn fetch() -> Self {
        let fiat = get(
            "cdn.jsdelivr.net",
            "/npm/@fawazahmed0/currency-api@latest/v1/currencies/usd.json",
        );
        let ids = COINS
            .iter()
            .map(|&(id, _)| id)
            .collect::<Vec<_>>()
            .join(",");
        let crypto = get(
            "api.coingecko.com",
            &format!("/api/v3/simple/price?ids={ids}&vs_currencies=usd"),
        );
        Self::parse(&fiat, &crypto)
    }

    fn parse(fiat: &Value, crypto: &Value) -> Self {
        let mut prices = HashMap::new();
        if let Some(table) = fiat["usd"].as_object() {
            for (code, v) in table {
                if let Some(per) = v.as_f64()
                    && per > 0.
                    && per.recip().is_finite()
                {
                    prices.insert(code.to_ascii_uppercase(), per.recip());
                }
            }
        }
        for &(name, code) in COINS {
            if let Some(usd) = crypto[name]["usd"].as_f64()
                && usd > 0.
                && usd.is_finite()
            {
                prices.insert(code.to_owned(), usd);
            }
        }
        prices.insert("USD".into(), 1.);
        Self {
            prices,
            fetched: Some(Instant::now()),
        }
    }

    pub fn calculate(&self, input: &str, currency: &str) -> Results {
        let fresh = self
            .fetched
            .is_some_and(|t| t.elapsed() < Duration::from_secs(300));
        let missing = std::cell::Cell::new(false);
        let mut lines = vec![];
        let mut offset = 0;
        for line in input.split('\n') {
            let start = offset;
            offset += line.len() + 1;
            let expr = line.trim_end();
            if !expr.ends_with('=') || expr.len() > 320 || lines.len() == 32 {
                continue;
            }
            if let Some(value) = komaru_core::completion_ex(expr, currency, false, |from, to| {
                if fresh && let (Some(a), Some(b)) = (self.prices.get(from), self.prices.get(to)) {
                    return a / b;
                }
                missing.set(true);
                0.
            }) {
                lines.push((start + expr.len(), start + line.len(), value));
            }
        }
        Results {
            lines,
            missing: missing.get(),
        }
    }
}

#[derive(Default)]
pub struct Results {
    lines: Vec<(usize, usize, String)>,
    pub missing: bool,
}

impl Results {
    pub fn label(&self, english: bool) -> Option<String> {
        let (_, _, first) = self.lines.first()?;
        Some(if self.lines.len() == 1 {
            format!("= {first}")
        } else if english {
            format!("Insert results ({})", self.lines.len())
        } else {
            format!("Вставить результаты ({})", self.lines.len())
        })
    }

    pub fn insert(&self, text: &mut String, caret: &mut usize, automatic: bool) -> bool {
        let mut updated = text.clone();
        let mut cursor = *caret;
        for &(start, end, ref result) in self.lines.iter().rev() {
            if automatic && start == end && end == text.len() {
                continue;
            }
            if !text.is_char_boundary(start)
                || !text.is_char_boundary(end)
                || !text[..start].ends_with('=')
                || !text[start..end].trim().is_empty()
            {
                return false;
            }
            let value = format!(" {result}");
            updated.replace_range(start..end, &value);
            if cursor >= start {
                cursor = cursor.max(end) - (end - start) + value.len();
            }
        }
        if updated == *text || updated.chars().count() > 4096 {
            return false;
        }
        *text = updated;
        *caret = cursor;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inline_math_works_offline_and_never_touches_free_text() {
        let mut text = "привет\n2+3*4= \nвыражение=слово\n7-2=".to_string();
        let mut caret = text.len();
        let r = Rates::default().calculate(&text, "RUB");
        assert!(!r.missing);
        assert!(r.insert(&mut text, &mut caret, true));
        assert_eq!(text, "привет\n2+3*4= 14\nвыражение=слово\n7-2=");
        assert_eq!(caret, text.len());
        assert!(
            Rates::default()
                .calculate(&text, "RUB")
                .insert(&mut text, &mut caret, false)
        );
        assert!(text.ends_with("7-2= 5"));
    }

    #[test]
    fn two_conversions_preserve_caret_and_reject_missing_or_stale_prices() {
        let mut text = "3.32 ton =\n3.32 gram = ".to_string();
        let mut caret = text.find('\n').unwrap();
        assert!(Rates::default().calculate(&text, "RUB").missing);
        let mut rates = Rates::parse(
            &json!({"usd":{"rub":100,"ton":0.1}}),
            &json!({"the-open-network":{"usd":2}}),
        );
        let r = rates.calculate(&text, "RUB");
        assert_eq!(r.lines.len(), 2);
        assert_eq!(r.label(true).as_deref(), Some("Insert results (2)"));
        assert_eq!(r.label(false).as_deref(), Some("Вставить результаты (2)"));
        assert!(r.insert(&mut text, &mut caret, true));
        assert_eq!(text.matches("664").count(), 2);
        assert_eq!(caret, text.find('\n').unwrap());
        rates.fetched = Some(Instant::now() - Duration::from_secs(301));
        assert!(rates.calculate("1 ton =", "RUB").missing);
    }
}

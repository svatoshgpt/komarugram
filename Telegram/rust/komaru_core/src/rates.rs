//! Inline calculator, currency/crypto/Stars converter, unit converter, and base converter.
//! Ported from KomaruGram/exteraGram into Rust (`komaru_core`).

use std::collections::HashMap;
use std::f64::consts::{E, PI};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum UnitKind {
    Currency,
    Length,
    Mass,
    Volume,
    Temperature,
    Speed,
    Area,
    Data,
    Duration,
}

#[derive(Clone, Debug)]
struct MathUnit {
    code: String,
    label_en: String,
    label_ru: String,
    kind: UnitKind,
    factor: f64,
    offset: f64,
}

impl MathUnit {
    fn label(&self, russian: bool) -> &str {
        if russian && !self.label_ru.is_empty() {
            &self.label_ru
        } else if !self.label_en.is_empty() {
            &self.label_en
        } else {
            &self.code
        }
    }

    fn to_base(&self, value: f64) -> f64 {
        match self.kind {
            UnitKind::Temperature => match self.code.as_str() {
                "C" => value,
                "F" => (value - 32.0) * 5.0 / 9.0,
                "K" => value - 273.15,
                _ => value,
            },
            _ => value * self.factor + self.offset,
        }
    }

    fn from_base(&self, base: f64) -> f64 {
        match self.kind {
            UnitKind::Temperature => match self.code.as_str() {
                "C" => base,
                "F" => base * 9.0 / 5.0 + 32.0,
                "K" => base + 273.15,
                _ => base,
            },
            _ => (base - self.offset) / self.factor,
        }
    }
}

#[derive(Clone, Debug)]
struct Value {
    num: f64,
    unit: Option<MathUnit>,
    is_percent: bool,
}

struct CurrencyRegistry {
    aliases: HashMap<&'static str, &'static str>,
    symbols: HashMap<char, &'static str>,
    labels: HashMap<&'static str, &'static str>,
}

impl CurrencyRegistry {
    fn global() -> &'static Self {
        static INSTANCE: OnceLock<CurrencyRegistry> = OnceLock::new();
        INSTANCE.get_or_init(Self::build)
    }

    fn build() -> Self {
        let mut aliases = HashMap::new();
        let mut symbols = HashMap::new();
        let mut labels = HashMap::new();

        let mut add = |code: &'static str,
                       label: &'static str,
                       syms: &[char],
                       names: &[&'static str]| {
            labels.insert(code, label);
            for &ch in syms {
                symbols.insert(ch, code);
            }
            for &name in names {
                aliases.insert(name, code);
            }
        };

        // Major fiats
        add("USD", "$", &['$'], &["usd", "usdt_fiat", "dollar", "dollars", "buck", "bucks", "доллар", "доллара", "долларов", "долл", "бакс", "бакса", "баксов", "уе", "$"]);
        add("EUR", "€", &['€'], &["eur", "euro", "euros", "евро", "€"]);
        add("RUB", "₽", &['₽'], &["rub", "rur", "ruble", "rubles", "руб", "рубль", "рубля", "рублей", "р", "₽"]);
        add("UAH", "₴", &['₴'], &["uah", "hryvnia", "грн", "гривна", "гривны", "гривен", "₴"]);
        add("KZT", "₸", &['₸'], &["kzt", "tenge", "тенге", "тг", "₸"]);
        add("BYN", "BYN", &[], &["byn", "byr", "бел", "белруб", "бун"]);
        add("GBP", "£", &['£'], &["gbp", "pound", "pounds", "фунт", "фунта", "фунтов", "£"]);
        add("TRY", "₺", &['₺'], &["try", "lira", "лира", "лиры", "лир", "₺"]);
        add("CNY", "¥", &['¥'], &["cny", "rmb", "yuan", "юань", "юаня", "юаней", "¥"]);
        add("JPY", "¥", &[], &["jpy", "yen", "иена", "иены", "иен", "йена", "йен"]);
        add("KRW", "₩", &['₩'], &["krw", "won", "вона", "вон", "₩"]);
        add("INR", "₹", &['₹'], &["inr", "rupee", "рупия", "рупий", "₹"]);
        add("PLN", "zł", &[], &["pln", "zloty", "злотый", "злотых", "зл"]);
        add("CHF", "CHF", &[], &["chf", "franc", "франк", "франков"]);
        add("CAD", "CA$", &[], &["cad", "кад"]);
        add("AUD", "A$", &[], &["aud", "ауд"]);
        add("NZD", "NZ$", &[], &["nzd"]);
        add("BRL", "R$", &[], &["brl", "реал", "реалов"]);
        add("AED", "AED", &[], &["aed", "дирхам", "дирхамов"]);
        add("UZS", "UZS", &[], &["uzs", "сум", "сумов"]);
        add("GEL", "₾", &['₾'], &["gel", "лари", "₾"]);
        add("AMD", "֏", &['֏'], &["amd", "драм", "драмов", "֏"]);
        add("AZN", "₼", &['₼'], &["azn", "манат", "манатов", "₼"]);
        add("MDL", "MDL", &[], &["mdl", "лей", "леев"]);
        add("KGS", "KGS", &[], &["kgs", "сом", "сомов"]);
        add("TJS", "TJS", &[], &["tjs", "сомони"]);
        add("CZK", "Kč", &[], &["czk", "крона", "крон"]);
        add("SEK", "kr", &[], &["sek"]);
        add("NOK", "kr", &[], &["nok"]);
        add("DKK", "kr", &[], &["dkk"]);
        add("HUF", "Ft", &[], &["huf", "форинт"]);
        add("RON", "RON", &[], &["ron"]);
        add("BGN", "BGN", &[], &["bgn", "лев"]);
        add("RSD", "RSD", &[], &["rsd", "динар"]);
        add("ILS", "₪", &['₪'], &["ils", "шекель", "шекелей", "₪"]);
        add("THB", "฿", &['฿'], &["thb", "бат", "батов", "฿"]);
        add("VND", "₫", &['₫'], &["vnd", "донг", "₫"]);
        add("IDR", "Rp", &[], &["idr"]);
        add("MYR", "RM", &[], &["myr"]);
        add("SGD", "S$", &[], &["sgd"]);
        add("HKD", "HK$", &[], &["hkd"]);
        add("TWD", "NT$", &[], &["twd"]);
        add("MXN", "MX$", &[], &["mxn", "песо"]);
        add("ARS", "ARS", &[], &["ars"]);
        add("CLP", "CLP", &[], &["clp"]);
        add("COP", "COP", &[], &["cop"]);
        add("PEN", "PEN", &[], &["pen"]);
        add("ZAR", "ZAR", &[], &["zar"]);
        add("EGP", "EGP", &[], &["egp"]);
        add("SAR", "SAR", &[], &["sar"]);
        add("QAR", "QAR", &[], &["qar"]);
        add("KWD", "KWD", &[], &["kwd"]);
        add("BHD", "BHD", &[], &["bhd"]);
        add("OMR", "OMR", &[], &["omr"]);
        add("NGN", "₦", &['₦'], &["ngn", "₦"]);
        add("PKR", "PKR", &[], &["pkr"]);
        add("BDT", "BDT", &[], &["bdt"]);
        add("PHP", "₱", &['₱'], &["php", "₱"]);

        // Telegram Stars
        add("XTR", "⭐", &['⭐'], &["xtr", "star", "stars", "звезда", "звезды", "звёзды", "звезд", "звёзд", "старс", "старсов", "⭐"]);

        // Crypto
        add("BTC", "BTC", &['₿'], &["btc", "bitcoin", "бтц", "бтк", "биток", "битка", "битков", "биткоин", "биткоина", "биткоинов", "₿"]);
        add("ETH", "ETH", &['Ξ'], &["eth", "ether", "ethereum", "эфир", "эфира", "эфиров", "этх", "Ξ"]);
        add("TON", "TON", &[], &["ton", "toncoin", "gram", "grams", "тон", "тона", "тонов", "грам", "грамм", "грама", "грамов", "граммов"]);
        add("USDT", "USDT", &[], &["usdt", "tether", "юсдт", "тезер", "тезера"]);
        add("USDC", "USDC", &[], &["usdc", "юсдц"]);
        add("SOL", "SOL", &[], &["sol", "solana", "сол", "солана", "соланы"]);
        add("BNB", "BNB", &[], &["bnb", "бнб"]);
        add("XRP", "XRP", &[], &["xrp", "ripple", "рипл"]);
        add("DOGE", "DOGE", &[], &["doge", "dogecoin", "дог", "доги", "доге"]);
        add("LTC", "LTC", &[], &["ltc", "litecoin", "лтц", "лайт", "лайтов", "лайткоин"]);
        add("TRX", "TRX", &[], &["trx", "tron", "трон"]);
        add("NOT", "NOT", &[], &["not", "notcoin", "нот", "ноткоин"]);
        add("HMSTR", "HMSTR", &[], &["hmstr", "hamster", "хомяк"]);
        add("DOGS", "DOGS", &[], &["dogs", "догс"]);
        add("MAJOR", "MAJOR", &[], &["major", "мажор"]);
        add("CATI", "CATI", &[], &["cati", "catizen"]);
        add("PEPE", "PEPE", &[], &["pepe", "пепе"]);
        add("SHIB", "SHIB", &[], &["shib", "shiba", "шиба"]);
        add("ADA", "ADA", &[], &["ada", "cardano", "кардано"]);
        add("AVAX", "AVAX", &[], &["avax", "avalanche"]);
        add("DOT", "DOT", &[], &["dot", "polkadot"]);
        add("POL", "POL", &[], &["pol", "matic", "polygon", "матик"]);
        add("LINK", "LINK", &[], &["link", "chainlink", "линк"]);
        add("UNI", "UNI", &[], &["uni", "uniswap"]);
        add("ARB", "ARB", &[], &["arb", "arbitrum"]);
        add("OP", "OP", &[], &["op", "optimism"]);
        add("SUI", "SUI", &[], &["sui", "суи"]);
        add("APT", "APT", &[], &["apt", "aptos"]);
        add("NEAR", "NEAR", &[], &["near"]);
        add("ATOM", "ATOM", &[], &["atom", "cosmos"]);
        add("XMR", "XMR", &[], &["xmr", "monero", "монеро"]);
        add("ZEC", "ZEC", &[], &["zec", "zcash"]);
        add("DASH", "DASH", &[], &["dash", "даш"]);
        add("BCH", "BCH", &[], &["bch"]);
        add("ETC", "ETC", &[], &["etc"]);
        add("FIL", "FIL", &[], &["fil", "filecoin"]);
        add("ICP", "ICP", &[], &["icp"]);

        Self { aliases, symbols, labels }
    }

    fn label_for(&self, code: &str) -> String {
        self.labels
            .get(code)
            .map(|s| (*s).to_string())
            .unwrap_or_else(|| code.to_string())
    }

    fn from_symbol(&self, ch: char) -> Option<MathUnit> {
        let code = *self.symbols.get(&ch)?;
        let lbl = self.label_for(code);
        Some(MathUnit {
            code: code.to_string(),
            label_en: lbl.clone(),
            label_ru: lbl,
            kind: UnitKind::Currency,
            factor: 1.0,
            offset: 0.0,
        })
    }

    fn from_word(&self, word: &str) -> Option<MathUnit> {
        let lower = word.to_lowercase();
        let code = *self.aliases.get(lower.as_str())?;
        let lbl = self.label_for(code);
        Some(MathUnit {
            code: code.to_string(),
            label_en: lbl.clone(),
            label_ru: lbl,
            kind: UnitKind::Currency,
            factor: 1.0,
            offset: 0.0,
        })
    }
}

struct MeasureRegistry {
    units: HashMap<&'static str, MathUnit>,
}

impl MeasureRegistry {
    fn global() -> &'static Self {
        static INSTANCE: OnceLock<MeasureRegistry> = OnceLock::new();
        INSTANCE.get_or_init(Self::build)
    }

    fn build() -> Self {
        let mut units = HashMap::new();
        let mut add = |code: &'static str,
                       en: &'static str,
                       ru: &'static str,
                       kind: UnitKind,
                       factor: f64,
                       names: &[&'static str]| {
            let u = MathUnit {
                code: code.to_string(),
                label_en: en.to_string(),
                label_ru: ru.to_string(),
                kind,
                factor,
                offset: 0.0,
            };
            for &name in names {
                units.insert(name, u.clone());
            }
        };

        // Length (base: meter)
        add("mm", "mm", "мм", UnitKind::Length, 0.001, &["mm", "мм"]);
        add("cm", "cm", "см", UnitKind::Length, 0.01, &["cm", "см"]);
        add("m", "m", "м", UnitKind::Length, 1.0, &["m", "meter", "meters", "метр", "метра", "метров"]);
        add("km", "km", "км", UnitKind::Length, 1000.0, &["km", "км", "километр", "километров"]);
        add("in", "in", "дюйм", UnitKind::Length, 0.0254, &["inch", "inches", "дюйм", "дюйма", "дюймов"]);
        add("ft", "ft", "фут", UnitKind::Length, 0.3048, &["ft", "foot", "feet", "фут", "фута", "футов"]);
        add("yd", "yd", "ярд", UnitKind::Length, 0.9144, &["yd", "yard", "yards", "ярд", "ярдов"]);
        add("mi", "mi", "миль", UnitKind::Length, 1609.344, &["mi", "mile", "miles", "миля", "мили", "миль", "милях"]);

        // Mass (base: kilogram)
        add("mg", "mg", "мг", UnitKind::Mass, 1e-6, &["mg", "мг"]);
        add("g", "g", "г", UnitKind::Mass, 0.001, &["g", "г", "гр"]);
        add("kg", "kg", "кг", UnitKind::Mass, 1.0, &["kg", "кг", "килограмм", "килограммов"]);
        add("t", "t", "т", UnitKind::Mass, 1000.0, &["tonne", "tonnes", "тонна", "тонны", "тонн"]);
        add("oz", "oz", "унц", UnitKind::Mass, 0.028349523125, &["oz", "ounce", "ounces", "унция", "унций"]);
        add("lb", "lb", "фунт", UnitKind::Mass, 0.45359237, &["lb", "lbs", "фунтов"]);

        // Volume (base: liter)
        add("ml", "ml", "мл", UnitKind::Volume, 0.001, &["ml", "мл"]);
        add("l", "L", "л", UnitKind::Volume, 1.0, &["l", "liter", "liters", "litre", "литр", "литра", "литров", "л"]);
        add("gal", "gal", "гал", UnitKind::Volume, 3.785411784, &["gal", "gallon", "gallons", "галлон", "галлонов"]);
        add("pt", "pt", "пинт", UnitKind::Volume, 0.473176473, &["pt", "pint", "pints", "пинта", "пинт"]);
        add("fl oz", "fl oz", "ж. унц.", UnitKind::Volume, 0.0295735295625, &["fl oz", "floz"]);

        // Temperature
        add("C", "°C", "°C", UnitKind::Temperature, 1.0, &["c", "°c", "celsius", "цельсий", "цельсия"]);
        add("F", "°F", "°F", UnitKind::Temperature, 1.0, &["f", "°f", "fahrenheit", "фаренгейт", "фаренгейта"]);
        add("K", "K", "K", UnitKind::Temperature, 1.0, &["kelvin", "кельвин", "кельвина"]);

        // Speed (base: m/s)
        add("m/s", "m/s", "м/с", UnitKind::Speed, 1.0, &["m/s", "м/с"]);
        add("km/h", "km/h", "км/ч", UnitKind::Speed, 1.0 / 3.6, &["km/h", "kmh", "kph", "км/ч"]);
        add("mph", "mph", "миль/ч", UnitKind::Speed, 0.44704, &["mph", "mi/h", "миль/ч"]);
        add("kn", "kn", "узл", UnitKind::Speed, 0.514444444, &["kn", "knot", "knots", "узел", "узлов"]);

        // Area (base: m^2)
        add("m2", "m²", "м²", UnitKind::Area, 1.0, &["m2", "m²", "м2", "м²"]);
        add("km2", "km²", "км²", UnitKind::Area, 1e6, &["km2", "km²", "км2", "км²"]);
        add("ha", "ha", "га", UnitKind::Area, 1e4, &["ha", "га", "гектар", "гектаров"]);
        add("acre", "ac", "акр", UnitKind::Area, 4046.8564224, &["ac", "acre", "acres", "акр", "акров"]);
        add("ft2", "ft²", "фут²", UnitKind::Area, 0.09290304, &["ft2", "ft²", "sqft"]);

        // Data (base: byte, binary 1024)
        add("B", "B", "Б", UnitKind::Data, 1.0, &["b", "byte", "bytes", "байт", "байтов"]);
        add("KB", "KB", "КБ", UnitKind::Data, 1024.0, &["kb", "kib", "кб", "килобайт"]);
        add("MB", "MB", "МБ", UnitKind::Data, 1024.0 * 1024.0, &["mb", "mib", "мб", "мегабайт"]);
        add("GB", "GB", "ГБ", UnitKind::Data, 1024.0 * 1024.0 * 1024.0, &["gb", "gib", "гб", "гигабайт"]);
        add("TB", "TB", "ТБ", UnitKind::Data, 1024.0 * 1024.0 * 1024.0 * 1024.0, &["tb", "tib", "тб", "терабайт"]);

        // Duration (base: second)
        add("ms", "ms", "мс", UnitKind::Duration, 0.001, &["ms", "мс"]);
        add("s", "s", "с", UnitKind::Duration, 1.0, &["s", "sec", "secs", "second", "seconds", "с", "сек", "секунд", "секунды"]);
        add("min", "min", "мин", UnitKind::Duration, 60.0, &["min", "mins", "minute", "minutes", "мин", "минут", "минуты"]);
        add("h", "h", "ч", UnitKind::Duration, 3600.0, &["h", "hr", "hrs", "hour", "hours", "ч", "час", "часа", "часов"]);
        add("d", "d", "д", UnitKind::Duration, 86400.0, &["d", "day", "days", "д", "день", "дня", "дней"]);
        add("wk", "wk", "нед", UnitKind::Duration, 604800.0, &["wk", "week", "weeks", "нед", "неделя", "недель"]);

        Self { units }
    }

    fn lookup(&self, word: &str) -> Option<MathUnit> {
        let lower = word.to_lowercase();
        self.units.get(lower.as_str()).cloned()
    }

    fn implicit_target(&self, unit: &MathUnit, imperial: bool) -> Option<MathUnit> {
        let code = match (unit.kind, unit.code.as_str(), imperial) {
            (UnitKind::Length, "mi", _) => "km",
            (UnitKind::Length, "ft" | "yd", _) => "m",
            (UnitKind::Length, "in", _) => "cm",
            (UnitKind::Length, "km", true) => "mi",
            (UnitKind::Length, "m", true) => "ft",
            (UnitKind::Length, "cm", true) => "in",
            (UnitKind::Mass, "lb", _) => "kg",
            (UnitKind::Mass, "oz", _) => "g",
            (UnitKind::Mass, "kg", true) => "lb",
            (UnitKind::Temperature, "F", _) => "C",
            (UnitKind::Temperature, "C", true) => "F",
            (UnitKind::Temperature, "K", _) => "C",
            (UnitKind::Speed, "mph", _) => "km/h",
            (UnitKind::Speed, "km/h", true) => "mph",
            (UnitKind::Volume, "gal", _) => "l",
            _ => return None,
        };
        self.lookup(code)
    }

    fn format_duration(total_sec: f64, decimal_sep: char, russian: bool) -> String {
        if !total_sec.is_finite() || total_sec < 0.0 {
            return String::new();
        }
        if total_sec < 60.0 {
            let f = format_number(total_sec, decimal_sep, 2, true);
            return format!("{f}\u{00A0}{}", if russian { "с" } else { "s" });
        }
        let rounded = total_sec.round() as u64;
        let days = rounded / 86400;
        let hours = (rounded % 86400) / 3600;
        let mins = (rounded % 3600) / 60;
        let secs = rounded % 60;
        let mut parts = Vec::new();
        if days > 0 {
            parts.push(format!("{days}{}", if russian { "д" } else { "d" }));
        }
        if hours > 0 {
            parts.push(format!("{hours}{}", if russian { "ч" } else { "h" }));
        }
        if mins > 0 {
            parts.push(format!("{mins}{}", if russian { "м" } else { "m" }));
        }
        if secs > 0 || parts.is_empty() {
            parts.push(format!("{secs}{}", if russian { "с" } else { "s" }));
        }
        parts.join(" ")
    }
}

fn lookup_any_unit(word: &str, prefer_kind: Option<UnitKind>) -> Option<MathUnit> {
    if prefer_kind == Some(UnitKind::Currency) {
        if let Some(c) = CurrencyRegistry::global().from_word(word) {
            return Some(c);
        }
    }
    if let Some(kind) = prefer_kind {
        if kind != UnitKind::Currency {
            if let Some(m) = MeasureRegistry::global().lookup(word) {
                if m.kind == kind {
                    return Some(m);
                }
            }
        }
    }
    CurrencyRegistry::global()
        .from_word(word)
        .or_else(|| MeasureRegistry::global().lookup(word))
}

fn lookup_multiplier(word: &str) -> Option<f64> {
    match word.to_lowercase().as_str() {
        "k" | "к" | "тыс" => Some(1e3),
        "kk" | "кк" | "m" | "м" | "млн" => Some(1e6),
        "b" | "bn" | "kkk" | "ккк" | "млрд" => Some(1e9),
        _ => None,
    }
}

fn is_conversion_word(word: &str) -> bool {
    matches!(word.to_lowercase().as_str(), "в" | "во" | "in" | "to" | "into" | "as")
}

fn is_percent_of_word(word: &str) -> bool {
    matches!(word.to_lowercase().as_str(), "от" | "of")
}

fn has_cyrillic(s: &str) -> bool {
    s.chars().any(|ch| {
        let u = ch as u32;
        (0x0400..=0x04FF).contains(&u) || u == 0x20BD
    })
}

fn currency_decimals(code: &str, abs_val: f64) -> usize {
    let is_crypto = matches!(
        code,
        "BTC" | "ETH" | "TON" | "SOL" | "BNB" | "LTC" | "BCH" | "XMR" | "ZEC" | "AVAX" | "DOT"
    );
    if is_crypto {
        if abs_val >= 100.0 {
            2
        } else if abs_val >= 1.0 {
            4
        } else {
            6
        }
    } else if abs_val >= 1000.0 {
        0
    } else if abs_val >= 1.0 {
        2
    } else if abs_val >= 0.01 {
        4
    } else {
        6
    }
}

fn format_number(value: f64, decimal_sep: char, decimals: usize, trim_zeros: bool) -> String {
    if !value.is_finite() || value.abs() >= 1e15 {
        return String::new();
    }
    let mut s = format!("{value:.decimals$}");
    if trim_zeros && s.contains('.') {
        let trimmed = s.trim_end_matches('0').trim_end_matches('.').len();
        s.truncate(trimmed);
    }
    let (neg, body) = match s.strip_prefix('-') {
        Some(rest) if rest.bytes().any(|b| b.is_ascii_digit() && b != b'0') => (true, rest),
        Some(rest) => (false, rest),
        None => (false, s.as_str()),
    };
    let (whole, frac) = match body.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (body, None),
    };
    let mut out = String::with_capacity(s.len() + 8);
    if neg {
        out.push('\u{2212}');
    }
    let len = whole.len();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push(decimal_sep);
        out.push_str(f);
    }
    out
}

fn factorial(n: f64) -> f64 {
    if !n.is_finite() || n < 0.0 || n > 170.0 || (n - n.round()).abs() > 1e-9 {
        return f64::NAN;
    }
    let k = n.round() as u64;
    let mut acc = 1.0_f64;
    for i in 2..=k {
        acc *= i as f64;
    }
    acc
}

fn convert_value(
    amount: f64,
    from: &MathUnit,
    to: &MathUnit,
    rate: &impl Fn(&str, &str) -> f64,
) -> Option<f64> {
    if from.kind != to.kind {
        return None;
    }
    if from.code == to.code {
        return Some(amount);
    }
    if from.kind == UnitKind::Currency {
        let r = rate(&from.code, &to.code);
        if !r.is_finite() || r <= 0.0 {
            return None;
        }
        return Some(amount * r);
    }
    let base = from.to_base(amount);
    Some(to.from_base(base))
}

struct ExprParser<'a, F: Fn(&str, &str) -> f64> {
    chars: Vec<char>,
    pos: usize,
    operators: usize,
    has_base_literal: bool,
    explicit_target: Option<MathUnit>,
    rate: &'a F,
}

impl<'a, F: Fn(&str, &str) -> f64> ExprParser<'a, F> {
    fn new(input: &str, rate: &'a F) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            operators: 0,
            has_base_literal: false,
            explicit_target: None,
            rate,
        }
    }

    fn skip_spaces(&mut self) {
        while self.pos < self.chars.len()
            && (self.chars[self.pos].is_whitespace() || self.chars[self.pos] == '\u{00A0}')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_spaces();
        self.chars.get(self.pos).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn read_word(&mut self) -> String {
        self.skip_spaces();
        let start = self.pos;
        while self.pos < self.chars.len() {
            let c = self.chars[self.pos];
            if c.is_alphabetic() || c == '°' || c == '²' || c == '_' {
                self.pos += 1;
            } else if c.is_ascii_digit() && self.pos > start {
                // Allow m2, km2, ft2, log10, log2
                self.pos += 1;
            } else {
                break;
            }
        }
        self.chars[start..self.pos].iter().collect()
    }

    fn read_unit_or_symbol(&mut self, prefer_kind: Option<UnitKind>) -> Option<MathUnit> {
        self.skip_spaces();
        let saved = self.pos;
        if self.pos >= self.chars.len() {
            return None;
        }
        if let Some(cur) = CurrencyRegistry::global().from_symbol(self.chars[self.pos]) {
            self.pos += 1;
            return Some(cur);
        }
        let w1 = self.read_word();
        if w1.is_empty() {
            self.pos = saved;
            return None;
        }
        // Compound units: km/h, m/s, mi/h, fl oz
        if self.pos < self.chars.len() && self.chars[self.pos] == '/' {
            let after_slash = self.pos + 1;
            self.pos = after_slash;
            let w2 = self.read_word();
            if !w2.is_empty() {
                let comp = format!("{w1}/{w2}");
                if let Some(u) = MeasureRegistry::global().lookup(&comp) {
                    return Some(u);
                }
            }
            self.pos = after_slash - 1;
        } else if w1.eq_ignore_ascii_case("fl") {
            let after_w1 = self.pos;
            let w2 = self.read_word();
            if w2.eq_ignore_ascii_case("oz") {
                if let Some(u) = MeasureRegistry::global().lookup("fl oz") {
                    return Some(u);
                }
            }
            self.pos = after_w1;
        }
        if let Some(u) = lookup_any_unit(&w1, prefer_kind) {
            return Some(u);
        }
        self.pos = saved;
        None
    }

    fn parse(&mut self) -> Option<Value> {
        let val = self.parse_add_sub(0)?;
        self.skip_spaces();
        if self.pos < self.chars.len() {
            let saved = self.pos;
            let w = self.read_word();
            if is_conversion_word(&w) {
                self.skip_spaces();
                let pref = val.unit.as_ref().map(|u| u.kind);
                if let Some(target) = self.read_unit_or_symbol(pref) {
                    self.explicit_target = Some(target);
                    self.operators += 1;
                } else {
                    self.pos = saved;
                }
            } else {
                self.pos = saved;
            }
        }
        self.skip_spaces();
        if self.pos != self.chars.len() {
            return None;
        }
        Some(val)
    }

    fn parse_add_sub(&mut self, depth: usize) -> Option<Value> {
        let mut left = self.parse_mul_div(depth)?;
        loop {
            let ch = match self.peek() {
                Some(c) => c,
                None => return Some(left),
            };
            let is_add = ch == '+';
            let is_sub = ch == '-' || ch == '\u{2212}';
            if !is_add && !is_sub {
                return Some(left);
            }
            self.pos += 1;
            let right = self.parse_mul_div(depth)?;
            self.operators += 1;
            if right.is_percent && right.unit.is_none() {
                left.num = if is_add {
                    left.num + left.num * right.num
                } else {
                    left.num - left.num * right.num
                };
                left.is_percent = false;
            } else if let (Some(lu), Some(ru)) = (&left.unit, &right.unit) {
                let conv = convert_value(right.num, ru, lu, self.rate)?;
                left.num = if is_add { left.num + conv } else { left.num - conv };
            } else if left.unit.is_none() && right.unit.is_none() {
                left.num = if is_add {
                    left.num + right.num
                } else {
                    left.num - right.num
                };
            } else {
                return None;
            }
        }
    }

    fn parse_mul_div(&mut self, depth: usize) -> Option<Value> {
        let mut left = self.parse_power(depth)?;
        loop {
            if left.is_percent && left.unit.is_none() {
                let saved = self.pos;
                let w = self.read_word();
                if is_percent_of_word(&w) {
                    let right = self.parse_power(depth)?;
                    self.operators += 1;
                    left = Value {
                        num: left.num * right.num,
                        unit: right.unit,
                        is_percent: false,
                    };
                    continue;
                }
                self.pos = saved;
            }

            let ch = match self.peek() {
                Some(c) => c,
                None => return Some(left),
            };
            let is_mul = ch == '*' || ch == '\u{00D7}' || ch == '\u{00B7}';
            let is_div = ch == '/' || ch == '\u{00F7}';
            if !is_mul && !is_div {
                if ch == '(' || ch == '\u{221A}' || ch == '\u{03C0}' {
                    let right = self.parse_power(depth)?;
                    self.operators += 1;
                    if left.unit.is_some() && right.unit.is_some() {
                        return None;
                    }
                    left.num *= right.num;
                    if left.unit.is_none() {
                        left.unit = right.unit;
                    }
                    left.is_percent = false;
                    continue;
                }
                return Some(left);
            }
            self.pos += 1;
            let right = self.parse_power(depth)?;
            self.operators += 1;
            if is_mul {
                if left.unit.is_some() && right.unit.is_some() {
                    return None;
                }
                left.num *= right.num;
                if left.unit.is_none() {
                    left.unit = right.unit;
                }
            } else {
                if right.num == 0.0 {
                    return None;
                }
                if let (Some(lu), Some(ru)) = (&left.unit, &right.unit) {
                    let conv = convert_value(right.num, ru, lu, self.rate)?;
                    if conv == 0.0 {
                        return None;
                    }
                    left.num /= conv;
                    left.unit = None;
                } else if right.unit.is_none() {
                    left.num /= right.num;
                } else {
                    return None;
                }
            }
            left.is_percent = false;
        }
    }

    fn parse_power(&mut self, depth: usize) -> Option<Value> {
        let ch = self.peek()?;
        if ch == '-' || ch == '\u{2212}' {
            self.pos += 1;
            let mut v = self.parse_power(depth)?;
            v.num = -v.num;
            return Some(v);
        }
        if ch == '+' {
            self.pos += 1;
            return self.parse_power(depth);
        }
        if ch == '\u{221A}' {
            self.pos += 1;
            let mut v = self.parse_power(depth)?;
            if v.unit.is_some() || v.num < 0.0 {
                return None;
            }
            self.operators += 1;
            v.num = v.num.sqrt();
            return Some(v);
        }

        let mut base = self.parse_postfix(depth)?;
        if self.eat('^') {
            let exp = self.parse_power(depth)?;
            if base.unit.is_some() || exp.unit.is_some() {
                return None;
            }
            self.operators += 1;
            base.num = base.num.powf(exp.num);
            base.is_percent = false;
        }
        Some(base)
    }

    fn parse_postfix(&mut self, depth: usize) -> Option<Value> {
        let mut v = self.parse_primary(depth)?;
        loop {
            self.skip_spaces();
            if self.pos >= self.chars.len() {
                break;
            }
            let ch = self.chars[self.pos];
            if ch == '%' {
                self.pos += 1;
                self.operators += 1;
                v.num /= 100.0;
                v.is_percent = true;
                continue;
            }
            if ch == '!' {
                self.pos += 1;
                self.operators += 1;
                if v.unit.is_some() {
                    return None;
                }
                v.num = factorial(v.num);
                v.is_percent = false;
                continue;
            }
            // Shorthand multipliers like 300к, 1.5m, 2k
            {
                let saved = self.pos;
                let w = self.read_word();
                if !w.is_empty() {
                    if let Some(mult) = lookup_multiplier(&w) {
                        // Don't treat "m" / "b" as multiplier if a conversion word follows?
                        // Actually "300к" or "5k" or "2кк": only consume if not followed by unit of same kind,
                        // and for "m"/"м"/"b" prefer unit if it's followed by conversion word.
                        let next_saved = self.pos;
                        let next_w = self.read_word();
                        let followed_by_conv = is_conversion_word(&next_w);
                        self.pos = next_saved;
                        let ambiguous_unit = matches!(w.to_lowercase().as_str(), "m" | "м" | "b");
                        if !ambiguous_unit || !followed_by_conv {
                            v.num *= mult;
                            self.operators += 1;
                            continue;
                        }
                    }
                    self.pos = saved;
                }
            }
            if v.unit.is_none() {
                if let Some(u) = self.read_unit_or_symbol(None) {
                    v.unit = Some(u);
                    continue;
                }
            }
            break;
        }
        Some(v)
    }

    fn parse_primary(&mut self, depth: usize) -> Option<Value> {
        if depth > 32 {
            return None;
        }
        self.skip_spaces();
        if self.pos >= self.chars.len() {
            return None;
        }

        // Prefix currency symbol: $100, €50, ₽500
        if let Some(cur) = CurrencyRegistry::global().from_symbol(self.chars[self.pos]) {
            self.pos += 1;
            let mut inner = self.parse_primary(depth + 1)?;
            if inner.unit.is_some() {
                return None;
            }
            let saved = self.pos;
            let w = self.read_word();
            if !w.is_empty() {
                if let Some(mult) = lookup_multiplier(&w) {
                    inner.num *= mult;
                    self.operators += 1;
                } else {
                    self.pos = saved;
                }
            }
            inner.unit = Some(cur);
            return Some(inner);
        }

        if self.eat('(') {
            let v = self.parse_add_sub(depth + 1)?;
            if !self.eat(')') {
                return None;
            }
            return Some(v);
        }

        if self.chars[self.pos] == '\u{03C0}' {
            self.pos += 1;
            return Some(Value { num: PI, unit: None, is_percent: false });
        }

        let c = self.chars[self.pos];
        if c.is_ascii_digit() || c == '.' || c == ',' {
            return self.parse_number();
        }

        let saved = self.pos;
        let name = self.read_word();
        if name.is_empty() {
            return None;
        }
        let lower = name.to_lowercase();
        if self.peek() == Some('(') {
            return self.parse_function(&lower, depth);
        }
        if lower == "pi" {
            return Some(Value { num: PI, unit: None, is_percent: false });
        }
        if lower == "e" {
            return Some(Value { num: E, unit: None, is_percent: false });
        }
        self.pos = saved;
        None
    }

    fn parse_number(&mut self) -> Option<Value> {
        self.skip_spaces();
        if self.pos + 2 < self.chars.len() && self.chars[self.pos] == '0' {
            let p = self.chars[self.pos + 1].to_ascii_lowercase();
            let radix = match p {
                'x' => 16,
                'b' => 2,
                'o' => 8,
                _ => 0,
            };
            if radix != 0 {
                self.pos += 2;
                let start = self.pos;
                while self.pos < self.chars.len() && self.chars[self.pos].is_digit(radix) {
                    self.pos += 1;
                }
                if self.pos == start {
                    return None;
                }
                let s: String = self.chars[start..self.pos].iter().collect();
                let val = i64::from_str_radix(&s, radix).ok()?;
                self.has_base_literal = true;
                return Some(Value { num: val as f64, unit: None, is_percent: false });
            }
        }

        let mut num = String::new();
        let mut has_dot = false;
        while self.pos < self.chars.len() {
            let c = self.chars[self.pos];
            if c.is_ascii_digit() {
                num.push(c);
                self.pos += 1;
            } else if (c == '.' || c == ',') && !has_dot {
                if c == ','
                    && self.pos + 1 < self.chars.len()
                    && !self.chars[self.pos + 1].is_ascii_digit()
                {
                    break;
                }
                has_dot = true;
                num.push('.');
                self.pos += 1;
            } else {
                break;
            }
        }
        if num.is_empty() || num == "." {
            return None;
        }
        let val: f64 = num.parse().ok()?;
        Some(Value { num: val, unit: None, is_percent: false })
    }

    fn parse_function(&mut self, fn_name: &str, depth: usize) -> Option<Value> {
        if !self.eat('(') {
            return None;
        }
        let mut args = Vec::new();
        if self.peek() != Some(')') {
            loop {
                let arg = self.parse_add_sub(depth + 1)?;
                if arg.unit.is_some() {
                    return None;
                }
                args.push(arg.num);
                if self.eat(';') || self.eat(',') {
                    continue;
                }
                break;
            }
        }
        if !self.eat(')') || args.is_empty() {
            return None;
        }
        self.operators += 1;

        let rad = |deg: f64| deg * PI / 180.0;
        let deg = |r: f64| r * 180.0 / PI;
        let x = args[0];
        let res = match fn_name {
            "sin" => rad(x).sin(),
            "cos" => rad(x).cos(),
            "tan" | "tg" => rad(x).tan(),
            "cot" | "ctg" => 1.0 / rad(x).tan(),
            "asin" => deg(x.asin()),
            "acos" => deg(x.acos()),
            "atan" => deg(x.atan()),
            "sinh" => x.sinh(),
            "cosh" => x.cosh(),
            "tanh" => x.tanh(),
            "sqrt" => x.sqrt(),
            "cbrt" => x.cbrt(),
            "abs" => x.abs(),
            "ln" => x.ln(),
            "log" | "log10" => {
                if args.len() == 2 {
                    x.ln() / args[1].ln()
                } else {
                    x.log10()
                }
            }
            "log2" => x.log2(),
            "exp" => x.exp(),
            "floor" => x.floor(),
            "ceil" => x.ceil(),
            "round" => x.round(),
            "fact" => factorial(x),
            "min" => args.into_iter().fold(f64::INFINITY, f64::min),
            "max" => args.into_iter().fold(f64::NEG_INFINITY, f64::max),
            "pow" if args.len() == 2 => x.powf(args[1]),
            "mod" if args.len() == 2 && args[1] != 0.0 => x % args[1],
            _ => return None,
        };
        if !res.is_finite() {
            return None;
        }
        Some(Value { num: res, unit: None, is_percent: false })
    }
}

fn try_base_conversion(expr: &str) -> Option<String> {
    let s = expr.trim();
    let open = s.find('(')?;
    if !s.ends_with(')') {
        return None;
    }
    let fn_name = s[..open].trim().to_lowercase();
    let inner = s[open + 1..s.len() - 1].trim();
    match fn_name.as_str() {
        "hex" | "bin" | "oct" => {
            let val: i64 = inner.parse().ok()?;
            Some(match fn_name.as_str() {
                "hex" => format!("0x{:X}", val),
                "bin" => format!("0b{:b}", val),
                "oct" => format!("0o{:o}", val),
                _ => unreachable!(),
            })
        }
        "dec" => {
            let (raw, radix) = if let Some((a, b)) = inner.split_once(',').or_else(|| inner.split_once(';')) {
                (a.trim(), b.trim().parse::<u32>().ok()?)
            } else if let Some(rest) = inner.strip_prefix("0x").or_else(|| inner.strip_prefix("0X")) {
                (rest, 16)
            } else if let Some(rest) = inner.strip_prefix("0b").or_else(|| inner.strip_prefix("0B")) {
                (rest, 2)
            } else if let Some(rest) = inner.strip_prefix("0o").or_else(|| inner.strip_prefix("0O")) {
                (rest, 8)
            } else {
                (inner, 16)
            };
            if !(2..=36).contains(&radix) {
                return None;
            }
            let val = i64::from_str_radix(raw, radix).ok()?;
            Some(val.to_string())
        }
        _ => None,
    }
}

fn resolve_default_currency(default_currency: &str, russian: bool) -> String {
    let trimmed = default_currency.trim().to_uppercase();
    if !trimmed.is_empty() {
        return trimmed;
    }
    if russian {
        "RUB".to_string()
    } else {
        "USD".to_string()
    }
}

fn try_shorthand_rate(
    expr: &str,
    after_equals: &str,
    default_currency: &str,
    russian: bool,
    compact: bool,
    rate: &impl Fn(&str, &str) -> f64,
) -> Option<String> {
    let mut s = expr.trim();
    let lower = s.to_lowercase();
    if lower.starts_with("курс ") {
        s = s["курс ".len()..].trim();
    } else if lower.starts_with("rate ") {
        s = s["rate ".len()..].trim();
    }
    if s.is_empty() {
        return None;
    }

    let resolve_cur = |token: &str| -> Option<MathUnit> {
        let mut chars = token.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            if let Some(c) = CurrencyRegistry::global().from_symbol(ch) {
                return Some(c);
            }
        }
        CurrencyRegistry::global().from_word(token)
    };

    let parts: Vec<&str> = s.split_whitespace().collect();
    let src = resolve_cur(parts[0])?;
    let mut dst: Option<MathUnit> = None;
    let mut from_after = false;

    if parts.len() == 3 && is_conversion_word(parts[1]) {
        dst = resolve_cur(parts[2]);
        dst.as_ref()?;
    } else if parts.len() == 1 && !after_equals.is_empty() {
        dst = resolve_cur(after_equals.trim());
        dst.as_ref()?;
        from_after = true;
    } else if parts.len() != 1 {
        return None;
    }

    let dst = match dst {
        Some(d) => d,
        None => {
            let mut dst_code = resolve_default_currency(default_currency, russian);
            if dst_code == src.code {
                dst_code = if dst_code == "USD" {
                    "EUR".to_string()
                } else {
                    "USD".to_string()
                };
            }
            let lbl = CurrencyRegistry::global().label_for(&dst_code);
            MathUnit {
                code: dst_code,
                label_en: lbl.clone(),
                label_ru: lbl,
                kind: UnitKind::Currency,
                factor: 1.0,
                offset: 0.0,
            }
        }
    };

    let r = rate(&src.code, &dst.code);
    if !r.is_finite() || r <= 0.0 {
        return None;
    }
    let decs = currency_decimals(&dst.code, r.abs());
    let decimal_sep = if russian { ',' } else { '.' };
    let formatted = format_number(r, decimal_sep, decs, decs > 2);
    if formatted.is_empty() {
        return None;
    }
    let unit_sep = if compact { "" } else { "\u{00A0}" };
    if from_after {
        Some(formatted)
    } else {
        Some(format!("{formatted}{unit_sep}{}", dst.label(russian)))
    }
}

fn evaluate_expression(
    expr: &str,
    after_equals: &str,
    default_currency: &str,
    imperial: bool,
    russian: bool,
    compact: bool,
    rate: &impl Fn(&str, &str) -> f64,
) -> Option<String> {
    let decimal_sep = if russian { ',' } else { '.' };
    let unit_sep = if compact { "" } else { "\u{00A0}" };

    if after_equals.is_empty() {
        if let Some(base_res) = try_base_conversion(expr) {
            return Some(base_res);
        }
    }

    if let Some(rate_res) = try_shorthand_rate(
        expr,
        after_equals,
        default_currency,
        russian,
        compact,
        rate,
    ) {
        return Some(rate_res);
    }

    let mut parser = ExprParser::new(expr, rate);
    let parsed = parser.parse()?;
    if !parsed.num.is_finite() {
        return None;
    }

    let mut trailing_target: Option<MathUnit> = None;
    if !after_equals.is_empty() {
        let trimmed = after_equals.trim();
        let mut chars = trimmed.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            trailing_target = CurrencyRegistry::global().from_symbol(ch);
        }
        if trailing_target.is_none() {
            let pref = parsed.unit.as_ref().map(|u| u.kind);
            trailing_target = lookup_any_unit(trimmed, pref);
        }
        trailing_target.as_ref()?;
    }

    let target = trailing_target.as_ref().or(parser.explicit_target.as_ref());

    // Case A: Currency
    if let Some(src_unit) = &parsed.unit {
        if src_unit.kind == UnitKind::Currency {
            let dst_unit = match target {
                Some(t) if t.kind == UnitKind::Currency => t.clone(),
                Some(_) => return None,
                None => {
                    let mut dst_code = resolve_default_currency(default_currency, russian);
                    if dst_code == src_unit.code {
                        dst_code = if dst_code == "USD" {
                            "EUR".to_string()
                        } else {
                            "USD".to_string()
                        };
                    }
                    let lbl = CurrencyRegistry::global().label_for(&dst_code);
                    MathUnit {
                        code: dst_code,
                        label_en: lbl.clone(),
                        label_ru: lbl,
                        kind: UnitKind::Currency,
                        factor: 1.0,
                        offset: 0.0,
                    }
                }
            };
            let converted = convert_value(parsed.num, src_unit, &dst_unit, rate)?;
            let decs = currency_decimals(&dst_unit.code, converted.abs());
            let formatted = format_number(converted, decimal_sep, decs, decs > 2);
            if formatted.is_empty() {
                return None;
            }
            return if trailing_target.is_some() {
                Some(formatted)
            } else {
                Some(format!("{formatted}{unit_sep}{}", dst_unit.label(russian)))
            };
        }

        // Case B: Physical unit / Duration
        if let Some(t) = target {
            if t.kind != src_unit.kind {
                return None;
            }
            let converted = convert_value(parsed.num, src_unit, t, rate)?;
            let formatted = format_number(converted, decimal_sep, 4, true);
            if formatted.is_empty() {
                return None;
            }
            return if trailing_target.is_some() {
                Some(formatted)
            } else {
                Some(format!("{formatted}{unit_sep}{}", t.label(russian)))
            };
        }
        if src_unit.kind == UnitKind::Duration {
            let total_sec = src_unit.to_base(parsed.num);
            let out = MeasureRegistry::format_duration(total_sec, decimal_sep, russian);
            return (!out.is_empty()).then_some(out);
        }
        if let Some(implicit) = MeasureRegistry::global().implicit_target(src_unit, imperial) {
            let converted = convert_value(parsed.num, src_unit, &implicit, rate)?;
            let formatted = format_number(converted, decimal_sep, 2, true);
            if formatted.is_empty() {
                return None;
            }
            return Some(format!("{formatted}{unit_sep}{}", implicit.label(russian)));
        }
        if parser.operators == 0 {
            return None;
        }
        let formatted = format_number(parsed.num, decimal_sep, 4, true);
        if formatted.is_empty() {
            return None;
        }
        return Some(format!("{formatted}{unit_sep}{}", src_unit.label(russian)));
    }

    // Case C: Plain math expression
    if target.is_some() || (parser.operators == 0 && !parser.has_base_literal) {
        return None;
    }
    let formatted = format_number(parsed.num, decimal_sep, 6, true);
    (!formatted.is_empty()).then_some(formatted)
}

/// Full completion entry point used by `komaru_rate_completion_ex`.
pub fn completion_ex(
    text: &str,
    default_currency: &str,
    imperial: bool,
    rate: impl Fn(&str, &str) -> f64,
) -> Option<String> {
    let eq_idx = text.rfind('=')?;
    if eq_idx == 0 {
        return None;
    }
    let after_equals = text[eq_idx + 1..].trim();
    if after_equals.contains(' ') || after_equals.contains('\n') {
        return None;
    }

    let before = &text[..eq_idx];
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let prev_eq = before.rfind('=').map(|i| i + 1).unwrap_or(0);
    let seg_start = line_start.max(prev_eq);
    let raw_segment = &before[seg_start..];
    let segment = raw_segment.trim();
    if segment.is_empty() {
        return None;
    }

    let no_space_before_eq = !before.ends_with(|c: char| c.is_whitespace());
    let russian = has_cyrillic(segment) || has_cyrillic(after_equals);
    let compact = !segment.contains(' ') && no_space_before_eq;

    if let Some(full) = evaluate_expression(
        segment,
        after_equals,
        default_currency,
        imperial,
        russian,
        compact,
        &rate,
    ) {
        return Some(full);
    }

    // Suffix scan so expressions at the end of a sentence also work.
    for (idx, ch) in segment.char_indices() {
        if ch.is_whitespace() {
            let suffix = segment[idx + ch.len_utf8()..].trim_start();
            if !suffix.is_empty() {
                let suffix_compact = !suffix.contains(' ') && no_space_before_eq;
                if let Some(res) = evaluate_expression(
                    suffix,
                    after_equals,
                    default_currency,
                    imperial,
                    russian,
                    suffix_compact,
                    &rate,
                ) {
                    return Some(res);
                }
            }
        }
    }

    None
}

/// Backwards-compatible entry point for `komaru_rate_completion`.
pub fn completion(text: &str, rate: impl Fn(&str, &str) -> f64) -> Option<String> {
    completion_ex(text, "RUB", false, |src, dst| {
        let coin = match src {
            "TON" => "the-open-network",
            "BTC" => "bitcoin",
            "LTC" => "litecoin",
            "USDT" => "tether",
            other => other,
        };
        rate(coin, &dst.to_lowercase())
    })
}

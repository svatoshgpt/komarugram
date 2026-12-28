//! Lenient reading of JSON values, by the rules Qt uses.

use serde::Serialize;
use serde_json::Value;

pub fn strip_bom(data: &[u8]) -> &[u8] {
    data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)
}

pub fn parse(data: &[u8]) -> Option<Value> {
    serde_json::from_slice(strip_bom(data)).ok()
}

pub fn object(data: &[u8]) -> Option<Value> {
    parse(data).filter(Value::is_object)
}

/// An id written as a number or a string, 0 for anything else.
pub fn id(value: &Value) -> i64 {
    match value {
        Value::Number(n) => {
            n.as_i64().unwrap_or_else(|| n.as_f64().map_or(0, |v| v.round() as i64))
        }
        Value::String(s) => s.trim().parse().unwrap_or(0),
        Value::Bool(b) => i64::from(*b),
        _ => 0,
    }
}

pub fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Indented by four spaces.
pub fn pretty(value: &impl Serialize) -> String {
    let mut result = Vec::new();
    let indent = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut result, indent);
    if value.serialize(&mut serializer).is_err() {
        return String::new();
    }
    result.push(b'\n');
    String::from_utf8(result).unwrap_or_default()
}

//! JSON as Python's `json` module writes it, so files diff cleanly against the Python
//! version's, and the canonical form recipe ids hash (docs/rust.md, "Numbers that must
//! come out the same").

use serde_json::{Map, Value};

/// Python's round(x, n): correctly rounded on the exact binary value, half to even.
pub fn round(x: f64, places: usize) -> f64 {
    format!("{x:.places$}").parse().unwrap_or(x)
}

/// A float as Python's repr() gives it: the shortest digits that read back, in fixed
/// notation from 1e-4 up to 1e16, else in exponent notation (1e-05, 1e+16).
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    let sci = format!("{x:e}"); // shortest round trip: "-1.2345e-5"
    let (mantissa, exp) = sci.split_once('e').expect("{:e} has an e");
    let exp: i32 = exp.parse().expect("an integer exponent");
    let (sign, mantissa) = mantissa.strip_prefix('-').map_or(("", mantissa), |m| ("-", m));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    if (-4..16).contains(&exp) {
        let point = exp + 1; // digits before the decimal point
        let s = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if point as usize >= digits.len() {
            format!("{}{}.0", digits, "0".repeat(point as usize - digits.len()))
        } else {
            format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
        };
        format!("{sign}{s}")
    } else {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits };
        format!("{sign}{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

fn string(out: &mut String, s: &str, ascii: bool) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (ascii && (c as u32) > 0x7e) => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn number(out: &mut String, n: &serde_json::Number) {
    if let Some(i) = n.as_i64() {
        out.push_str(&i.to_string());
    } else if let Some(u) = n.as_u64() {
        out.push_str(&u.to_string());
    } else {
        out.push_str(&float_repr(n.as_f64().unwrap_or(f64::NAN)));
    }
}

/// The canonical JSON a recipe id hashes: keys sorted, no spaces, non-ASCII as it is
/// (`json.dumps(sort_keys=True, separators=(",", ":"), ensure_ascii=False)`). Refuses a
/// float, so an id can't drift on a float's spelling.
pub fn canonical(v: &Value) -> Result<String, String> {
    let mut out = String::new();
    canon(&mut out, v)?;
    Ok(out)
}

fn canon(out: &mut String, v: &Value) -> Result<(), String> {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) if n.is_f64() => return Err(format!("a float in a recipe: {n}")),
        Value::Number(n) => number(out, n),
        Value::String(s) => string(out, s, false),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon(out, x)?;
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(out, k, false);
                out.push(':');
                canon(out, &m[k])?;
            }
            out.push('}');
        }
    }
    Ok(())
}

/// `json.dumps(v)` with Python's defaults: ", " and ": ", non-ASCII escaped, keys in
/// their order. With `indent`, `json.dumps(v, indent=n)`.
pub fn dumps(v: &Value, indent: Option<usize>) -> String {
    dumps_with(v, Dumps { indent, ..Dumps::default() })
}

/// `json.dumps`' other arguments: `indent`, `sort_keys`, `ensure_ascii` (true by default),
/// and `compact` for `separators=(",", ":")`.
#[derive(Clone, Copy, Debug)]
pub struct Dumps {
    pub indent: Option<usize>,
    pub sort_keys: bool,
    pub ascii: bool,
    pub compact: bool,
}

impl Default for Dumps {
    fn default() -> Self {
        Dumps { indent: None, sort_keys: false, ascii: true, compact: false }
    }
}

/// `json.dumps(v, indent=.., sort_keys=.., ensure_ascii=..)`.
pub fn dumps_with(v: &Value, how: Dumps) -> String {
    let mut out = String::new();
    write(&mut out, v, how, 0);
    out
}

fn write(out: &mut String, v: &Value, how: Dumps, depth: usize) {
    let newline = |out: &mut String, depth: usize| {
        if let Some(n) = how.indent {
            out.push('\n');
            out.push_str(&" ".repeat(n * depth));
        }
    };
    let sep = if how.indent.is_some() || how.compact { "," } else { ", " };
    let colon = if how.compact { ":" } else { ": " };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => number(out, n),
        Value::String(s) => string(out, s, how.ascii),
        Value::Array(a) if a.is_empty() => out.push_str("[]"),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                newline(out, depth + 1);
                write(out, x, how, depth + 1);
            }
            newline(out, depth);
            out.push(']');
        }
        Value::Object(m) if m.is_empty() => out.push_str("{}"),
        Value::Object(m) => {
            let mut pairs: Vec<(&String, &Value)> = m.iter().collect();
            if how.sort_keys {
                pairs.sort_by(|a, b| a.0.cmp(b.0));
            }
            out.push('{');
            for (i, (k, x)) in pairs.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(sep);
                }
                newline(out, depth + 1);
                string(out, k, how.ascii);
                out.push_str(colon);
                write(out, x, how, depth + 1);
            }
            newline(out, depth);
            out.push('}');
        }
    }
}

/// Python's repr() of a str, for naming a bad line as the Python version does.
pub fn py_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..=0xa0).contains(&(c as u32)) => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python's repr() of a value read from JSON: None, True, 1, 1.5, 'text', [..], {'key': ..}.
pub fn py_repr_value(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) => {
            let mut s = String::new();
            number(&mut s, n);
            s
        }
        Value::String(s) => py_repr(s),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr_value).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => {
            format!("{{{}}}", m.iter().map(|(k, x)| format!("{}: {}", py_repr(k), py_repr_value(x))).collect::<Vec<_>>().join(", "))
        }
    }
}

/// A float as a JSON value (NaN and the infinities have no JSON form: null).
pub fn float(x: f64) -> Value {
    serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
}

/// An object from pairs, in their order.
pub fn object<I: IntoIterator<Item = (S, Value)>, S: Into<String>>(pairs: I) -> Value {
    Value::Object(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect::<Map<String, Value>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn floats_as_python() {
        // repr() in Python 3.12 for each.
        for (x, want) in [
            (0.1, "0.1"),
            (1.0, "1.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (1e16, "1e+16"),
            (1.234e16, "1.234e+16"),
            (9999999999999998.0, "9999999999999998.0"),
            (59.7275005696, "59.7275005696"),
            (-2.5, "-2.5"),
            (123456.0, "123456.0"),
            (1e22, "1e+22"),
        ] {
            assert_eq!(float_repr(x), want, "{x}");
        }
    }

    #[test]
    fn round_half_even_on_binary() {
        for (x, n, want) in
            [(0.0625, 3, 0.062), (0.125, 2, 0.12), (0.375, 2, 0.38), (1.0005, 3, 1.0), (0.1235, 3, 0.123), (0.0005, 3, 0.001)]
        {
            assert_eq!(round(x, n), want, "round({x}, {n})");
        }
    }

    #[test]
    fn canonical_sorts_and_refuses_floats() {
        let v = json!({"b": [1, "é\n"], "a": {"z": null, "y": true}});
        assert_eq!(canonical(&v).unwrap(), "{\"a\":{\"y\":true,\"z\":null},\"b\":[1,\"é\\n\"]}");
        assert!(canonical(&json!({"x": 1.5})).is_err());
    }

    #[test]
    fn reprs() {
        assert_eq!(py_repr("it's"), "\"it's\"");
        assert_eq!(py_repr("a\tb"), "'a\\tb'");
        assert_eq!(py_repr_value(&json!({"a": [1, 2.5, null, true], "b": "x"})), "{'a': [1, 2.5, None, True], 'b': 'x'}");
    }

    #[test]
    fn dumps_as_python() {
        let v = json!({"a": [1, 2.5, "é"], "b": {}, "c": []});
        assert_eq!(dumps(&v, None), "{\"a\": [1, 2.5, \"\\u00e9\"], \"b\": {}, \"c\": []}");
        assert_eq!(dumps(&v, Some(1)), "{\n \"a\": [\n  1,\n  2.5,\n  \"\\u00e9\"\n ],\n \"b\": {},\n \"c\": []\n}");
        assert_eq!(dumps(&json!("😀"), None), "\"\\ud83d\\ude00\"");
        let how = Dumps { indent: Some(1), sort_keys: true, ascii: false, compact: false };
        assert_eq!(
            dumps_with(&json!({"b": "é", "a": {"d": 1, "c": 2}}), how),
            "{\n \"a\": {\n  \"c\": 2,\n  \"d\": 1\n },\n \"b\": \"é\"\n}"
        );
    }
}

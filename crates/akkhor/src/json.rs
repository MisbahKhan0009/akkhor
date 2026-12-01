//! A tiny JSON writer for results handed across the app boundary (the JNI
//! bridge passes one string per call). Only what the results need: objects
//! with string, number, bool, null and array values, written in order.

use std::fmt::Write;

/// A JSON object under construction.
#[derive(Default)]
pub struct Obj {
    out: String,
}

/// Writes `s` as a JSON string literal.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Obj {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(&mut self, k: &str) {
        self.out.push(if self.out.is_empty() { '{' } else { ',' });
        self.out.push_str(&string(k));
        self.out.push(':');
    }

    pub fn str(mut self, k: &str, v: &str) -> Self {
        self.key(k);
        self.out.push_str(&string(v));
        self
    }

    pub fn opt_str(mut self, k: &str, v: Option<&str>) -> Self {
        self.key(k);
        match v {
            Some(v) => self.out.push_str(&string(v)),
            None => self.out.push_str("null"),
        }
        self
    }

    pub fn num(mut self, k: &str, v: f64) -> Self {
        self.key(k);
        number(&mut self.out, v);
        self
    }

    /// A number written in full (shortest form that reads back the same),
    /// for values the app compares with others, such as progress.
    pub fn exact(mut self, k: &str, v: f64) -> Self {
        self.key(k);
        if v.is_finite() {
            let _ = write!(self.out, "{v}");
        } else {
            self.out.push_str("null");
        }
        self
    }

    /// An array of numbers, written as [`num`](Self::num) writes one.
    pub fn nums(mut self, k: &str, v: &[f64]) -> Self {
        self.key(k);
        self.out.push('[');
        for (i, &n) in v.iter().enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            number(&mut self.out, n);
        }
        self.out.push(']');
        self
    }

    pub fn opt_num(self, k: &str, v: Option<f64>) -> Self {
        match v {
            Some(v) => self.num(k, v),
            None => self.raw(k, "null"),
        }
    }

    pub fn bool(self, k: &str, v: bool) -> Self {
        self.raw(k, if v { "true" } else { "false" })
    }

    pub fn strs(mut self, k: &str, v: &[String]) -> Self {
        self.key(k);
        self.out.push('[');
        for (i, s) in v.iter().enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            self.out.push_str(&string(s));
        }
        self.out.push(']');
        self
    }

    /// A value already written as JSON (an object, an array).
    pub fn raw(mut self, k: &str, json: &str) -> Self {
        self.key(k);
        self.out.push_str(json);
        self
    }

    pub fn end(mut self) -> String {
        if self.out.is_empty() {
            self.out.push('{');
        }
        self.out.push('}');
        self.out
    }
}

/// Writes a number: integers without a fraction, others to 4 places,
/// `null` for NaN and infinities.
fn number(out: &mut String, v: f64) {
    if v.is_finite() {
        if v.fract() == 0.0 && v.abs() < 1e15 {
            let _ = write!(out, "{}", v as i64);
        } else {
            let _ = write!(out, "{:.4}", v);
        }
    } else {
        out.push_str("null");
    }
}

/// A JSON array of values already written as JSON.
pub fn array<I: IntoIterator<Item = String>>(items: I) -> String {
    let mut out = String::from("[");
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&item);
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_objects() {
        let j = Obj::new()
            .str("title", "নদী \"ও\" গ্রাম\n")
            .opt_str("author", None)
            .num("pages", 12.0)
            .num("quality", 0.5)
            .bool("ok", true)
            .strs("authors", &["এক".into(), "দুই".into()])
            .nums("box", &[1.0, 2.5])
            .end();
        assert_eq!(
            j,
            r#"{"title":"নদী \"ও\" গ্রাম\n","author":null,"pages":12,"quality":0.5000,"ok":true,"authors":["এক","দুই"],"box":[1,2.5000]}"#
        );
        assert_eq!(Obj::new().end(), "{}");
        assert_eq!(array(["1".into(), "{}".into()]), "[1,{}]");
    }
}

/// A value of a flat JSON object (options the app passes in).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Bool(bool),
    Str(String),
    Null,
}

/// Reads a flat JSON object: string keys to numbers, booleans, strings or
/// null. Nested objects and arrays are skipped. `None` when the text is not
/// an object at all; an empty string reads as an empty object.
pub fn parse_flat(s: &str) -> Option<std::collections::BTreeMap<String, Value>> {
    let mut out = std::collections::BTreeMap::new();
    let mut p = Parser {
        b: s.as_bytes(),
        i: 0,
    };
    p.ws();
    if p.i == p.b.len() {
        return Some(out);
    }
    p.eat(b'{')?;
    loop {
        p.ws();
        if p.eat(b'}').is_some() {
            return Some(out);
        }
        let key = p.string()?;
        p.ws();
        p.eat(b':')?;
        p.ws();
        let value = p.value()?;
        if let Some(v) = value {
            out.insert(key, v);
        }
        p.ws();
        if p.eat(b',').is_none() {
            p.ws();
            p.eat(b'}')?;
            return Some(out);
        }
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        (self.b.get(self.i) == Some(&c)).then(|| self.i += 1)
    }

    fn string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let hex = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                            self.i += 4;
                            let mut code = u32::from_str_radix(hex, 16).ok()?;
                            // A surrogate pair.
                            if (0xD800..0xDC00).contains(&code)
                                && self.b.get(self.i..self.i + 2) == Some(b"\\u")
                            {
                                let low = std::str::from_utf8(self.b.get(self.i + 2..self.i + 6)?)
                                    .ok()?;
                                let low = u32::from_str_radix(low, 16).ok()?;
                                if (0xDC00..0xE000).contains(&low) {
                                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    self.i += 6;
                                }
                            }
                            let ch = char::from_u32(code).unwrap_or('\u{FFFD}');
                            out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
    }

    /// A value; `Some(None)` for a nested object or array, which is skipped.
    fn value(&mut self) -> Option<Option<Value>> {
        match *self.b.get(self.i)? {
            b'"' => Some(Some(Value::Str(self.string()?))),
            b't' if self.b[self.i..].starts_with(b"true") => {
                self.i += 4;
                Some(Some(Value::Bool(true)))
            }
            b'f' if self.b[self.i..].starts_with(b"false") => {
                self.i += 5;
                Some(Some(Value::Bool(false)))
            }
            b'n' if self.b[self.i..].starts_with(b"null") => {
                self.i += 4;
                Some(Some(Value::Null))
            }
            b'{' | b'[' => {
                self.skip_nested()?;
                Some(None)
            }
            _ => {
                let start = self.i;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c))
                {
                    self.i += 1;
                }
                let n: f64 = std::str::from_utf8(&self.b[start..self.i])
                    .ok()?
                    .parse()
                    .ok()?;
                Some(Some(Value::Num(n)))
            }
        }
    }

    fn skip_nested(&mut self) -> Option<()> {
        let mut depth = 0usize;
        loop {
            match *self.b.get(self.i)? {
                b'"' => {
                    self.string()?;
                    continue;
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        self.i += 1;
                        return Some(());
                    }
                }
                _ => {}
            }
            self.i += 1;
        }
    }
}

#[cfg(test)]
mod flat_tests {
    use super::*;

    #[test]
    fn reads_flat_objects() {
        let m = parse_flat(
            r#" {"text_size": 42.5, "justify": true, "font":"Hind \"S\"",
            "x": null, "nested": {"a": [1, "}"]}, "bn": "\u0985\ud83d\ude00", "neg": -1e2} "#,
        )
        .unwrap();
        assert_eq!(m["text_size"], Value::Num(42.5));
        assert_eq!(m["justify"], Value::Bool(true));
        assert_eq!(m["font"], Value::Str("Hind \"S\"".into()));
        assert_eq!(m["x"], Value::Null);
        assert!(!m.contains_key("nested"));
        assert_eq!(m["bn"], Value::Str("অ😀".into()));
        assert_eq!(m["neg"], Value::Num(-100.0));
        assert!(parse_flat("").unwrap().is_empty());
        assert!(parse_flat("{}").unwrap().is_empty());
        for bad in ["[", "{\"a\"}", "{\"a\":}", "{\"a\":1", "nope", "{\"a\":\"x"] {
            assert!(parse_flat(bad).is_none(), "{bad}");
        }
    }
}

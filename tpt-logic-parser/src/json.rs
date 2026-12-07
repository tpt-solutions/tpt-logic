//! Zero-copy JSON tokeniser and parser.
//!
//! Strings and numbers borrow from the input (`&str`); nothing is unescaped or
//! converted to floating point. Numbers are kept as their raw source text so the
//! caller can parse them as exact decimals. Inputs that try to exceed the
//! structural bounds below are rejected as [`ParseError::MaliciousPayload`].

use crate::error::{Limits, ParseError};

/// A parsed JSON value that borrows from the source text.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// Raw numeric literal, exactly as written.
    Number(&'a str),
    /// String literal contents (no escape sequences are accepted).
    String(&'a str),
    /// Array of values.
    Array(Vec<Value<'a>>),
    /// Object members in source order. Keys are unique.
    Object(Vec<(&'a str, Value<'a>)>),
}

impl<'a> Value<'a> {
    /// Returns the members if this is an object.
    pub fn as_object(&self) -> Option<&[(&'a str, Value<'a>)]> {
        match self {
            Value::Object(m) => Some(m),
            _ => None,
        }
    }

    /// Returns the items if this is an array.
    pub fn as_array(&self) -> Option<&[Value<'a>]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    /// Returns the contents if this is a string.
    pub fn as_str(&self) -> Option<&'a str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }
}

/// Parses a complete JSON document.
pub fn parse<'a>(src: &'a str, limits: &Limits) -> Result<Value<'a>, ParseError> {
    if src.len() > limits.max_input_bytes {
        return Err(ParseError::MaliciousPayload {
            reason: format!(
                "input is {} bytes, limit is {}",
                src.len(),
                limits.max_input_bytes
            ),
        });
    }
    let mut p = Parser {
        src,
        bytes: src.as_bytes(),
        pos: 0,
        depth: 0,
        limits,
    };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(p.syntax("unexpected trailing characters"));
    }
    Ok(v)
}

struct Parser<'a, 'l> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
    limits: &'l Limits,
}

impl<'a, 'l> Parser<'a, 'l> {
    fn syntax(&self, message: &str) -> ParseError {
        ParseError::Syntax {
            offset: self.pos,
            message: message.to_string(),
        }
    }

    fn malicious(&self, reason: &str) -> ParseError {
        ParseError::MaliciousPayload {
            reason: format!("{} (at byte {})", reason, self.pos),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
            self.pos += 1;
        }
    }

    fn expect(&mut self, want: u8) -> Result<(), ParseError> {
        if self.peek() == Some(want) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.syntax(&format!("expected '{}'", want as char)))
        }
    }

    fn value(&mut self) -> Result<Value<'a>, ParseError> {
        match self.peek() {
            Some(b'{') => self.nested(Self::object),
            Some(b'[') => self.nested(Self::array),
            Some(b'"') => self.string().map(Value::String),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number().map(Value::Number),
            Some(_) => Err(self.syntax("unexpected character")),
            None => Err(self.syntax("unexpected end of input")),
        }
    }

    fn nested(
        &mut self,
        f: fn(&mut Self) -> Result<Value<'a>, ParseError>,
    ) -> Result<Value<'a>, ParseError> {
        if self.depth >= self.limits.max_depth {
            return Err(self.malicious("nesting depth exceeds limit"));
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    fn literal(&mut self, word: &str, v: Value<'a>) -> Result<Value<'a>, ParseError> {
        if self.src[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(v)
        } else {
            Err(self.syntax("invalid literal"))
        }
    }

    fn string(&mut self) -> Result<&'a str, ParseError> {
        self.expect(b'"')?;
        let start = self.pos;
        loop {
            match self.peek() {
                None => return Err(self.syntax("unterminated string")),
                Some(b'"') => break,
                Some(b'\\') => {
                    return Err(self.syntax("escape sequences are not accepted"));
                }
                Some(b) if b < 0x20 => {
                    return Err(self.malicious("control character inside string"));
                }
                Some(_) => self.pos += 1,
            }
            if self.pos - start > self.limits.max_string_bytes {
                return Err(self.malicious("string exceeds length limit"));
            }
        }
        // The slice starts and ends on ASCII `"` boundaries, so it is valid UTF-8.
        let s = &self.src[start..self.pos];
        self.pos += 1;
        Ok(s)
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self) -> Result<&'a str, ParseError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(self.syntax("invalid number")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if self.digits() == 0 {
                return Err(self.syntax("invalid number: no digits after '.'"));
            }
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.pos += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(self.syntax("invalid number: no exponent digits"));
            }
        }
        if self.pos - start > self.limits.max_number_bytes {
            return Err(self.malicious("number literal exceeds length limit"));
        }
        Ok(&self.src[start..self.pos])
    }

    fn array(&mut self) -> Result<Value<'a>, ParseError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_ws();
            if items.len() >= self.limits.max_items {
                return Err(self.malicious("array exceeds item limit"));
            }
            items.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.syntax("expected ',' or ']'")),
            }
        }
    }

    fn object(&mut self) -> Result<Value<'a>, ParseError> {
        self.expect(b'{')?;
        let mut members: Vec<(&'a str, Value<'a>)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(members));
        }
        loop {
            self.skip_ws();
            if members.len() >= self.limits.max_items {
                return Err(self.malicious("object exceeds member limit"));
            }
            let key_pos = self.pos;
            let key = self.string()?;
            if members.iter().any(|(k, _)| *k == key) {
                return Err(ParseError::MaliciousPayload {
                    reason: format!("duplicate key {:?} (at byte {})", key, key_pos),
                });
            }
            self.skip_ws();
            self.expect(b':')?;
            self.skip_ws();
            let v = self.value()?;
            members.push((key, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(members));
                }
                _ => return Err(self.syntax("expected ',' or '}'")),
            }
        }
    }
}

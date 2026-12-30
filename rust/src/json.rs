//! Minimal zero-dependency JSON parser and helpers for `macaxctl mcp`.

#[derive(Clone, Debug)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    pub fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Obj(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonVal::Num(n) => Some(*n as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn json_raw_id(v: Option<&JsonVal>) -> String {
    match v {
        Some(JsonVal::Num(n)) => {
            if !n.is_finite() {
                "null".to_string()
            } else if (*n - (*n as i64 as f64)).abs() < 1e-9 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        Some(JsonVal::Str(s)) => json_escape(s),
        _ => "null".to_string(),
    }
}

pub fn parse_json(input: &str) -> Result<JsonVal, String> {
    if input.len() > 1024 * 1024 {
        return Err("payload exceeds 1MB limit".to_string());
    }
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    let val = parse_val(bytes, &mut pos, 0)?;
    skip_ws(bytes, &mut pos);
    if pos != bytes.len() {
        return Err(format!("trailing bytes at {}", pos));
    }
    Ok(val)
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && matches!(b[*pos], b' ' | b'\t' | b'\n' | b'\r') {
        *pos += 1;
    }
}

fn parse_val(b: &[u8], pos: &mut usize, depth: usize) -> Result<JsonVal, String> {
    if depth > 32 {
        return Err("max nesting depth (32) exceeded".to_string());
    }
    skip_ws(b, pos);
    if *pos >= b.len() {
        return Err("unexpected EOF".to_string());
    }
    match b[*pos] {
        b'n' => {
            if b[*pos..].starts_with(b"null") {
                *pos += 4;
                Ok(JsonVal::Null)
            } else {
                Err("invalid literal".to_string())
            }
        }
        b't' => {
            if b[*pos..].starts_with(b"true") {
                *pos += 4;
                Ok(JsonVal::Bool(true))
            } else {
                Err("invalid literal".to_string())
            }
        }
        b'f' => {
            if b[*pos..].starts_with(b"false") {
                *pos += 5;
                Ok(JsonVal::Bool(false))
            } else {
                Err("invalid literal".to_string())
            }
        }
        b'"' => parse_str(b, pos).map(JsonVal::Str),
        b'[' => {
            *pos += 1;
            let mut arr = Vec::new();
            skip_ws(b, pos);
            if *pos < b.len() && b[*pos] == b']' {
                *pos += 1;
                return Ok(JsonVal::Arr(arr));
            }
            loop {
                arr.push(parse_val(b, pos, depth + 1)?);
                skip_ws(b, pos);
                if *pos >= b.len() {
                    return Err("unterminated array".to_string());
                }
                match b[*pos] {
                    b',' => *pos += 1,
                    b']' => {
                        *pos += 1;
                        return Ok(JsonVal::Arr(arr));
                    }
                    c => return Err(format!("expected ',' or ']', got '{}'", c as char)),
                }
            }
        }
        b'{' => {
            *pos += 1;
            let mut obj = Vec::new();
            skip_ws(b, pos);
            if *pos < b.len() && b[*pos] == b'}' {
                *pos += 1;
                return Ok(JsonVal::Obj(obj));
            }
            loop {
                skip_ws(b, pos);
                if *pos >= b.len() || b[*pos] != b'"' {
                    return Err("expected string key".to_string());
                }
                let k = parse_str(b, pos)?;
                skip_ws(b, pos);
                if *pos >= b.len() || b[*pos] != b':' {
                    return Err("expected ':'".to_string());
                }
                *pos += 1;
                let v = parse_val(b, pos, depth + 1)?;
                obj.push((k, v));
                skip_ws(b, pos);
                if *pos >= b.len() {
                    return Err("unterminated object".to_string());
                }
                match b[*pos] {
                    b',' => *pos += 1,
                    b'}' => {
                        *pos += 1;
                        return Ok(JsonVal::Obj(obj));
                    }
                    c => return Err(format!("expected ',' or '}}', got '{}'", c as char)),
                }
            }
        }
        b'-' | b'0'..=b'9' => parse_num(b, pos),
        c => Err(format!("unexpected char '{}'", c as char)),
    }
}

fn parse_str(b: &[u8], pos: &mut usize) -> Result<String, String> {
    *pos += 1; // skip opening '"'
    let mut out = String::new();
    while *pos < b.len() {
        let c = b[*pos];
        if c == b'"' {
            *pos += 1;
            return Ok(out);
        }
        if c == b'\\' {
            *pos += 1;
            if *pos >= b.len() {
                return Err("unterminated escape".to_string());
            }
            match b[*pos] {
                b'"' => { out.push('"'); *pos += 1; }
                b'\\' => { out.push('\\'); *pos += 1; }
                b'/' => { out.push('/'); *pos += 1; }
                b'b' => { out.push('\u{0008}'); *pos += 1; }
                b'f' => { out.push('\u{000c}'); *pos += 1; }
                b'n' => { out.push('\n'); *pos += 1; }
                b'r' => { out.push('\r'); *pos += 1; }
                b't' => { out.push('\t'); *pos += 1; }
                b'u' => {
                    if *pos + 5 > b.len() {
                        return Err("invalid \\u escape".to_string());
                    }
                    let hex = std::str::from_utf8(&b[*pos + 1..*pos + 5]).map_err(|_| "utf8")?;
                    let code = u32::from_str_radix(hex, 16).map_err(|_| "hex")?;
                    *pos += 5;
                    if (0xD800..=0xDBFF).contains(&code) && *pos + 6 <= b.len() && &b[*pos..*pos + 2] == b"\\u" {
                        let hex2 = std::str::from_utf8(&b[*pos + 2..*pos + 6]).map_err(|_| "utf8")?;
                        let code2 = u32::from_str_radix(hex2, 16).map_err(|_| "hex")?;
                        if (0xDC00..=0xDFFF).contains(&code2) {
                            let full = 0x10000 + (((code - 0xD800) << 10) | (code2 - 0xDC00));
                            if let Some(ch) = char::from_u32(full) {
                                out.push(ch);
                                *pos += 6;
                                continue;
                            }
                        }
                    }
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                    }
                }
                other => return Err(format!("invalid escape \\{}", other as char)),
            }
        } else if c < 0x20 {
            return Err(format!("unescaped control char 0x{:02x}", c));
        } else {
            let s = std::str::from_utf8(&b[*pos..]).map_err(|_| "invalid utf8")?;
            let ch = s.chars().next().ok_or("utf8 eof")?;
            out.push(ch);
            *pos += ch.len_utf8();
        }
    }
    Err("unterminated string".to_string())
}

fn parse_num(b: &[u8], pos: &mut usize) -> Result<JsonVal, String> {
    let start = *pos;
    if b[*pos] == b'-' {
        *pos += 1;
    }
    while *pos < b.len() && b[*pos].is_ascii_digit() {
        *pos += 1;
    }
    if *pos < b.len() && b[*pos] == b'.' {
        *pos += 1;
        while *pos < b.len() && b[*pos].is_ascii_digit() {
            *pos += 1;
        }
    }
    if *pos < b.len() && matches!(b[*pos], b'e' | b'E') {
        *pos += 1;
        if *pos < b.len() && matches!(b[*pos], b'+' | b'-') {
            *pos += 1;
        }
        while *pos < b.len() && b[*pos].is_ascii_digit() {
            *pos += 1;
        }
    }
    let s = std::str::from_utf8(&b[start..*pos]).map_err(|_| "num utf8")?;
    let n = s.parse::<f64>().map_err(|_| format!("invalid number '{}'", s))?;
    if !n.is_finite() {
        return Err(format!("non-finite number '{}'", s));
    }
    Ok(JsonVal::Num(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_and_escape_roundtrip() {
        let raw = r#"{"id":42,"msg":"hi\n\"rust\"\t\\\u4e2d\uD83D\uDE00","ok":true,"items":[1,2.5,null]}"#;
        let v = parse_json(raw).expect("valid json should parse");
        assert_eq!(v.get("id").and_then(|x| x.as_i64()), Some(42));
        assert_eq!(v.get("ok").and_then(|x| x.as_bool()), Some(true));
        let msg = v.get("msg").and_then(|x| x.as_str()).expect("msg str");
        assert_eq!(msg, "hi\n\"rust\"\t\\中😀");
        let escaped = json_escape(msg);
        let reparsed = parse_json(&escaped).expect("escaped string should reparse");
        assert_eq!(reparsed.as_str(), Some(msg));
    }

    #[test]
    fn test_reject_unescaped_control_char() {
        let err_nl = parse_json("\"line1\nline2\"").unwrap_err();
        assert!(err_nl.contains("unescaped control char 0x0a"), "got: {}", err_nl);
        let err_nul = parse_json("\"a\x00b\"").unwrap_err();
        assert!(err_nul.contains("unescaped control char 0x00"), "got: {}", err_nul);
    }

    #[test]
    fn test_reject_non_finite_number_and_raw_id_guard() {
        let err = parse_json("1e999").unwrap_err();
        assert!(err.contains("non-finite number"), "got: {}", err);
        assert_eq!(json_raw_id(Some(&JsonVal::Num(7.0))), "7");
        assert_eq!(json_raw_id(Some(&JsonVal::Str("req-1".to_string()))), "\"req-1\"");
        assert_eq!(json_raw_id(Some(&JsonVal::Num(f64::NAN))), "null");
        assert_eq!(json_raw_id(Some(&JsonVal::Num(f64::INFINITY))), "null");
    }

    #[test]
    fn test_depth_and_trailing_bytes_validation() {
        let deep = format!("{}0{}", "[".repeat(34), "]".repeat(34));
        let err_depth = parse_json(&deep).unwrap_err();
        assert!(err_depth.contains("max nesting depth"), "got: {}", err_depth);
        let err_trail = parse_json("{\"a\":1} extra").unwrap_err();
        assert!(err_trail.contains("trailing bytes"), "got: {}", err_trail);
    }
}

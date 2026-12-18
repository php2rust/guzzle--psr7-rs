//! Port of Header.php: parsing of header values into parameters and
//! comma-separated lists.
//!
//! `parse()` matches each parameter with `/^=*(<[^>]+>|[^=]+)=*(.*)$/Ds`;
//! the pattern needs no backtracking past its first alternative, so it is
//! matched by hand here. PHP's `pcre.backtrack_limit` failure, which only a
//! limit of 0 can reach, has no equivalent.
//!
//! Upstream: guzzlehttp/psr7 src/Header.php

use php_value::{Key, PhpArray, PhpString, Thrown, Value};

use crate::exception;

/// The characters `parse()` trims from names and values.
const TRIMMED: &[u8] = b"\"'  \n\t\r";

/// `Header::parse($header)`: the parameters of each value of a header.
///
/// One array per comma-separated value, with its `name=value` parameters as keys; a parameter without a value is
/// appended under the next integer key. `header` is a string or an array
/// of strings (`(array) $header`).
pub fn parse(header: &Value) -> Result<PhpArray, Thrown> {
    let mut params = PhpArray::new();
    for value in as_array(header) {
        for val in split_list(&value)? {
            let mut part = PhpArray::new();
            for kvp in split_parameters(val.as_bytes()) {
                let Some((name, value)) = match_parameter(kvp) else {
                    continue;
                };
                if value.is_empty() {
                    push(&mut part, Value::String(PhpString::from(trim(name))));
                } else {
                    part.insert(
                        Key::from(PhpString::from(trim(name))),
                        Value::String(PhpString::from(trim(value))),
                    );
                }
            }
            if !part.is_empty() {
                push(&mut params, Value::Array(part));
            }
        }
    }
    Ok(params)
}

/// `(array) $value`.
fn as_array(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(values) => values.values().cloned().collect(),
        Value::Null => Vec::new(),
        other => vec![other.clone()],
    }
}

/// `$array[] = $value`; an array full up to `PHP_INT_MAX` cannot be
/// reached by header parsing.
fn push(array: &mut PhpArray, value: Value) {
    let _ = array.push(value);
}

/// `trim($s, $trimmed)`.
fn trim(s: &[u8]) -> &[u8] {
    let start = s
        .iter()
        .position(|b| !TRIMMED.contains(b))
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|b| !TRIMMED.contains(b))
        .map_or(start, |i| i + 1);
    &s[start..end.max(start)]
}

/// `preg_match('/^=*(<[^>]+>|[^=]+)=*(.*)$/Ds', $kvp)`: the two groups,
/// or `None` when there is no match.
fn match_parameter(kvp: &[u8]) -> Option<(&[u8], &[u8])> {
    let start = kvp.iter().take_while(|&&b| b == b'=').count();
    let rest = &kvp[start..];
    let name_len = match rest {
        [b'<', tail @ ..] => tail
            .iter()
            .position(|&b| b == b'>')
            .filter(|&close| close > 0)
            .map(|close| close + 2),
        _ => None,
    }
    .or_else(|| {
        let len = rest.iter().take_while(|&&b| b != b'=').count();
        (len > 0).then_some(len)
    })?;
    let name = &rest[..name_len];
    let after = &rest[name_len..];
    let equals = after.iter().take_while(|&&b| b == b'=').count();
    Some((name, &after[equals..]))
}

/// `Header::splitParameters($value)`: the value split on the semicolons
/// outside quoted strings.
fn split_parameters(value: &[u8]) -> Vec<&[u8]> {
    let mut values = Vec::new();
    let mut start = 0;
    let mut is_quoted = false;
    let mut is_escaped = false;
    for (i, &char) in value.iter().enumerate() {
        if is_escaped {
            is_escaped = false;
            continue;
        }
        if is_quoted && char == b'\\' {
            is_escaped = true;
            continue;
        }
        if char == b'"' {
            is_quoted = !is_quoted;
            continue;
        }
        if !is_quoted && char == b';' {
            values.push(&value[start..i]);
            start = i + 1;
        }
    }
    values.push(&value[start..]);
    values
}

/// `Header::splitList($values)`: the values of a list header.
///
/// Each comma-separated value of a header defined as a list (outside quoted strings), trimmed; empty values are
/// dropped. `values` is a string or an array of strings, else the
/// `TypeError` upstream throws.
pub fn split_list(values: &Value) -> Result<Vec<PhpString>, Thrown> {
    let values = match values {
        Value::Array(values) => values.values().cloned().collect(),
        other => vec![other.clone()],
    };
    let mut result = Vec::new();
    for value in &values {
        let Value::String(value) = value else {
            return Err(exception::new(
                "TypeError",
                "$header must either be a string or an array containing strings.",
            ));
        };
        let mut v = Vec::new();
        let mut is_quoted = false;
        let mut is_escaped = false;
        for &byte in value.as_bytes() {
            if is_escaped {
                v.push(byte);
                is_escaped = false;
                continue;
            }
            if !is_quoted && byte == b',' {
                push_trimmed(&mut result, &v);
                v.clear();
                continue;
            }
            if is_quoted && byte == b'\\' {
                is_escaped = true;
                v.push(byte);
                continue;
            }
            if byte == b'"' {
                is_quoted = !is_quoted;
            }
            v.push(byte);
        }
        push_trimmed(&mut result, &v);
    }
    Ok(result)
}

/// `trim($v, " \t\n\r")`, kept when not empty.
fn push_trimmed(result: &mut Vec<PhpString>, v: &[u8]) {
    let ws = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
    let start = v.iter().position(|b| !ws(b)).unwrap_or(v.len());
    let end = v.iter().rposition(|b| !ws(b)).map_or(start, |i| i + 1);
    if end > start {
        result.push(PhpString::from(&v[start..end]));
    }
}

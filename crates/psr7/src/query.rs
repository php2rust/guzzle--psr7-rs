//! Port of Query.php: parsing and building query strings without PHP's
//! nested array syntax.
//!
//! The encoding arguments are PHP's `int|bool` values: `true` (parse
//! only), `false`, [`PHP_QUERY_RFC1738`] or [`PHP_QUERY_RFC3986`].
//!
//! Upstream: guzzlehttp/psr7 src/Query.php

use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, url};

use crate::exception;

/// PHP's `PHP_QUERY_RFC1738`: spaces as `+`.
pub const PHP_QUERY_RFC1738: i64 = 1;
/// PHP's `PHP_QUERY_RFC3986`: spaces as `%20`.
pub const PHP_QUERY_RFC3986: i64 = 2;

/// `Query::parse($str, $urlEncoding)`: each key with its value, `null`
/// without `=`; a repeated key gets the list of its values. Keys are not
/// parsed as nested arrays (`foo[a]=1` keeps the key `foo[a]`).
pub fn parse(str: &[u8], url_encoding: &Value) -> PhpArray {
    let mut result = PhpArray::new();
    if str.is_empty() {
        return result;
    }
    let decoder = |value: &[u8]| -> Vec<u8> {
        match url_encoding {
            Value::Bool(true) => url::rawurldecode(&plus_to_space(value)),
            Value::Int(PHP_QUERY_RFC3986) => url::rawurldecode(value),
            Value::Int(PHP_QUERY_RFC1738) => url::urldecode(value),
            _ => value.to_vec(),
        }
    };
    for kvp in str.split(|&b| b == b'&') {
        let (key, value) = kvp
            .iter()
            .position(|&b| b == b'=')
            .map_or((kvp, None), |eq| (&kvp[..eq], Some(&kvp[eq + 1..])));
        let key = Key::from(PhpString::from(decoder(key)));
        let value = value.map_or(Value::Null, |v| Value::String(PhpString::from(decoder(v))));
        match result.get_mut(&key) {
            None => result.insert(key, value),
            Some(Value::Array(values)) => {
                let _ = values.push(value);
            }
            Some(existing) => {
                let first = existing.clone();
                *existing = Value::Array(PhpArray::list([first, value]));
            }
        }
    }
    result
}

/// `str_replace('+', ' ', $value)`.
fn plus_to_space(value: &[u8]) -> Vec<u8> {
    value
        .iter()
        .map(|&b| if b == b'+' { b' ' } else { b })
        .collect()
}

/// `Query::build($params, $encoding, $treatBoolsAsInts)`: the query
/// string of the pairs, a list value repeating its key. PHP's defaults
/// are [`PHP_QUERY_RFC3986`] and `true`.
pub fn build(
    params: &PhpArray,
    encoding: &Value,
    treat_bools_as_ints: bool,
) -> Result<PhpString, Thrown> {
    if params.is_empty() {
        return Ok(PhpString::default());
    }
    let encoder: fn(&[u8]) -> Vec<u8> = match encoding {
        Value::Bool(false) => <[u8]>::to_vec,
        Value::Int(PHP_QUERY_RFC3986) => url::rawurlencode,
        Value::Int(PHP_QUERY_RFC1738) => url::urlencode,
        _ => return Err(exception::invalid_argument("Invalid type")),
    };
    let mut qs = Vec::new();
    let append = |k: &[u8], v: &Value, qs: &mut Vec<u8>| -> Result<(), Thrown> {
        qs.extend_from_slice(k);
        if let Some(v) = normalize_value(v, treat_bools_as_ints)? {
            qs.push(b'=');
            qs.extend_from_slice(&encoder(v.as_bytes()));
        }
        qs.push(b'&');
        Ok(())
    };
    for (k, v) in params.iter() {
        let k = encoder(&k.bytes());
        if let Value::Array(values) = v {
            for vv in values.values() {
                append(&k, vv, &mut qs)?;
            }
        } else {
            append(&k, v, &mut qs)?;
        }
    }
    qs.pop();
    Ok(PhpString::from(qs))
}

/// `Query::normalizeValue($value, $treatBoolsAsInts)`.
fn normalize_value(value: &Value, treat_bools_as_ints: bool) -> Result<Option<PhpString>, Thrown> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(PhpString::from(match (treat_bools_as_ints, b) {
            (true, true) => "1",
            (true, false) => "0",
            (false, true) => "true",
            (false, false) => "false",
        }))),
        Value::Float(f) if !f.is_finite() => Err(exception::invalid_argument(
            "Query string values must be finite; non-finite floats are not supported.",
        )),
        other => other
            .to_php_string_or_stringable()
            .filter(|_| !matches!(other, Value::Resource(_)))
            .map(Some)
            .ok_or_else(|| {
                exception::invalid_argument(
                    "Query string values must be scalar, null, or stringable objects",
                )
            }),
    }
}

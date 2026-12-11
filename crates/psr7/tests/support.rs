//! Shared test helpers: the recorded data providers of the upstream test
//! classes (`oracle/recorders/providers.php`), and value accessors.
//!
//! Upstream: none

use std::fs;
use std::path::Path;

use guzzle_psr7::exception;
use php_value::json::decode_assoc;
use php_value::object::StdClass;
use php_value::{Key, PhpArray, PhpString, Thrown, Value};

/// One data set of a provider: its key and its arguments.
pub struct Case {
    /// The data set name (the provider key).
    pub name: String,
    /// The arguments the test method gets.
    pub args: Vec<Value>,
}

impl Case {
    /// Argument `i` as bytes (a string argument).
    pub fn bytes(&self, i: usize) -> Vec<u8> {
        match &self.args[i] {
            Value::String(s) => s.as_bytes().to_vec(),
            other => panic!("{}: argument {i} is no string: {other:?}", self.name),
        }
    }

    /// Argument `i` as a bool.
    pub fn boolean(&self, i: usize) -> bool {
        match &self.args[i] {
            Value::Bool(b) => *b,
            other => panic!("{}: argument {i} is no bool: {other:?}", self.name),
        }
    }

    /// Argument `i` as `?int`.
    pub fn int_or_null(&self, i: usize) -> Option<i64> {
        match &self.args[i] {
            Value::Int(n) => Some(*n),
            Value::Null => None,
            other => panic!("{}: argument {i} is no ?int: {other:?}", self.name),
        }
    }

    /// Argument `i` as `?string`.
    pub fn bytes_or_null(&self, i: usize) -> Option<Vec<u8>> {
        match &self.args[i] {
            Value::Null => None,
            _ => Some(self.bytes(i)),
        }
    }
}

/// The data sets of `provider` of the upstream test class `class`.
pub fn provider(class: &str, provider: &str) -> Vec<Case> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/providers")
        .join(format!("{class}.json"));
    let json = fs::read(&path).unwrap();
    let Value::Array(providers) = decode_assoc(&json, 512, false).unwrap() else {
        panic!("{class}.json holds no object");
    };
    let Some(Value::Array(cases)) = providers.get(&Key::from(provider)) else {
        panic!("{class}.json has no provider {provider}");
    };
    cases
        .values()
        .map(|case| {
            let Value::Array(case) = case else {
                panic!("bad case")
            };
            let name = match case.get(&Key::from("name")) {
                Some(Value::String(s)) => String::from_utf8_lossy(s.as_bytes()).into_owned(),
                _ => panic!("case without name"),
            };
            let Some(Value::Array(args)) = case.get(&Key::from("args")) else {
                panic!("case without args");
            };
            Case {
                name,
                args: args.values().map(decode).collect(),
            }
        })
        .collect()
}

/// Undoes the recorder's encoding of bytes, floats and arrays.
fn decode(value: &Value) -> Value {
    let Value::Array(object) = value else {
        return value.clone();
    };
    if let Some(Value::String(hex)) = object.get(&Key::from("__hex")) {
        let hex = hex.as_bytes();
        let bytes = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&String::from_utf8_lossy(&hex[i..i + 2]), 16).unwrap())
            .collect::<Vec<_>>();
        return Value::String(PhpString::from(bytes));
    }
    if let Some(Value::String(name)) = object.get(&Key::from("__float")) {
        return Value::Float(match name.as_bytes() {
            b"INF" => f64::INFINITY,
            b"-INF" => f64::NEG_INFINITY,
            _ => f64::NAN,
        });
    }
    if let Some(properties) = object.get(&Key::from("__stdClass")) {
        let Value::Array(properties) = decode(properties) else {
            panic!("bad stdClass")
        };
        return StdClass::object(properties);
    }
    if let Some(Value::Array(pairs)) = object.get(&Key::from("__array")) {
        let mut array = PhpArray::new();
        for pair in pairs.values() {
            let Value::Array(pair) = pair else {
                panic!("bad pair")
            };
            let mut pair = pair.values();
            let key = match decode(pair.next().unwrap()) {
                Value::Int(i) => Key::from(i),
                Value::String(s) => Key::from(s),
                other => panic!("bad key {other:?}"),
            };
            array.insert(key, decode(pair.next().unwrap()));
        }
        return Value::Array(array);
    }
    value.clone()
}

/// The text of `$e->getMessage()`.
pub fn message(thrown: &Thrown) -> String {
    String::from_utf8_lossy(thrown.message.as_bytes()).into_owned()
}

/// A byte as PHP's `chr($byte)`.
pub const fn chr(byte: u8) -> [u8; 1] {
    [byte]
}

/// `expectException($class)` and `expectExceptionMessage($message)`: the
/// call threw an instance of `class` whose message contains `message`.
#[track_caller]
pub fn assert_thrown<T>(result: Result<T, Thrown>, class: &str, message: &str) {
    let Err(thrown) = result else {
        panic!("no exception thrown, expected {class}: {message}");
    };
    assert!(
        exception::instance_of(&thrown, class),
        "{} is no {class} ({})",
        thrown.class,
        self::message(&thrown)
    );
    assert!(
        self::message(&thrown).contains(message),
        "message {:?} lacks {message:?}",
        self::message(&thrown)
    );
}

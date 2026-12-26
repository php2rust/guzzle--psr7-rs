//! Shared test helpers: the recorded data providers of the upstream test
//! classes (`oracle/recorders/providers.php`), and value accessors.
//!
//! Upstream: none

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use php2rs_compatibility_tools::value::constants::Registry;
use php2rs_compatibility_tools::value::json::decode_assoc;
use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::serialize::{Classes, Unserializer, serialize};
use php2rs_compatibility_tools::value::stream::{CustomStream, Resource};
use php2rs_compatibility_tools::value::{
    Key, PhpArray, PhpObject, PhpString, Thrown, Value, error_handler,
};
use php2rs_guzzle_psr7::exception;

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

/// The result of `f` and the messages of the errors it passed on to the
/// handler installed around it.
pub fn passed_on<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    let (result, errors) = error_handler::collect(f);
    let messages = errors
        .iter()
        .map(|e| String::from_utf8_lossy(e.message.as_bytes()).into_owned())
        .collect();
    (result, messages)
}

/// `trigger_error($message, $level)`, where no handler throws.
#[track_caller]
pub fn trigger_error(message: &str, level: i64) {
    error_handler::trigger_error(message, level).unwrap();
}

/// What upstream's `PhpStreamMock` makes PHP's stream functions answer for
/// a `php://temp` stream, as a custom stream.
pub struct StreamMock {
    /// `fread()`.
    pub read: Result<Option<Vec<u8>>, Thrown>,
    /// `fwrite()`.
    pub write: Result<Option<i64>, Thrown>,
    /// `stream_get_contents()`.
    pub contents: Result<Option<Vec<u8>>, Thrown>,
    /// The `timed_out` of `stream_get_meta_data()`.
    pub timed_out: bool,
}

impl Default for StreamMock {
    /// Answers that no test expects to see.
    fn default() -> Self {
        let unexpected = || Thrown::new("Error", "unexpected call", 0);
        Self {
            read: Err(unexpected()),
            write: Err(unexpected()),
            contents: Err(unexpected()),
            timed_out: false,
        }
    }
}

impl StreamMock {
    /// The resource.
    pub fn resource(self) -> Resource {
        Resource::custom(self)
    }
}

impl CustomStream for StreamMock {
    fn read(&mut self, _length: usize) -> Result<Option<Vec<u8>>, Thrown> {
        self.read.clone()
    }

    fn write(&mut self, _data: &[u8]) -> Result<Option<i64>, Thrown> {
        self.write.clone()
    }

    fn eof(&mut self) -> Result<bool, Thrown> {
        Ok(false)
    }

    fn tell(&mut self) -> Option<i64> {
        Some(0)
    }

    fn seek(&mut self, _offset: i64, _whence: i64) -> Result<i64, Thrown> {
        Ok(0)
    }

    fn contents(&mut self, _length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        self.contents.clone()
    }

    fn meta_data(&mut self) -> PhpArray {
        let mut meta = PhpArray::new();
        meta.insert("timed_out", Value::Bool(self.timed_out));
        meta.insert("mode", Value::from("w+b"));
        meta.insert("seekable", Value::Bool(true));
        meta.insert("uri", Value::from("php://temp"));
        meta
    }

    /// Four bytes, as after upstream's `fwrite($r, 'data')`.
    fn stat(&mut self) -> Result<Option<PhpArray>, Thrown> {
        let mut stat = PhpArray::new();
        stat.insert("size", Value::Int(4));
        Ok(Some(stat))
    }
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

/// A stream that cannot seek, such as the pipe of `popen()`, or any other
/// stream that PHP opens with a `mode` of its own (`gzopen()`).
pub struct ModeStream {
    pub mode: &'static str,
    pub seekable: bool,
    /// What is still to read.
    pub contents: Vec<u8>,
}

impl ModeStream {
    /// `popen("echo $output", 'r')`.
    pub fn popen(output: &str) -> Resource {
        Resource::custom(Self {
            mode: "r",
            seekable: false,
            contents: format!("{output}\n").into_bytes(),
        })
    }

    /// `gzopen('php://temp', $mode)`.
    pub fn gzopen(mode: &'static str) -> Resource {
        Resource::custom(Self {
            mode,
            seekable: true,
            contents: Vec::new(),
        })
    }
}

impl CustomStream for ModeStream {
    fn read(&mut self, length: usize) -> Result<Option<Vec<u8>>, Thrown> {
        let end = length.min(self.contents.len());
        Ok(Some(self.contents.drain(..end).collect()))
    }

    fn write(&mut self, _data: &[u8]) -> Result<Option<i64>, Thrown> {
        Ok(None)
    }

    fn eof(&mut self) -> Result<bool, Thrown> {
        Ok(self.contents.is_empty())
    }

    fn tell(&mut self) -> Option<i64> {
        None
    }

    fn seek(&mut self, _offset: i64, _whence: i64) -> Result<i64, Thrown> {
        Ok(-1)
    }

    fn contents(&mut self, length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        self.read(length.unwrap_or(usize::MAX))
    }

    fn meta_data(&mut self) -> PhpArray {
        let mut meta = PhpArray::new();
        meta.insert("timed_out", Value::Bool(false));
        meta.insert("mode", Value::from(self.mode));
        meta.insert("seekable", Value::Bool(self.seekable));
        meta
    }
}

/// PHP's `\Fiber`, whose call stack is that of a thread: only one of the two
/// runs at a time.
pub struct Fiber<T> {
    resume: Sender<()>,
    suspended: Receiver<()>,
    thread: JoinHandle<T>,
}

/// `Fiber::suspend()` of the fiber that owns it.
pub struct Suspend(Mutex<(Sender<()>, Receiver<()>)>);

impl Suspend {
    /// `Fiber::suspend()`: returns when the fiber is resumed.
    pub fn suspend(&self) {
        let channels = self.0.lock().unwrap();
        channels.0.send(()).unwrap();
        channels.1.recv().unwrap();
    }
}

impl<T: Send + 'static> Fiber<T> {
    /// `new Fiber($callback)` and `start()`: runs until the first
    /// `suspend()`.
    pub fn start(callback: impl FnOnce(Suspend) -> T + Send + 'static) -> Self {
        let (resume, resumed) = mpsc::channel();
        let (suspend, suspended) = mpsc::channel();
        let suspend = Suspend(Mutex::new((suspend, resumed)));
        let fiber = Self {
            resume,
            suspended,
            thread: thread::spawn(move || callback(suspend)),
        };
        fiber.suspended.recv().unwrap();
        fiber
    }

    /// `resume()` until the fiber ends, and `getReturn()`.
    pub fn finish(self) -> T {
        self.resume.send(()).unwrap();
        while self.suspended.recv().is_ok() {
            self.resume.send(()).unwrap();
        }
        self.thread.join().unwrap()
    }
}

/// A PHP object with a destructor that converts its `stream` to a string,
/// and the table that lets `unserialize()` make it and a stream class.
pub fn unserialize_in_an_object_with_a_destructor(
    allow: fn(&mut Classes),
    class: &str,
    property: &str,
    value: &Value,
) -> (Result<Option<Value>, Thrown>, usize) {
    #[derive(Debug)]
    struct CastOnDestruct(PhpArray, Arc<AtomicUsize>);

    impl Drop for CastOnDestruct {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl PhpObject for CastOnDestruct {
        fn class(&self) -> &'static str {
            "StringCastOnDestruct"
        }

        fn properties(&self) -> PhpArray {
            self.0.clone()
        }
    }

    let of_value = serialize(value);
    let stream = format!(
        "O:{}:\"{class}\":1:{{s:{}:\"{property}\";{}}}",
        class.len(),
        property.len(),
        String::from_utf8_lossy(of_value.as_bytes())
    );
    let payload = format!("O:20:\"StringCastOnDestruct\":1:{{s:6:\"stream\";{stream}}}");
    let destructed = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&destructed);
    let mut classes = Classes::new();
    classes.allow_with(
        "StringCastOnDestruct",
        Arc::new(move |p| Arc::new(CastOnDestruct(p, Arc::clone(&count)))),
    );
    allow(&mut classes);
    let constants = Registry::default();
    let result = Unserializer::new(&classes, &constants).unserialize(payload.as_bytes());
    (result, destructed.load(Ordering::SeqCst))
}

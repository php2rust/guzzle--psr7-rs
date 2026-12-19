//! Port of FnStream.php: a stream whose methods are callables.
//!
//! PHP keys the callables by method name (`['read' => fn ($length) =>
//! ...]`); here [`FnMethods`] has one slot per method, set with the
//! builder method of the same name. A slot that is not set throws
//! `BadMethodCallException` when the method is called, as upstream's
//! `__get()` does. A callable returns `Err` where PHP's would throw.
//!
//! The PSR trait methods that cannot fail (`eof()`, `getMetadata()` and
//! the others) drop what the callable throws; the `try_*` methods give
//! it, as PHP throws it.
//!
//! Upstream: guzzlehttp/psr7 src/FnStream.php

#![expect(
    clippy::disallowed_types,
    reason = "a stream is a shared PSR-7 handle, and a callable runs after the stream's lock is released"
)]

use std::sync::{Arc, Mutex};

use php_value::stream::Resource;
use php_value::{PhpArray, PhpString, Thrown, Value};
use psr_http_message::{Stream as PsrStream, StreamInterface, Whence};

use crate::diagnostic_value::escape;
use crate::exception;
use crate::lock::lock;
use crate::non_serializable_stream_trait::NonSerializableStreamTrait;

/// A callable with no arguments.
pub type Nullary<T> = dyn Fn() -> Result<T, Thrown> + Send + Sync;
/// `seek(int $offset, int $whence)`.
pub type SeekFn = dyn Fn(i64, Whence) -> Result<(), Thrown> + Send + Sync;
/// `write(string $string): int`.
pub type WriteFn = dyn Fn(&[u8]) -> Result<i64, Thrown> + Send + Sync;
/// `read(int $length): string`.
pub type ReadFn = dyn Fn(i64) -> Result<PhpString, Thrown> + Send + Sync;
/// `getMetadata(?string $key)`.
pub type MetadataFn = dyn Fn(Option<&[u8]>) -> Result<Value, Thrown> + Send + Sync;

/// A slot: the callable, shared so that it runs without the stream's lock
/// held (a callable may use the stream).
type Slot<F> = Option<Arc<F>>;

/// The callables of an [`FnStream`], by method name.
#[derive(Default, Clone)]
pub struct FnMethods {
    to_string: Slot<Nullary<PhpString>>,
    close: Slot<Nullary<()>>,
    detach: Slot<Nullary<Option<Resource>>>,
    rewind: Slot<Nullary<()>>,
    get_size: Slot<Nullary<Option<i64>>>,
    tell: Slot<Nullary<i64>>,
    eof: Slot<Nullary<bool>>,
    is_seekable: Slot<Nullary<bool>>,
    seek: Slot<SeekFn>,
    is_writable: Slot<Nullary<bool>>,
    write: Slot<WriteFn>,
    is_readable: Slot<Nullary<bool>>,
    read: Slot<ReadFn>,
    get_contents: Slot<Nullary<PhpString>>,
    get_metadata: Slot<MetadataFn>,
}

/// The builder methods of the slots whose callables take no argument.
macro_rules! nullary_setters {
    ($($(#[$doc:meta])* $name:ident -> $ret:ty;)*) => {
        $(
            $(#[$doc])*
            #[must_use]
            pub fn $name(
                mut self,
                f: impl Fn() -> Result<$ret, Thrown> + Send + Sync + 'static,
            ) -> Self {
                self.$name = Some(Arc::new(f) as Arc<Nullary<$ret>>);
                self
            }
        )*
    };
}

#[expect(
    clippy::wrong_self_convention,
    reason = "the builder methods are named after the PHP methods they set"
)]
impl FnMethods {
    /// No callables: `[]`.
    pub fn new() -> Self {
        Self::default()
    }

    nullary_setters! {
        /// `'__toString' => $fn`.
        to_string -> PhpString;
        /// `'close' => $fn`.
        close -> ();
        /// `'detach' => $fn`.
        detach -> Option<Resource>;
        /// `'rewind' => $fn`.
        rewind -> ();
        /// `'getSize' => $fn`.
        get_size -> Option<i64>;
        /// `'tell' => $fn`.
        tell -> i64;
        /// `'eof' => $fn`.
        eof -> bool;
        /// `'isSeekable' => $fn`.
        is_seekable -> bool;
        /// `'isWritable' => $fn`.
        is_writable -> bool;
        /// `'isReadable' => $fn`.
        is_readable -> bool;
        /// `'getContents' => $fn`.
        get_contents -> PhpString;
    }

    /// `'seek' => $fn`.
    #[must_use]
    pub fn seek(
        mut self,
        f: impl Fn(i64, Whence) -> Result<(), Thrown> + Send + Sync + 'static,
    ) -> Self {
        self.seek = Some(Arc::new(f) as Arc<SeekFn>);
        self
    }

    /// `'write' => $fn`.
    #[must_use]
    pub fn write(
        mut self,
        f: impl Fn(&[u8]) -> Result<i64, Thrown> + Send + Sync + 'static,
    ) -> Self {
        self.write = Some(Arc::new(f) as Arc<WriteFn>);
        self
    }

    /// `'read' => $fn`.
    #[must_use]
    pub fn read(
        mut self,
        f: impl Fn(i64) -> Result<PhpString, Thrown> + Send + Sync + 'static,
    ) -> Self {
        self.read = Some(Arc::new(f) as Arc<ReadFn>);
        self
    }

    /// `'getMetadata' => $fn`.
    #[must_use]
    pub fn get_metadata(
        mut self,
        f: impl Fn(Option<&[u8]>) -> Result<Value, Thrown> + Send + Sync + 'static,
    ) -> Self {
        self.get_metadata = Some(Arc::new(f) as Arc<MetadataFn>);
        self
    }

    /// `$methods + [$slot => [$stream, $slot], ...]`: every slot not set
    /// calls the method of `stream`.
    #[must_use]
    fn or_proxy(mut self, stream: &PsrStream) -> Self {
        macro_rules! proxy {
            ($slot:ident, $ty:ty, |$s:ident $(, $arg:ident: $arg_ty:ty)*| $body:expr) => {
                if self.$slot.is_none() {
                    let $s = stream.clone();
                    self.$slot = Some(Arc::new(move |$($arg: $arg_ty),*| $body) as Arc<$ty>);
                }
            };
        }
        proxy!(to_string, Nullary<PhpString>, |s| Ok(s.to_php_string()));
        proxy!(close, Nullary<()>, |s| s.close());
        proxy!(detach, Nullary<Option<Resource>>, |s| Ok(s.detach()));
        proxy!(rewind, Nullary<()>, |s| s.rewind());
        proxy!(get_size, Nullary<Option<i64>>, |s| s.get_size());
        proxy!(tell, Nullary<i64>, |s| s.tell());
        proxy!(eof, Nullary<bool>, |s| Ok(s.eof()));
        proxy!(is_seekable, Nullary<bool>, |s| Ok(s.is_seekable()));
        proxy!(seek, SeekFn, |s, offset: i64, whence: Whence| s
            .seek(offset, whence));
        proxy!(is_writable, Nullary<bool>, |s| Ok(s.is_writable()));
        proxy!(write, WriteFn, |s, string: &[u8]| s.write(string));
        proxy!(is_readable, Nullary<bool>, |s| Ok(s.is_readable()));
        proxy!(read, ReadFn, |s, length: i64| s.read(length));
        proxy!(get_contents, Nullary<PhpString>, |s| s.get_contents());
        proxy!(get_metadata, MetadataFn, |s, key: Option<&[u8]>| Ok(
            s.get_metadata(key)
        ));
        self
    }
}

#[derive(Clone)]
struct State {
    methods: FnMethods,
    detached: bool,
}

/// `GuzzleHttp\Psr7\FnStream`.
pub struct FnStream {
    state: Mutex<State>,
}

/// `BadMethodCallException`: the method has no callable.
fn not_implemented(name: &str) -> Thrown {
    exception::new(
        "BadMethodCallException",
        format!(
            "{}() is not implemented in the FnStream",
            escape(name.as_bytes())
        ),
    )
}

/// `Stream is detached`.
fn detached() -> Thrown {
    exception::runtime("Stream is detached")
}

impl FnStream {
    /// `GuzzleHttp\Psr7\FnStream`.
    pub const CLASS: &'static str = "GuzzleHttp\\Psr7\\FnStream";

    /// `new FnStream($methods)`.
    pub fn new(methods: FnMethods) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                methods,
                detached: false,
            }),
        })
    }

    /// `FnStream::decorate($stream, $methods)`: the slots of `methods`
    /// that are not set call the methods of `stream`.
    pub fn decorate(stream: &PsrStream, methods: FnMethods) -> Arc<Self> {
        Self::new(methods.or_proxy(stream))
    }

    /// The callable of a slot, or `BadMethodCallException`; with the
    /// lock released.
    fn callable<F: ?Sized>(
        &self,
        name: &str,
        pick: impl FnOnce(&FnMethods) -> &Slot<F>,
    ) -> Result<Arc<F>, Thrown> {
        pick(&lock(&self.state).methods)
            .clone()
            .ok_or_else(|| not_implemented(name))
    }

    fn is_detached(&self) -> bool {
        lock(&self.state).detached
    }

    fn assert_attached(&self) -> Result<(), Thrown> {
        if self.is_detached() {
            return Err(detached());
        }
        Ok(())
    }

    /// `__toString()`, with what it throws.
    pub fn try_to_string(&self) -> Result<PhpString, Thrown> {
        self.assert_attached()?;
        self.callable("__toString", |m| &m.to_string)?()
    }

    /// `detach()`, with what it throws. A failed detach leaves the stream
    /// attached.
    pub fn try_detach(&self) -> Result<Option<Resource>, Thrown> {
        if self.is_detached() {
            return Ok(None);
        }
        let result = self.callable("detach", |m| &m.detach)?()?;
        lock(&self.state).detached = true;
        Ok(result)
    }

    /// `eof()`, with what it throws.
    pub fn try_eof(&self) -> Result<bool, Thrown> {
        self.assert_attached()?;
        self.callable("eof", |m| &m.eof)?()
    }

    /// `isSeekable()`, with what it throws.
    pub fn try_is_seekable(&self) -> Result<bool, Thrown> {
        if self.is_detached() {
            return Ok(false);
        }
        self.callable("isSeekable", |m| &m.is_seekable)?()
    }

    /// `isWritable()`, with what it throws.
    pub fn try_is_writable(&self) -> Result<bool, Thrown> {
        if self.is_detached() {
            return Ok(false);
        }
        self.callable("isWritable", |m| &m.is_writable)?()
    }

    /// `isReadable()`, with what it throws.
    pub fn try_is_readable(&self) -> Result<bool, Thrown> {
        if self.is_detached() {
            return Ok(false);
        }
        self.callable("isReadable", |m| &m.is_readable)?()
    }

    /// `getMetadata($key)`, with what it throws.
    pub fn try_get_metadata(&self, key: Option<&[u8]>) -> Result<Value, Thrown> {
        if self.is_detached() {
            return Ok(key.map_or_else(|| Value::Array(PhpArray::new()), |_| Value::Null));
        }
        self.callable("getMetadata", |m| &m.get_metadata)?(key)
    }
}

impl Drop for FnStream {
    /// `__destruct()`: closes the stream when it has a close callable;
    /// what that throws is dropped.
    fn drop(&mut self) {
        let has_close = {
            let state = lock(&self.state);
            !state.detached && state.methods.close.is_some()
        };
        if has_close {
            let _ = self.close();
        }
    }
}

impl NonSerializableStreamTrait for FnStream {
    const CLASS: &'static str = Self::CLASS;
}

impl StreamInterface for FnStream {
    fn to_php_string(&self) -> PhpString {
        self.try_to_string().unwrap_or_default()
    }

    /// The stream is detached before the callable runs: a failed close is
    /// not tried again.
    fn close(&self) -> Result<(), Thrown> {
        if self.is_detached() {
            return Ok(());
        }
        let close = self.callable("close", |m| &m.close)?;
        lock(&self.state).detached = true;
        close()
    }

    fn detach(&self) -> Option<Resource> {
        self.try_detach().ok().flatten()
    }

    /// A copy has the same callables; when its `detach` throws, its
    /// destructor calls `close`.
    fn detach_clone(&self) -> Result<Option<Resource>, Thrown> {
        let copy = Self {
            state: Mutex::new(lock(&self.state).clone()),
        };
        copy.try_detach()
    }

    fn get_size(&self) -> Result<Option<i64>, Thrown> {
        if self.is_detached() {
            return Ok(None);
        }
        self.callable("getSize", |m| &m.get_size)?()
    }

    fn tell(&self) -> Result<i64, Thrown> {
        self.assert_attached()?;
        self.callable("tell", |m| &m.tell)?()
    }

    /// An `eof()` that throws ends the stream.
    fn eof(&self) -> bool {
        self.try_eof().unwrap_or(true)
    }

    fn is_seekable(&self) -> bool {
        self.try_is_seekable().unwrap_or(false)
    }

    fn seek(&self, offset: i64, whence: Whence) -> Result<(), Thrown> {
        self.assert_attached()?;
        self.callable("seek", |m| &m.seek)?(offset, whence)
    }

    fn rewind(&self) -> Result<(), Thrown> {
        self.assert_attached()?;
        self.callable("rewind", |m| &m.rewind)?()
    }

    fn is_writable(&self) -> bool {
        self.try_is_writable().unwrap_or(false)
    }

    fn write(&self, string: &[u8]) -> Result<i64, Thrown> {
        self.assert_attached()?;
        self.callable("write", |m| &m.write)?(string)
    }

    fn is_readable(&self) -> bool {
        self.try_is_readable().unwrap_or(false)
    }

    fn read(&self, length: i64) -> Result<PhpString, Thrown> {
        self.assert_attached()?;
        if length < 0 {
            return Err(exception::runtime("Length parameter cannot be negative"));
        }
        self.callable("read", |m| &m.read)?(length)
    }

    fn get_contents(&self) -> Result<PhpString, Thrown> {
        self.assert_attached()?;
        self.callable("getContents", |m| &m.get_contents)?()
    }

    /// A `getMetadata()` that throws gives `null`.
    fn get_metadata(&self, key: Option<&[u8]>) -> Value {
        self.try_get_metadata(key).unwrap_or(Value::Null)
    }
}

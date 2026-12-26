# Differences from PHP

This is the list of the known differences between `php2rs-guzzle-psr7` and `guzzlehttp/psr7` 3.7.0.
Each one has its reason, and the test that fixes the behaviour of the port.
"Types" in the last column means that the compiler enforces it.

Review: the list was made from the source, the notes and the tests of the port on
2026-12-26. It waits for the approval of the owner.

| No. | In PHP | In this port | Reason | Test |
|---|---|---|---|---|
| 1 | `eof()`, `detach()`, `isSeekable()`, `isWritable()`, `isReadable()` and `getMetadata()` can throw, for example in an `FnStream` or on a detached stream. | The trait methods give the answer of a closed stream (`eof()` is true; the others are false or null). `Stream`, `FnStream`, `CachingStream` and `LimitStream` have `try_*` methods that give the exception. | These methods of the PSR-7 trait have no `Result`. | `fn_stream_test.rs`, `stream_test.rs` |
| 2 | A `with*()` method that changes nothing returns the same message object. | It returns an equal copy with the same body and URI handles. | A message is a Rust value. | `request_test.rs`, `response_test.rs` |
| 3 | `ServerRequest::fromGlobals()` reads the superglobals and `php://input`. | The caller gives them (`Globals`), with the text of `php://input`. | Rust has no superglobals. | `server_request_test.rs` |
| 4 | `moveTo()` uses `move_uploaded_file()` in a web server and `rename()` on the command line. | It always uses `rename()`. | A Rust process has no list of uploaded files. | `uploaded_file_test.rs` |
| 5 | `ErrorScope::getErrors()` gives the file and the line of each error. | The file is `''` and the line is 0. | The port has no PHP file and line. | `error_scope_test.rs::test_returns_the_captured_errors_in_order` |
| 6 | `Utils::hash()` has each algorithm of the hash extension. | It has md5, sha1, the sha2 family, crc32b, xxh64, xxh3 and xxh128. Another PHP algorithm is an `Error`. | compatibility-tools has these algorithms only. | `utils_test.rs::hash_refuses_an_algorithm_it_does_not_have` |
| 7 | `InflateStream` uses the `zlib.inflate` filter, which gives a notice for damaged data. | It decompresses the data itself. The read fails as in PHP, but there is no notice. | The port has no stream filters. | `inflate_stream_test.rs` |
| 8 | `StreamWrapper` keeps the stream usable when PHP takes its resource (`stream_cast()`). | This works for the streams of this package. A stream of another crate that does not have `detach_clone()` gives a `LogicException`. | A copy of a Rust handle is the same stream. | `stream_wrapper_test.rs` |
| 9 | `StreamWrapper::register()` is for the whole process. | It is for one thread. An open resource works on each thread. | compatibility-tools keeps the wrappers for each thread, as for a PHP request. | `stream_wrapper_test.rs` |
| 10 | `unserialize()` finds the class of a stream, and the class throws a `LogicException`. | `unserialize()` knows only the classes in its table. `allow_class()` of a stream type adds the class, which then throws the same exception. | The port of `unserialize()` never makes an object of a class that the caller did not allow. | `fn_stream_test.rs`, `lazy_open_stream_test.rs`, `pump_stream_test.rs` |
| 11 | `serialize()` of a stream names its class in the message (`GuzzleHttp\Psr7\Stream should never be serialized`). | The method `serialize()` of a stream type gives this message. For a stream inside a PHP value, the message names `StreamInterface`. | A stream handle does not know its class name. | `non_serializable_stream_trait_test.rs` |
| 12 | `Message::toString()` finds out if the message is a request or a response. | The caller says it (`AnyMessage`). | Rust has no `instanceof` for traits. | `message_test.rs` |
| 13 | `fstat()` gives the size of each stream. | For a stream of another crate without `fstat()`, the size is the end offset, which the port finds with a seek. It puts the position back. | Such a stream does not have to answer `fstat()`. | `stream_test.rs` |
| 14 | An exception of each class finds its parent classes. | The port knows the parents of the exceptions of PHP and of this package. An exception of an unknown class is an `\Exception` only, so `catch (\RuntimeException)` does not find it. | A thrown exception carries only the name of its class. | `exception.rs` (`PARENTS`) |
| 15 | `idn_to_ascii()` uses the ICU version of the PHP installation, and obeys `intl.use_exceptions`. | It answers as PHP 8.4.27 with ICU 72.1, without that setting. A newer ICU differs for some characters. | The Unicode data are fixed in the port. | compatibility-tools, `intl` tests |
| 16 | `seek()` with a `$whence` that is not valid throws an `InvalidArgumentException`. | `Whence` has only the three valid values. The upstream test is n/a. | Rust types. | Types |

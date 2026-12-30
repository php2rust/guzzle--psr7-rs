<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# guzzlehttp/psr7

A port of `guzzlehttp/psr7` 3.8.0 (`82a3b59c`). MIT; guzzlehttp/psr7 copyright Michael Dowling, Graham Campbell and the other
authors in `LICENSE-UPSTREAM`. Unofficial, not affiliated with
or endorsed by the Guzzle project.

PSR-7 requests, responses, URIs, uploaded files and streams, the stream
decorators, the PSR-17 factory `HttpFactory`, and the helpers of `Utils`,
`Message`, `Header`, `Query` and `MimeType`. It implements the traits of
`php2rs-php-fig-http-message` and `php2rs-php-fig-http-factory`. Byte strings
are `&[u8]` and `PhpString`; errors are the exceptions of upstream, as `Thrown`.

Upstream tests: 982, of which 978 are ported and 4 are not applicable. The differences from PHP, with their reasons and tests, are in
[`docs/differences.md`](https://github.com/php2rust/guzzle--psr7-rs/blob/main/docs/differences.md).

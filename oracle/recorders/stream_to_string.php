<?php
// Records what (string) $stream gives or throws for every stream class, and
// Message::toString() of a body that throws, for the Rust test
// stream_to_string_test.rs.
//
//   php oracle/recorders/stream_to_string.php > crates/psr7/tests/data/stream_to_string.json
//
// The classes are autoloaded from upstream/ (psr/http-message 2.0, 402d35bc,
// cloned to upstream/psr/http-message).

use GuzzleHttp\Psr7\AppendStream;
use GuzzleHttp\Psr7\BufferStream;
use GuzzleHttp\Psr7\CachingStream;
use GuzzleHttp\Psr7\DroppingStream;
use GuzzleHttp\Psr7\FnStream;
use GuzzleHttp\Psr7\InflateStream;
use GuzzleHttp\Psr7\LazyOpenStream;
use GuzzleHttp\Psr7\LimitStream;
use GuzzleHttp\Psr7\Message;
use GuzzleHttp\Psr7\MultipartStream;
use GuzzleHttp\Psr7\NoSeekStream;
use GuzzleHttp\Psr7\PumpStream;
use GuzzleHttp\Psr7\ReadFailureCapturingStream;
use GuzzleHttp\Psr7\Response;
use GuzzleHttp\Psr7\Stream;
use GuzzleHttp\Psr7\Utils;

spl_autoload_register(function (string $name): void {
    foreach (['GuzzleHttp\\Psr7\\' => 'guzzlehttp/psr7/src/', 'Psr\\Http\\Message\\' => 'psr/http-message/src/'] as $prefix => $dir) {
        if (str_starts_with($name, $prefix)) {
            require __DIR__ . '/../../upstream/' . $dir . str_replace('\\', '/', substr($name, strlen($prefix))) . '.php';
        }
    }
});

/** A readable stream whose read() and getContents() throw. */
function broken(bool $seekable = true): FnStream
{
    $throw = fn () => throw new \DomainException('For test.', 5);

    return FnStream::decorate(Utils::streamFor('body'), [
        'read' => $throw,
        'getContents' => $throw,
        '__toString' => $throw,
        'isSeekable' => fn () => $seekable,
    ]);
}

function unseekable(): FnStream
{
    return FnStream::decorate(Utils::streamFor('body'), [
        'seek' => fn () => throw new \DomainException('For seek.', 6),
    ]);
}

$cases = [
    'Stream' => fn () => Utils::streamFor('body'),
    'Stream, detached' => function () {
        $stream = Utils::streamFor('body');
        $stream->detach();

        return $stream;
    },
    'Stream, closed' => function () {
        $stream = Utils::streamFor('body');
        $stream->close();

        return $stream;
    },
    'Stream, write only' => fn () => new Stream(fopen(sys_get_temp_dir() . '/stream-to-string', 'w')),
    'FnStream' => fn () => broken(),
    'FnStream, no method' => fn () => new FnStream([]),
    'AppendStream' => fn () => new AppendStream([broken()]),
    'AppendStream, not seekable' => fn () => new AppendStream([broken(false)]),
    'BufferStream' => function () {
        $stream = new BufferStream();
        $stream->write('body');

        return $stream;
    },
    'CachingStream' => fn () => new CachingStream(broken()),
    'DroppingStream' => fn () => new DroppingStream(broken(), 10),
    'DroppingStream, seek' => fn () => new DroppingStream(unseekable(), 10),
    'InflateStream' => fn () => new InflateStream(broken(false)),
    'LazyOpenStream' => fn () => new LazyOpenStream('/no/such/file', 'r'),
    'LimitStream' => fn () => new LimitStream(broken(), 3),
    'MultipartStream' => fn () => new MultipartStream([['name' => 'a', 'contents' => broken()]], 'boundary'),
    'NoSeekStream' => fn () => new NoSeekStream(broken()),
    'NoSeekStream, seek' => fn () => new NoSeekStream(unseekable()),
    'PumpStream' => fn () => new PumpStream(fn () => throw new \DomainException('For test.', 5)),
    'ReadFailureCapturingStream' => fn () => new ReadFailureCapturingStream(broken()),
    'ReadFailureCapturingStream, seek' => fn () => new ReadFailureCapturingStream(unseekable()),
    'Message::toString()' => fn () => new class {
        public function __toString(): string
        {
            return Message::toString(new Response(200, [], broken()));
        }
    },
];

$results = [];
foreach ($cases as $name => $make) {
    $stream = $make();
    try {
        $results[$name] = ['string' => (string) $stream];
    } catch (\Throwable $e) {
        $results[$name] = ['class' => get_class($e), 'message' => $e->getMessage(), 'code' => $e->getCode()];
    }
}
echo json_encode($results, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";

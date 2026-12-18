<?php
// Records the data providers of upstream test classes as JSON, for the
// Rust tests that run the same cases.
//
//   php oracle/recorders/providers.php UriTest > crates/psr7/tests/data/providers/UriTest.json
//   php oracle/recorders/providers.php ServerRequestTest PROVIDER... > ...
//
// With provider names after the class, only those are recorded (for a
// class whose other providers build objects).
//
// The test file is loaded against a stub PHPUnit TestCase, with the package
// classes autoloaded from upstream/ (psr/http-message 2.0, 402d35bc, cloned
// to upstream/psr/http-message for classes that extend Uri). Providers in
// the recorded classes build only scalars, arrays and stdClass objects.
// A string that is not valid UTF-8 is written as {"__hex": "..."}, a float
// that JSON cannot hold as {"__float": "INF" | "-INF" | "NAN"}, an array as
// {"__array": [[key, value], ...]} and a stdClass as {"__stdClass": <its
// properties>}.

namespace PHPUnit\Framework {
    abstract class TestCase
    {
    }
}

namespace {
    $class = $argv[1] ?? '';
    $file = __DIR__ . "/../../upstream/guzzlehttp/psr7/tests/$class.php";
    if ($class === '' || !is_file($file)) {
        fwrite(STDERR, "usage: php providers.php TEST_CLASS [PROVIDER...]\n");
        exit(2);
    }
    spl_autoload_register(function (string $name): void {
        foreach (['GuzzleHttp\\Psr7\\' => 'guzzlehttp/psr7/src/', 'Psr\\Http\\Message\\' => 'psr/http-message/src/'] as $prefix => $dir) {
            if (str_starts_with($name, $prefix)) {
                require __DIR__ . '/../../upstream/' . $dir . str_replace('\\', '/', substr($name, strlen($prefix))) . '.php';
            }
        }
    });
    require $file;
    $reflection = new ReflectionClass("GuzzleHttp\\Tests\\Psr7\\$class");
    $source = file_get_contents($file);
    preg_match_all('/@dataProvider\s+(\w+)|#\[DataProvider\(\'(\w+)\'\)\]/', $source, $matches);
    $names = array_values(array_unique(array_filter(array_merge($matches[1], $matches[2]))));
    if (count($argv) > 2) {
        $names = array_values(array_intersect($names, array_slice($argv, 2)));
    }
    sort($names);

    function encode(mixed $value): mixed
    {
        if (is_string($value)) {
            return mb_check_encoding($value, 'UTF-8') ? $value : ['__hex' => bin2hex($value)];
        }
        if (is_float($value) && !is_finite($value)) {
            return ['__float' => is_nan($value) ? 'NAN' : ($value > 0 ? 'INF' : '-INF')];
        }
        if (is_array($value)) {
            $out = [];
            foreach ($value as $k => $v) {
                $out[] = [encode($k), encode($v)];
            }
            return ['__array' => $out];
        }
        if ($value instanceof stdClass) {
            return ['__stdClass' => encode((array) $value)];
        }
        if (is_object($value)) {
            throw new RuntimeException('objects are not recorded: ' . get_class($value));
        }
        return $value;
    }

    $providers = [];
    foreach ($names as $name) {
        $cases = [];
        foreach ($reflection->getMethod($name)->invoke(null) as $case => $args) {
            $cases[] = ['name' => (string) $case, 'args' => array_map('encode', $args)];
        }
        $providers[$name] = $cases;
    }
    ini_set('serialize_precision', '-1');
    echo json_encode($providers, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR), "\n";
}

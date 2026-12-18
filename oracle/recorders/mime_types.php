<?php
// Writes MimeType::MIME_TYPES as the data table crates/psr7/src/mime_types.tsv
// reads: one "extension<TAB>MIME type" line per entry, in upstream's order.
//
//   php oracle/recorders/mime_types.php > crates/psr7/src/mime_types.tsv

require __DIR__ . '/../../upstream/guzzlehttp/psr7/src/MimeType.php';

$types = (new ReflectionClassConstant(GuzzleHttp\Psr7\MimeType::class, 'MIME_TYPES'))->getValue();
echo "# MimeType::MIME_TYPES of guzzlehttp/psr7 src/MimeType.php: extension\tMIME type\n";
foreach ($types as $extension => $type) {
    echo $extension, "\t", $type, "\n";
}

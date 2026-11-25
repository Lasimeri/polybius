# lane f11 status

Tests: `ZC_LANE=f11 timeout 250 ./x test -p zc-libs -- encoding:: glob:: ignore:: image:: zip:: fsx:: codec:: ids::`
ends with `test result: ok. 98 passed; 0 failed`. `ZC_LANE=f11 ./x mine -p zc-libs` shows no
diagnostics in the lane's files; `./x clippy -p zc-libs --all-targets` shows none in them either.

codec.rs: done (617 lines, 9 tests). Base64 standard and URL-safe, padded and not, strict and the lenient decoder of Node's Buffer, hex strict and lenient, slice-by-8 CRC-32.
ids.rs: done (289 lines, 6 tests). UUID v4 and v7 (layout pinned against shared/src/uuid.ts run under bun), random bytes, hex and base64url tokens, nanoid.
fsx.rs: done (1555 lines, 19 tests). Atomic writes, the `<file>.lock` directory lock protocol of atomicFileLock.ts with stale and ownerless reclaim, in-process FIFO, home_dir, expand_tilde.
zip.rs: done (2819 lines, 22 tests). yauzl-style reader and yazl-style writer; stored entries, DOS-only, streamed and forced-ZIP64 archives are byte-identical to yazl output (pinned hex); yauzl error messages pinned; extraction with limits.
ignore.rs: done (1309 lines, 7 tests). The 16 replacers of `ignore` 5.3.2 ported one by one; 130 patterns checked for the regular expression source and for 44 paths against the real package; nested rule files added.
glob.rs: done (1212 lines, 9 tests). `Glob::zcode` is an exact port of the adapter matcher (44 patterns x 37 paths pinned against a verbatim copy of the TypeScript); `Glob::new` is the fuller syntax; walker and `search_files`.
image.rs: done (1424 lines, 17 tests). Size and quality ladder of jimp-compression.ts (steps, scales, edges, order of candidates pinned by a trace), budget test, WebP passthrough, error codes and messages.
encoding.rs: done (1700 lines, 9 tests). See the scope notes below.

## Not covered (reported, not hidden)

- zip: no encryption (traditional or strong), no multi-disk archives, no compression method other than stored and deflate (the same as yauzl).
  CRC-32 is only checked when `ZipOptions::verify_crc32` is set (yauzl never checks it).
- ignore: `ignores` returns false for the paths the package rejects with an exception (`try_ignores` returns the error). A rule whose regular expression zc-regex cannot build is an error from `add`; none of the 130 test patterns does that. The lookahead at the end of every rule is written as a consuming group (equivalent for a boolean test).
- glob: no numeric brace ranges (`{1..3}`), no POSIX classes, wildcards also match dot files, directories that cannot be read are skipped and counted where the TypeScript walker fails the whole search, `localeCompare` is approximated by comparing lower-cased paths.
- image: BMP and TIFF are not decoded (Jimp reads them; the enabled `image` features are PNG, JPEG, GIF and WebP). Encoded bytes differ from Jimp's (other encoders, other Catmull-Rom filter), so a candidate within a few bytes of a budget can decide differently; the decisions, limits and order are the same. Not verified against Jimp byte for byte, by design.
- encoding: GB2312, GBK and GB18030 are implemented in full because `FileSystemTextEncoding` names them and text-metadata.ts calls iconv on them (the GB tables are stored as 24 KiB of compact ASCII text expanded on first use, checked by FNV checksums against iconv-lite's own tables). Single-byte code pages are cut to cp437, cp850, cp866, windows-1252 and ISO-8859-1 (the pages exec/outputEncoding.ts and the tests name). NOT implemented: Shift_JIS/cp932, cp949, Big5, EUC-JP, the other single-byte pages, UTF-32, UTF-7, CESU-8; `encoding_exists` says false for them where iconv-lite says true. All of those are reachable only through the win32 branch of exec/outputEncoding.ts.
  A GB18030 four-byte code pointing past U+10FFFF decodes to U+FFFD (JavaScript yields lone surrogates).
- fsx: the test-only `beforeRename`/`runRename` hooks and fault injection of atomicFileUtils.ts are not ported; rename retries on EPERM/EBUSY/EACCES are off by default on unix (they are real permission errors there) and on by default on Windows.

## Unverified

- Everything ran on this machine (Linux, glibc, tzdata present). The DOS time zone tests use UTC; the local-time path (`localtime_r`, `mktime`) is only checked for the year.
- Nothing here was run on the GPU rack or the Phi cards; none of it depends on them.
- Lock behaviour between a Rust process and a Node process was not tried (the protocol is ported from the source and tested between Rust threads and with hand-built lock directories).

# Wave F: the foundation crates

These crates have no TypeScript file to port; they replace npm packages and Node APIs that the ZCodium code leans on. Every later lane builds on them, so their public API below is a contract: implement at least these items with these names and signatures. You may add items. `docs/PORTING.md` applies in full (sections 1, 5, 6, 8 above all).

Reference sources (read-only): the npm packages actually used by ZCodium are unpacked under `REF = /media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/<package>`; the ZCodium code that calls them is under `/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium`. Behaviour must match the package as ZCodium uses it; grep the callers first, then read the package source. Do not run package scripts; you may run `bun <file>` on a script you wrote in `lanes/<lane>/` to observe the reference behaviour and copy results into tests.

Already written (coordinator): `zc_rt::{CancelToken, CancelGuard, CancelReason, RtError, RtResult, Clock, SystemClock, FakeClock, Scheduled, Mailbox, Sender, mailbox}`. Read `crates/zc-rt/src` before you start.

Every public item has a doc comment; every module has unit tests in the same file; no test may sleep longer than 200 ms or touch the network (loopback sockets are fine).

## f01: zc-rt, second half (`latch.rs`, `par.rs`, `registry.rs`, `ctx.rs`)

- `latch.rs`: `Latch` (one-shot flag: `set()`, `is_set()`, `wait(&CancelToken) -> RtResult<()>`); `Deferred<T>` (a promise: `deferred() -> (Resolver<T>, Deferred<T>)`, `Resolver::resolve(T)`, `Deferred::wait(self, &CancelToken) -> RtResult<T>`, `Err(Closed)` when the resolver is dropped unresolved).
- `par.rs`: `par_map<T, R>(items: Vec<T>, limit: usize, f: impl Fn(T) -> R + Sync) -> Vec<R>` on scoped threads, results in input order, at most `limit` at once (the port of `Promise.all` with a concurrency limit); `par_try_map` that stops handing out work after the first `Err` and returns it.
- `registry.rs`: `spawn(name: &str, f) -> Handle` for every thread of the program; `Handle::join(self) -> thread::Result<T>`; `shutdown(grace: Duration) -> usize` joins all finished threads, waits up to `grace` for the rest and returns how many are still running; `live() -> Vec<String>` (names). Threads get the given name.
- `ctx.rs`: `Ctx { trace_id: String, session_id: Option<String>, cancel: CancelToken, clock: Arc<dyn Clock> }` with `Ctx::new(clock)`, `child()` (child cancel token, same ids), `with_cancel(token)`. Cheap to clone.

## f02: zc-rt, operating system side (`child.rs`, `signal.rs`, `poll.rs`, `pty.rs`)

Reference: `ZCodium/apps/zcode-cli/packages/adapters/src/exec/` (`node-execution-adapter-run.ts`, `process-tree.ts`).
- `child.rs`: `ChildSpec { program, args, cwd, env: Vec<(String,String)>, clear_env: bool, stdin: Option<Vec<u8>>, new_process_group: bool, max_output_bytes: usize }`; `run_child(&ChildSpec, &CancelToken, timeout: Option<Duration>, clock: &dyn Clock) -> RtResult<ChildOutput>` where `ChildOutput { status: Option<i32>, signal: Option<i32>, stdout: Vec<u8>, stderr: Vec<u8>, truncated: bool, timed_out: bool }`: both pipes are drained on their own threads, output beyond the cap is dropped (flagged), cancellation or timeout kills the whole process group (SIGTERM, then SIGKILL after 2 s) and still returns what was captured. `spawn_child(&ChildSpec) -> RtResult<RunningChild>` for long-lived children: `stdin()`, a `Mailbox<ChildEvent>` of `Stdout(Vec<u8>) | Stderr(Vec<u8>) | Exit{status, signal}`, `kill_tree()`, `pid()`.
- `signal.rs`: `SignalPipe::install(&[c_int]) -> RtResult<SignalPipe>`: handlers write the signal number to a self-pipe (async-signal-safe); `fd()`, `drain() -> Vec<c_int>`. Covers SIGINT, SIGTERM, SIGHUP, SIGWINCH, SIGPIPE-ignore helper `ignore_sigpipe()`.
- `poll.rs`: `poll_fds(fds: &[(RawFd, Interest)], timeout: Option<Duration>) -> RtResult<Vec<Ready>>` over `libc::poll`, retrying on EINTR.
- `pty.rs`: `Pty::spawn(&ChildSpec, rows, cols) -> RtResult<Pty>` (`forkpty` or `openpty` + `setsid`), `read(&mut [u8])`, `write(&[u8])`, `resize(rows, cols)`, `master_fd()`, `kill()`, `wait()`.

## f03: zc-json and zc-regex

zc-json (`value.rs`, `number.rs`, `utf16.rs`, `date.rs`, `stringify.rs`, `merge.rs`, `maybe.rs`):
- `value.rs`: re-export `serde_json::{Value, Map, json}`; `get_path(&Value, &[&str]) -> Option<&Value>`; `type_name(&Value) -> &'static str` with JS `typeof`-style names (`"object"`, `"array"`, `"null"`, ...).
- `number.rs`: `to_js_string(f64) -> String` exactly as JS `String(n)` (shortest round-trip digits, `1e21` switch, `-0` prints `0`, `NaN`, `Infinity`); `is_safe_integer(f64)`; `parse_js_number(&str) -> f64` as JS `Number(s)`; `parse_int(&str, radix)` and `parse_float(&str)` as the JS globals.
- `utf16.rs`: `len(&str) -> usize` (UTF-16 units), `slice(&str, start, end) -> String` as JS `.slice` (lone surrogates become U+FFFD), `truncate(&str, max_units) -> &str` never splitting a pair, `char_index_to_utf16`, `utf16_to_byte_index`.
- `date.rs`: `to_iso(ms: i64) -> String` as `Date.prototype.toISOString`; `parse_iso(&str) -> Option<i64>` accepting what `Date.parse` accepts for ISO 8601 forms (date only, offsets, missing milliseconds); `civil_from_days` / `days_from_civil` helpers.
- `stringify.rs`: `to_string(&Value)`, `to_string_pretty(&Value, indent: usize)` byte-identical to `JSON.stringify(v)` and `JSON.stringify(v, null, indent)` (number printing through `number.rs`, key order preserved, same escaping, lone-surrogate handling).
- `merge.rs`: `merge_patch(target: &mut Value, patch: &Value)` (RFC 7386, as used by `packages/model-option-map`); `deep_equal`.
- `maybe.rs`: `Maybe<T> { Absent, Null, Value(T) }` with serde support for fields that distinguish missing from `null`.

zc-regex (`translate.rs`, `js_regex.rs`, `replace.rs`): JavaScript regular expressions on top of the `regex` crate.
- `JsRegex::new(pattern: &str, flags: &str) -> Result<JsRegex, RegexError>`: translates JS syntax (flags `i m s u g y`, `\d \w \s \b` with JS meaning: ASCII-only without `u`, `\s` including U+FEFF, named groups, `\uXXXX`, `\/`), and returns `RegexError::Unsupported { feature }` for lookbehind, lookahead and backreferences with a message that names the feature. `is_match`, `find(&str) -> Option<Match>`, `find_at`, `captures`, `find_iter`, `split`, `source()`, `flags()`.
- `replace.rs`: `replace(&self, text, replacement) / replace_all` with JS replacement patterns (`$1`, `$<name>`, `$&`, `` $` ``, `$'`, `$$`) and a closure form.
- Indices in matches are byte offsets plus helpers to convert to UTF-16 offsets (`zc_json::utf16`).

## f04: zc-schema, validation (`schema.rs`, `issue.rs`, `parse.rs`, `string.rs`, `number.rs`, `object.rs`, `union.rs`)

Reference: `REF/zod` (v4.6.5, the classic API) and how ZCodium uses it (`grep -rn "z\\." ZCodium/packages/shared/src | head`). A runtime mirror of zod, same combinators, same order, same error shape.
- `Schema` (cheap to clone, `Arc` inside) with constructors `string() number() boolean() null() unknown() any() never() literal(v) enum_(&[&str]) array(Schema) object(fields) strict_object(fields) record(key, value) union(vec) discriminated_union(key, vec) tuple(vec) lazy(fn) json() date() preprocess(f, schema)`.
- Methods, same meaning as zod: `optional() nullable() nullish() default_(Value) catch_(Value) describe(&str) readonly() strict() passthrough() strip() extend(fields) merge(&Schema) pick(&[&str]) omit(&[&str]) partial() array() or(Schema) and(Schema) refine(f, message) super_refine(f) transform(f)`; strings: `min max length trim to_lower_case regex(JsRegex) url uuid email datetime starts_with ends_with nonempty`; numbers: `int positive nonnegative negative finite min max gt gte lt lte multiple_of`; arrays: `min max length nonempty`.
- `fn parse(&self, input: &Value) -> Result<Value, SchemaError>` returns the output value (defaults applied, unknown keys stripped unless `passthrough`, `trim` applied, transforms run) or all issues; `safe_parse` returning both forms.
- `issue.rs`: `Issue { code: IssueCode, path: Vec<PathSegment>, message: String, extra: Map }`, `IssueCode` with zod's names (`invalid_type`, `too_small`, `too_big`, `invalid_format`, `unrecognized_keys`, `invalid_union`, `invalid_value`, `custom`, ...), and messages identical to zod 4.6.5's default English messages (observe them with bun, pin them in tests). `SchemaError { issues }` implements `Display` like `ZodError.message` (the JSON of the issues).
- Tests: for every combinator, cases copied from observed zod behaviour.

## f05: zc-schema, JSON Schema and typed access (`json_schema.rs`, `typed.rs`, `describe.rs`, `tests/zod_golden.rs`)

Reference: `REF/zod-to-json-schema` (3.25.2), `ZCodium/apps/zcode-cli/packages/contracts/src/tools/json-schema.ts`, `core/src/tool/json-schema.ts`.
- `json_schema.rs`: `to_json_schema(&Schema, &JsonSchemaOptions) -> Value` producing the same JSON, key for key and in the same key order, as `zodToJsonSchema` with the options ZCodium passes (read `json-schema.ts` for them), and `to_json_schema_native(&Schema)` for the one `z.toJSONSchema` caller.
- `typed.rs`: `from_value<T: DeserializeOwned>(Value) -> Result<T, SchemaError>` mapping serde errors to one `custom` issue; `parse_as<T>(&Schema, &Value) -> Result<T, SchemaError>` (validate, then deserialize).
- `describe.rs`: read access to a schema's structure (`kind()`, `fields()`, `inner()`, `description()`, checks) for f05 itself and for later tooling.
- `tests/zod_golden.rs`: at least 40 schemas taken from `ZCodium/apps/zcode-cli/packages/contracts/src/tools/*.ts` (the real tool input schemas: Read, Write, Edit, Bash, Grep, Glob, WebFetch, TodoWrite, Agent, AskUserQuestion, ...) written with `zc_schema`, each compared with the JSON that the real zod + zod-to-json-schema emit (generate it with a bun script in `lanes/f05/`, paste it into the test as a string literal).
- f04 owns the schema tree. Until its files exist, code against the constructor and method names listed under f04.

## f06: zc-term, kernel (`raw.rs`, `cell.rs`, `grid.rs`, `diff.rs`, `input.rs`, `event.rs`, `size.rs`, `term.rs`, `width.rs`)

std + libc only. This is the replacement for a terminal-UI library; no such crate may be used or imitated by copying.
- `raw.rs`: `RawMode::enter(fd) -> io::Result<RawMode>` (termios raw, restored on drop and by a panic hook), alternate screen, hide or show cursor, enable or disable SGR mouse (1000, 1002, 1003, 1006), bracketed paste (2004), focus events (1004), synchronized output (2026).
- `cell.rs`: `Color { Default, Indexed(u8), Rgb(u8,u8,u8) }`, `Attrs` bit set (bold, dim, italic, underline, reverse, strike), `Style { fg, bg, attrs }`, `Cell { text: compact grapheme (inline up to 8 bytes, else boxed), width: u8, style }`.
- `grid.rs`: `Grid::new(cols, rows)`, `resize`, `put(x, y, &str, Style) -> usize` (writes graphemes, handles wide cells and clipping, returns columns used), `fill`, `clear`, `cell(x, y)`.
- `diff.rs`: `diff(prev: &Grid, next: &Grid, out: &mut Vec<u8>)` emitting the minimal cursor moves, SGR changes and text to turn `prev` into `next`; `full(next, out)`. Start with the plain correct form; an optimised row-compare may be added only with a benchmark in the test module showing it is not slower.
- `input.rs`: `Decoder::feed(&[u8]) -> Vec<Event>` (incremental, handles split sequences and an escape timeout via `flush()`): printable text (UTF-8), control keys, CSI and SS3 keys with modifiers, kitty keyboard protocol CSI u, SGR mouse (press, release, drag, move, wheel), bracketed paste as one `Paste(String)`, focus in and out, device replies (cursor position, OSC 11 background colour).
- `event.rs`: `Event { Key(KeyEvent), Mouse(MouseEvent), Paste(String), Resize(u16,u16), Focus(bool), Reply(Reply) }`, `KeyEvent { code: KeyCode, mods: Mods }`.
- `size.rs`: `terminal_size(fd) -> (cols, rows)` via `TIOCGWINSZ`.
- `width.rs`: `grapheme_width(&str) -> usize`, `str_width`, grapheme iteration (via `unicode-segmentation` + `unicode-width`, with the emoji and ZWJ rules stated in a comment and tested).
- `term.rs`: `Terminal::open() -> io::Result<Terminal>` on `/dev/tty` or stdin/stdout: owns raw mode, the two grids, `draw(|grid| ..)`, `flush()` (one `write` per frame, wrapped in synchronized output), `poll_event(timeout) -> io::Result<Option<Event>>` (stdin and the SIGWINCH self-pipe through `zc_rt::poll`), `size()`.
- Tests drive `Decoder` and `diff` with byte fixtures; no test needs a real terminal.

## f07: zc-term, layout and widgets (`node.rs`, `layout.rs`, `paint.rs`, `wrap.rs`, `theme.rs`, `markdown.rs`, `widgets/{text,scroll,textarea,list}.rs`)

The model is immediate: each frame the application builds a `Node` tree from its state, `layout` assigns rectangles, `paint` writes cells into the `Grid` of f06.
- `node.rs`: `Node` tree with `Node::row(children)`, `column`, `text(spans)`, `boxed(border, child)`, `scroll(state, child)`, `spacer()`, `custom(painter)`; per-node `Size { Fixed(u16), Percent(u8), Flex(u16), Fit }` for both axes, padding, gap, alignment, an optional `id` for hit-testing.
- `layout.rs`: `layout(&Node, Rect) -> LayoutTree` (flexbox-like single-pass row/column distribution, `Fit` measured from content, min and max constraints); `hit_test(&LayoutTree, x, y) -> Option<NodeId>`.
- `paint.rs`: `paint(&LayoutTree, &mut Grid)` with clipping; borders (single, rounded, heavy, none), titles.
- `wrap.rs`: `wrap(spans, width) -> Vec<Line>` by grapheme and word, preserving styles, hard breaks, tab stops; `truncate_with_ellipsis`.
- `theme.rs`: `Theme` (named roles to styles), a dark and a light default.
- `markdown.rs`: `render(markdown: &str, width, &Theme) -> Vec<Line>` using `pulldown-cmark` events: headings, emphasis, lists (nested, ordered), block quotes, code blocks (fenced, language kept in the line metadata for a later highlighter), inline code, links (text plus URL), tables (column widths from content), rules. Streaming-safe: unfinished markdown must still render.
- `widgets/text.rs`: styled paragraphs. `widgets/scroll.rs`: `ScrollState` (offset, follow-tail, page and wheel handling), scrollbar. `widgets/list.rs`: selectable list with filtering and wrap-around. `widgets/textarea.rs`: multi-line editor state (`TextArea`): grapheme-correct cursor movement, selection, word and line motions, kill and yank, undo and redo, soft wrap, paste, history hook, `handle(&KeyEvent) -> Outcome`, `lines_for_render(width)`.
- f06 owns `Grid`, `Style`, `Event`; code against the names listed under f06.

## f08: zc-net, client side (`error.rs`, `url.rs`, `headers.rs`, `dns.rs`, `tls.rs`, `http1.rs`, `body.rs`, `client.rs`, `sse.rs`)

- `url.rs`: `Url::parse(&str)`, `join(&str)`, accessors, percent-encoding helpers, query builder, with WHATWG behaviour for http, https, ws, wss and file URLs as far as the callers need (grep `new URL(` in the adapters).
- `headers.rs`: case-insensitive ordered multimap `Headers`.
- `dns.rs`: `resolve(host, port, &CancelToken, timeout)` (getaddrinfo on a helper thread, cancellable), address ordering that interleaves IPv6 and IPv4.
- `tls.rs`: `TlsConfig::new(extra_ca_pem: Option<&[u8]>)` (rustls with ring, webpki-roots plus extra CAs), `connect(stream, host)`.
- `http1.rs`: request writer and response parser: status line, headers, `Content-Length`, chunked transfer (with trailers), `Connection: close`, `100 Continue`, limits on header size.
- `body.rs`: `Body` reader with `read(&mut [u8], &CancelToken)` and `read_to_end(limit)`. Requests send `Accept-Encoding: identity`; a compressed response body is rejected with a clear error.
- `client.rs`: `Client::new(ClientOptions { connect_timeout, idle_timeout, total_timeout, proxy: Option<ProxyConfig>, tls, user_agent })`, `send(Request, &CancelToken) -> Result<Response, NetError>`: connect with a race across addresses, keep-alive pool per host, cancellation by shutting down a cloned socket, timeouts through the given `Clock`. After a read returns, check the token before classifying an error as a network failure. Redirects only when asked.
- `sse.rs`: `SseParser::feed(&[u8]) -> Vec<SseEvent { event, data, id, retry }>` with the behaviour of `REF/eventsource-parser` (BOM, CR, LF, CRLF, comments, multi-line data, split chunks).
- `error.rs`: `NetError { Cancelled(CancelReason), Timeout(Phase), Dns, Connect, Tls, Protocol, Status.., Io }`.
- Tests against a loopback server written in the test module.

## f09: zc-net, proxy, server, WebSocket (`proxy.rs`, `server.rs`, `ws.rs`, `fetch.rs`)

Reference: `ZCodium/apps/zcode-cli/packages/adapters/src/network/`, `REF/proxy-agent` family.
- `proxy.rs`: `ProxyConfig::from_env(env)` and `from_settings(http_proxy, no_proxy)` with the `NO_PROXY` matching rules (domains, suffixes, CIDR, ports, `*`); HTTP `CONNECT` tunnelling (with basic auth), plain-HTTP proxying, SOCKS5 (no auth and username/password), returning a connected stream for f08's client.
- `server.rs`: a small blocking HTTP/1.1 server for loopback use (OAuth callbacks, the mock provider, webhooks): `Server::bind(addr) -> Server`, `local_addr()`, `serve(handler, &CancelToken)` with one thread per connection, request body limits, streaming responses (chunked and server-sent events).
- `ws.rs`: RFC 6455 client and server: handshake (`Sec-WebSocket-Accept` with ring SHA-1), frames, masking, fragmentation, ping and pong, close codes; `WebSocket::{send_text, send_binary, recv(&CancelToken), close}`.
- `fetch.rs`: the facade the ported code calls where TS calls `fetch`: `fetch(&Client, FetchRequest { method, url, headers, body, redirect }, &CancelToken) -> Result<FetchResponse, NetError>` with `status`, `headers`, `text()`, `json()`, `bytes()`, and a streaming body.
- f08 owns `Client`, `Headers`, `Url`, `NetError`; code against the names listed under f08.

## f10: zc-libs, text formats and time (`diff.rs`, `yaml.rs`, `toml.rs`, `semver.rs`, `cron.rs`, `tz.rs`)

- `diff.rs` (reference `REF/diff` 9.0.0): `diff_lines`, `diff_words`, `diff_chars`, `structured_patch(old_name, new_name, old, new, context) -> Patch { hunks }`, `create_two_files_patch`, `apply_patch(source, &Patch) -> Option<String>`, `parse_patch`, with jsdiff's hunk boundaries and "no newline at end of file" handling.
- `yaml.rs` (reference `REF/yaml` 2.9.0 as used for skill, command and agent front matter and config): `parse(&str) -> Result<Value, YamlError>` and `stringify(&Value)` for the subset in use: block maps and sequences, flow maps and sequences, plain, single and double quoted scalars, block scalars (`|`, `>` with chomping), comments, anchors are rejected with an error, YAML 1.2 core scalar typing; `split_front_matter(&str) -> (Option<&str>, &str)`.
- `toml.rs`: `parse(&str) -> Result<Value, TomlError>` for TOML 1.0 documents (tables, arrays of tables, inline tables, strings in all four forms, numbers, booleans, datetimes as strings) as needed to import Codex `config.toml`.
- `semver.rs` (reference `REF/semver`): `Version::parse`, ordering, `satisfies(version, range)` for the range forms the callers use (grep `semver` in the adapters and bootstrap).
- `cron.rs` (reference `REF/croner` 10.0.1 and `ZCodium/packages/services/src/session/automationCron.ts`): `Cron::parse(&str)`, `next_after(ms: i64, tz: &Tz) -> Option<i64>`, 5 and 6 field forms, lists, ranges, steps, names, `L`, DST gaps and overlaps handled as croner does.
- `tz.rs`: `Tz::local()`, `Tz::named(&str)` reading TZif files from `/usr/share/zoneinfo`, `offset_at(utc_ms) -> i32` seconds, `local_to_utc(civil) -> LocalResult`, `Tz::utc()`.

## f11: zc-libs, files and binary formats (`zip.rs`, `glob.rs`, `ignore.rs`, `encoding.rs`, `image.rs`, `ids.rs`, `fsx.rs`, `codec.rs`)

- `zip.rs` (reference `REF/yauzl`, `REF/yazl`): reader (central directory, stored and deflate entries through `miniz_oxide`, zip-slip safe entry names, size limits) and a writer (stored and deflate).
- `glob.rs`: `Glob::new(pattern)` with `*`, `**`, `?`, classes, braces, negation; `matches(path)`; a directory walker with a cancel token and limits.
- `ignore.rs` (reference `REF/ignore` 5.3.2): gitignore rule sets: `Ignore::add(&str)`, `ignores(path) -> bool`, negation, directory-only rules, anchoring, nested rule files.
- `encoding.rs` (reference `REF/iconv-lite` as used in `adapters/src/exec` and `fs`): decode and encode UTF-8 (lossy and strict), UTF-16LE and BE with BOM detection, Latin-1, plus the code pages the callers name (grep them); `detect_bom`.
- `image.rs` (reference `ZCodium/apps/zcode-cli/packages/adapters/src/image/jimp-compression.ts`): `probe(bytes) -> ImageInfo { format, width, height }`, `resize_to_fit(bytes, max_edge) -> Vec<u8>`, `compress_for_model(bytes, limits) -> CompressedImage` reproducing the JPEG quality and max-edge ladder of the reference, using the `image` crate (PNG, JPEG, GIF, WebP).
- `ids.rs`: `uuid_v4()`, `uuid_v7(now_ms)`, `random_bytes(n)` (libc `getrandom`), `random_base64url(n)`.
- `fsx.rs` (reference `ZCodium/packages/services/src/fs/atomicFileUtils.ts`): `atomic_write(path, bytes, mode)` (temp file in the same directory, fsync, rename), `FileLock::acquire(path, &CancelToken, timeout)` with the same lock-file protocol, `read_to_string_if_exists`, `home_dir()`, `expand_tilde`.
- `codec.rs`: base64 (standard and URL-safe, padded and not), hex, CRC-32 (IEEE), all hand-written and tested against known vectors.

## f12: small ported crates and the test kit

- Port, by the rules of `docs/PORTING.md`: `zc-option-map` (8 files, 867 lines, from `ZCodium/packages/model-option-map`), `zc-shared-types` (1 file), `zc-cua` (2 files). They use `zc_json::merge` (f03) and `zc_schema` (f04) where the TS uses JSON merge patch and zod; code against the names in this document.
- `zc-testkit` (`pty_driver.rs`, `golden.rs`): `PtyDriver::spawn(program, args, rows, cols)` over `zc_rt::pty` (f02) with `send_keys(&[u8])`, `wait_for(|screen| bool, timeout)`, and a `Screen` that applies the output to a cell grid (cursor moves, SGR, erase, alternate screen: enough to read back what `zc-term` draws) and renders it as text for golden comparison; `golden.rs`: `assert_golden(name, actual)` comparing with `tests/golden/<name>.txt` and printing a readable diff.

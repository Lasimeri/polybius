//! Server-sent events: the parser of `eventsource-parser` and a reader on top of [`Body`].
//!
//! Ports `REF/eventsource-parser` 3.1.0 (`src/parse.ts`), the parser behind the Vercel AI SDK's
//! `EventSourceParserStream`, which every model stream of ZCodium goes through. The behaviour is
//! pinned by fixtures observed with that package (`lanes/f08/sse_probe.mjs`).
//!
//! Differences from the TypeScript code:
//! - The parser takes bytes. Lines are split on the ASCII terminators and each line is decoded
//!   as UTF-8 with U+FFFD for invalid sequences, which is what `TextDecoderStream` does in front
//!   of the TypeScript parser; a multi-byte character split across chunks is therefore safe, and a
//!   leading UTF-8 byte order mark (also split across chunks) is dropped.
//! - `maxBufferSize` counts bytes, not UTF-16 units.
//! - The `retry` field is delivered with the event of its block (`SseEvent::retry`) and as the
//!   stream-level value [`SseParser::retry_ms`], not through a callback.
//! - [`SseParser::finish`] treats a carriage return that ended the stream as a line terminator
//!   (the package keeps it pending for ever); an unterminated last line or event is dropped, as
//!   the stream wrapper of the package does at the end of its input.

use std::collections::VecDeque;
use std::fmt;

use zc_rt::CancelToken;

use crate::body::Body;
use crate::error::{NetError, NetResult};
use crate::ws::Length;

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// The debug text of an optional text of the stream: its length.
fn length_of(text: &Option<String>) -> Option<Length> {
    text.as_ref().map(|text| Length(text.len()))
}

/// One dispatched event. Its debug text names what came over the stream by its length.
#[derive(Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// The `event:` field (`None` when absent or empty; the browser default `message` is not
    /// filled in, as in the package).
    pub event: Option<String>,
    /// The `data:` lines joined with `\n`.
    pub data: String,
    /// The `id:` field of this event (the package resets it after every event).
    pub id: Option<String>,
    /// The `retry:` field of this event's block, in milliseconds.
    pub retry: Option<u64>,
}

impl fmt::Debug for SseEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SseEvent")
            .field("event", &length_of(&self.event))
            .field("data", &Length(self.data.len()))
            .field("id", &length_of(&self.id))
            .field("retry", &self.retry)
            .finish()
    }
}

/// Something the parser noticed and skipped (the `onError` callback of the package). Its debug
/// text is the kind, with the piece of the stream it holds named by its length.
#[derive(Clone, PartialEq, Eq)]
pub enum SseIssue {
    /// A field name other than `event`, `data`, `id`, `retry` (the name, cut at 20 characters).
    UnknownField(String),
    /// A `retry:` value that is not made of ASCII digits.
    InvalidRetry(String),
    /// The buffered bytes exceeded the configured limit; the parser stopped.
    MaxBufferExceeded {
        /// The limit in bytes.
        limit: usize,
    },
}

impl fmt::Debug for SseIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, length) = match self {
            SseIssue::UnknownField(name) => ("UnknownField", name.len()),
            SseIssue::InvalidRetry(value) => ("InvalidRetry", value.len()),
            SseIssue::MaxBufferExceeded { limit } => {
                return f
                    .debug_struct("MaxBufferExceeded")
                    .field("limit", limit)
                    .finish();
            }
        };
        f.debug_tuple(kind).field(&Length(length)).finish()
    }
}

impl SseIssue {
    /// The `type` of the package's `ParseError`.
    pub fn kind(&self) -> &'static str {
        match self {
            SseIssue::UnknownField(_) => "unknown-field",
            SseIssue::InvalidRetry(_) => "invalid-retry",
            SseIssue::MaxBufferExceeded { .. } => "max-buffer-size-exceeded",
        }
    }
}

/// An incremental server-sent-events parser. Its debug text names its texts by their length and
/// its lists by their count.
#[derive(Default)]
pub struct SseParser {
    pending: Vec<u8>,
    scanned: usize,
    at_start: bool,
    id: Option<String>,
    data: String,
    data_lines: usize,
    event: Option<String>,
    block_retry: Option<u64>,
    last_retry: Option<u64>,
    comments: Vec<String>,
    issues: Vec<SseIssue>,
    max_buffer: Option<usize>,
    terminated: bool,
}

impl fmt::Debug for SseParser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SseParser")
            .field("pending", &Length(self.pending.len()))
            .field("scanned", &self.scanned)
            .field("at_start", &self.at_start)
            .field("id", &length_of(&self.id))
            .field("data", &Length(self.data.len()))
            .field("data_lines", &self.data_lines)
            .field("event", &length_of(&self.event))
            .field("block_retry", &self.block_retry)
            .field("last_retry", &self.last_retry)
            .field("comments", &self.comments.len())
            .field("issues", &self.issues.len())
            .field("max_buffer", &self.max_buffer)
            .field("terminated", &self.terminated)
            .finish()
    }
}

impl SseParser {
    /// A parser at the start of a stream.
    pub fn new() -> SseParser {
        SseParser {
            at_start: true,
            ..SseParser::default()
        }
    }

    /// A parser that stops (see [`SseIssue::MaxBufferExceeded`]) when the unfinished line plus
    /// the data of the unfinished event exceed `limit` bytes.
    pub fn with_max_buffer(limit: usize) -> SseParser {
        SseParser {
            max_buffer: Some(limit),
            ..SseParser::new()
        }
    }

    /// Forgets all state, ready for a new stream (the package's `reset()`).
    pub fn reset(&mut self) {
        let max_buffer = self.max_buffer;
        *self = SseParser::new();
        self.max_buffer = max_buffer;
    }

    /// True after the buffer limit was exceeded; `feed` returns nothing until [`SseParser::reset`].
    pub fn is_terminated(&self) -> bool {
        self.terminated
    }

    /// The last valid `retry:` value seen on the stream, in milliseconds.
    pub fn retry_ms(&self) -> Option<u64> {
        self.last_retry
    }

    /// Takes the comment lines seen so far (text after `:` and one optional space).
    pub fn take_comments(&mut self) -> Vec<String> {
        std::mem::take(&mut self.comments)
    }

    /// Takes the issues recorded so far.
    pub fn take_issues(&mut self) -> Vec<SseIssue> {
        std::mem::take(&mut self.issues)
    }

    /// Feeds a chunk of the stream and returns the events that it completed. Any chunking of the
    /// same bytes yields the same events.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if self.terminated {
            return events;
        }
        self.pending.extend_from_slice(chunk);
        if self.at_start {
            if self.pending.starts_with(&UTF8_BOM) {
                self.pending.drain(..UTF8_BOM.len());
                self.at_start = false;
            } else if self.pending.len() < UTF8_BOM.len() && UTF8_BOM.starts_with(&self.pending) {
                return events;
            } else {
                self.at_start = false;
            }
        }
        self.split_lines(false, &mut events);
        self.check_buffer();
        events
    }

    /// Signals the end of the stream: a carriage return that was held back as a possible half of
    /// `\r\n` now ends its line. An unterminated last line and an event without its blank line
    /// are dropped.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        let mut events = Vec::new();
        if self.terminated {
            return events;
        }
        self.split_lines(true, &mut events);
        events
    }

    fn split_lines(&mut self, at_end: bool, events: &mut Vec<SseEvent>) {
        let mut position = 0;
        let mut scan = self.scanned.min(self.pending.len());
        loop {
            let found = self.pending[scan..]
                .iter()
                .position(|&byte| byte == b'\n' || byte == b'\r')
                .map(|offset| scan + offset);
            let Some(end) = found else {
                // Everything pending has been looked at; the next feed continues from here.
                scan = self.pending.len();
                break;
            };
            let mut next = end + 1;
            if self.pending[end] == b'\r' {
                if end + 1 == self.pending.len() {
                    if !at_end {
                        // A final CR may be the first half of CRLF: wait for the next byte.
                        scan = end;
                        break;
                    }
                } else if self.pending[end + 1] == b'\n' {
                    next = end + 2;
                }
            }
            let line = self.pending[position..end].to_vec();
            self.process_line(&line, events);
            position = next;
            scan = next;
        }
        self.pending.drain(..position);
        self.scanned = scan.saturating_sub(position).min(self.pending.len());
    }

    fn process_line(&mut self, bytes: &[u8], events: &mut Vec<SseEvent>) {
        if bytes.is_empty() {
            self.dispatch(events);
            return;
        }
        let line = String::from_utf8_lossy(bytes);
        if let Some(comment) = line.strip_prefix(':') {
            self.comments
                .push(comment.strip_prefix(' ').unwrap_or(comment).to_string());
            return;
        }
        let (field, value) = match line.find(':') {
            Some(index) => {
                let value = &line[index + 1..];
                (&line[..index], value.strip_prefix(' ').unwrap_or(value))
            }
            None => (&line[..], ""),
        };
        match field {
            "event" => {
                self.event = if value.is_empty() {
                    None
                } else {
                    Some(value.to_string())
                }
            }
            "data" => {
                if self.data_lines > 0 {
                    self.data.push('\n');
                }
                self.data.push_str(value);
                self.data_lines += 1;
            }
            "id" => {
                self.id = if value.contains('\0') {
                    None
                } else {
                    Some(value.to_string())
                }
            }
            "retry" => {
                if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
                    let parsed = value.bytes().fold(0u64, |acc, digit| {
                        acc.saturating_mul(10)
                            .saturating_add(u64::from(digit - b'0'))
                    });
                    self.block_retry = Some(parsed);
                    self.last_retry = Some(parsed);
                } else {
                    self.issues.push(SseIssue::InvalidRetry(value.to_string()));
                }
            }
            other => {
                let shown: String = if other.chars().count() > 20 {
                    format!("{}\u{2026}", other.chars().take(20).collect::<String>())
                } else {
                    other.to_string()
                };
                self.issues.push(SseIssue::UnknownField(shown));
            }
        }
    }

    fn dispatch(&mut self, events: &mut Vec<SseEvent>) {
        if self.data_lines > 0 {
            events.push(SseEvent {
                event: self.event.take(),
                data: std::mem::take(&mut self.data),
                id: self.id.take(),
                retry: self.block_retry.take(),
            });
        }
        self.id = None;
        self.data.clear();
        self.data_lines = 0;
        self.event = None;
        self.block_retry = None;
    }

    fn check_buffer(&mut self) {
        let Some(limit) = self.max_buffer else { return };
        if self.pending.len() + self.data.len() <= limit {
            return;
        }
        self.terminated = true;
        self.pending.clear();
        self.scanned = 0;
        self.id = None;
        self.data.clear();
        self.data_lines = 0;
        self.event = None;
        self.block_retry = None;
        self.issues.push(SseIssue::MaxBufferExceeded { limit });
    }
}

/// A response body read as a stream of events (the port of the async iterator over
/// `EventSourceParserStream`): [`SseStream::next`] blocks until the next event, the end of the
/// stream, an error, or cancellation.
#[derive(Debug)]
pub struct SseStream {
    body: Body,
    parser: SseParser,
    queue: VecDeque<SseEvent>,
    ended: bool,
}

impl SseStream {
    /// Reads events from `body` with a default parser.
    pub fn new(body: Body) -> SseStream {
        SseStream::with_parser(body, SseParser::new())
    }

    /// Reads events from `body` with the given parser (for instance one with a buffer limit).
    pub fn with_parser(body: Body, parser: SseParser) -> SseStream {
        SseStream {
            body,
            parser,
            queue: VecDeque::new(),
            ended: false,
        }
    }

    /// The parser (for its comments, issues and `retry_ms`).
    pub fn parser_mut(&mut self) -> &mut SseParser {
        &mut self.parser
    }

    /// The next event; `Ok(None)` when the stream has ended. Network errors, cancellation and
    /// timeouts come from the body; a parser stopped by its buffer limit is a `Protocol` error.
    pub fn next(&mut self, cancel: &CancelToken) -> NetResult<Option<SseEvent>> {
        let mut chunk = [0u8; 8192];
        loop {
            if let Some(event) = self.queue.pop_front() {
                return Ok(Some(event));
            }
            if self.ended {
                return Ok(None);
            }
            let count = self.body.read(&mut chunk, cancel)?;
            if count == 0 {
                self.ended = true;
                self.queue.extend(self.parser.finish());
                continue;
            }
            self.queue.extend(self.parser.feed(&chunk[..count]));
            if self.parser.is_terminated() {
                let limit = self
                    .parser
                    .take_issues()
                    .into_iter()
                    .find_map(|issue| match issue {
                        SseIssue::MaxBufferExceeded { limit } => Some(limit),
                        _ => None,
                    })
                    .unwrap_or(0);
                self.body.abort();
                return Err(NetError::Protocol(format!(
                    "server-sent events buffered more than {limit} bytes without completing an event"
                )));
            }
        }
    }

    /// Gives the body back (the events not yet returned are lost).
    pub fn into_body(self) -> Body {
        self.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_rt::CancelReason;

    type Fixture = (
        &'static str,
        &'static [&'static str],
        &'static [(Option<&'static str>, Option<&'static str>, &'static str)],
        &'static [u64],
        &'static [&'static str],
        &'static [&'static str],
    );

    /// Generated with `bun lanes/f08/sse_probe.mjs`: name, input chunks, events (event, id, data),
    /// `onRetry` values, `onComment` texts, error types.
    const FIXTURES: &[Fixture] = &[
        (
            "basic",
            &["data: hello\u{a}\u{a}"],
            &[(None, None, "hello")],
            &[],
            &[],
            &[],
        ),
        (
            "event_and_id",
            &["event: foo\u{a}id: 42\u{a}data: bar\u{a}\u{a}"],
            &[(Some("foo"), Some("42"), "bar")],
            &[],
            &[],
            &[],
        ),
        (
            "multi_line_data",
            &["data: a\u{a}data: b\u{a}data: c\u{a}\u{a}"],
            &[(None, None, "a\u{a}b\u{a}c")],
            &[],
            &[],
            &[],
        ),
        (
            "crlf",
            &["data: a\u{d}\u{a}\u{d}\u{a}data: b\u{d}\u{a}\u{d}\u{a}"],
            &[(None, None, "a"), (None, None, "b")],
            &[],
            &[],
            &[],
        ),
        (
            "cr_only_defers_the_last_blank_line",
            &["data: a\u{d}data: b\u{d}\u{d}data: c\u{d}\u{d}"],
            &[(None, None, "a\u{a}b")],
            &[],
            &[],
            &[],
        ),
        (
            "lf_after_cr_in_the_next_chunk",
            &["data: a\u{d}", "\u{a}\u{d}", "\u{a}data: b\u{a}\u{a}"],
            &[(None, None, "a"), (None, None, "b")],
            &[],
            &[],
            &[],
        ),
        (
            "mixed_terminators",
            &["data: a\u{d}\u{a}data: b\u{a}data: c\u{d}\u{a}\u{a}"],
            &[(None, None, "a\u{a}b\u{a}c")],
            &[],
            &[],
            &[],
        ),
        (
            "comments_are_not_events",
            &[": keep-alive\u{a}\u{a}data: x\u{a}\u{a}: another\u{a}"],
            &[(None, None, "x")],
            &[],
            &["keep-alive", "another"],
            &[],
        ),
        (
            "split_chunks",
            &["da", "ta: he", "llo\u{a}", "\u{a}data: w", "orld\u{a}\u{a}"],
            &[(None, None, "hello"), (None, None, "world")],
            &[],
            &[],
            &[],
        ),
        (
            "one_char_chunks",
            &[
                "e", "v", "e", "n", "t", ":", " ", "e", "\u{a}", "d", "a", "t", "a", ":", " ", "1",
                "\u{a}", "d", "a", "t", "a", ":", " ", "2", "\u{a}", "\u{a}",
            ],
            &[(Some("e"), None, "1\u{a}2")],
            &[],
            &[],
            &[],
        ),
        (
            "no_space_after_colon",
            &["data:x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "two_spaces_keep_one",
            &["data:  x\u{a}\u{a}"],
            &[(None, None, " x")],
            &[],
            &[],
            &[],
        ),
        (
            "empty_data_value",
            &["data:\u{a}\u{a}"],
            &[(None, None, "")],
            &[],
            &[],
            &[],
        ),
        (
            "data_without_colon",
            &["data\u{a}\u{a}"],
            &[(None, None, "")],
            &[],
            &[],
            &[],
        ),
        (
            "unknown_fields_are_ignored",
            &["foo: bar\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &["unknown-field"],
        ),
        (
            "id_with_nul_is_dropped",
            &["id: a\u{0}b\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "id_resets_after_each_event",
            &["id: 1\u{a}data: a\u{a}\u{a}data: b\u{a}\u{a}"],
            &[(None, Some("1"), "a"), (None, None, "b")],
            &[],
            &[],
            &[],
        ),
        (
            "event_cleared_by_an_empty_value",
            &["event: a\u{a}event:\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "event_without_colon",
            &["event\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "retry_field",
            &["retry: 3000\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[3000],
            &[],
            &[],
        ),
        (
            "bad_retry_field",
            &["retry: soon\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &["invalid-retry"],
        ),
        (
            "no_trailing_blank_line",
            &["data: x\u{a}"],
            &[],
            &[],
            &[],
            &[],
        ),
        (
            "unterminated_last_line",
            &["data: a\u{a}\u{a}data: b"],
            &[(None, None, "a")],
            &[],
            &[],
            &[],
        ),
        (
            "leading_blank_lines",
            &["\u{a}\u{a}\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "blank_line_without_data_dispatches_nothing",
            &["event: a\u{a}\u{a}data: x\u{a}\u{a}"],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "colon_inside_the_value",
            &["data: a:b: c\u{a}\u{a}"],
            &[(None, None, "a:b: c")],
            &[],
            &[],
            &[],
        ),
        (
            "json_payload",
            &[
                "event: content_block_delta\u{a}data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Hi\"}}\u{a}\u{a}",
            ],
            &[(
                Some("content_block_delta"),
                None,
                "{\"type\":\"content_block_delta\",\"delta\":{\"text\":\"Hi\"}}",
            )],
            &[],
            &[],
            &[],
        ),
        (
            "openai_style",
            &[
                "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\u{a}\u{a}data: [DONE]\u{a}\u{a}",
            ],
            &[
                (
                    None,
                    None,
                    "{\"choices\":[{\"delta\":{\"content\":\"a\"}}]}",
                ),
                (None, None, "[DONE]"),
            ],
            &[],
            &[],
            &[],
        ),
        (
            "event_then_data_in_one_chunk_per_line",
            &["event: x\u{a}", "data: y\u{a}", "\u{a}"],
            &[(Some("x"), None, "y")],
            &[],
            &[],
            &[],
        ),
        (
            "trailing_cr_then_data",
            &["data: a\u{d}", "data: b\u{a}\u{a}"],
            &[(None, None, "a\u{a}b")],
            &[],
            &[],
            &[],
        ),
        (
            "empty_chunks",
            &["", "data: x\u{a}\u{a}", ""],
            &[(None, None, "x")],
            &[],
            &[],
            &[],
        ),
        (
            "field_names_are_case_sensitive",
            &["Data: x\u{a}DATA: y\u{a}data: z\u{a}\u{a}"],
            &[(None, None, "z")],
            &[],
            &[],
            &["unknown-field", "unknown-field"],
        ),
        (
            "space_only_value",
            &["data: \u{a}\u{a}"],
            &[(None, None, "")],
            &[],
            &[],
            &[],
        ),
    ];

    fn run(chunks: &[&[u8]]) -> (Vec<SseEvent>, SseParser) {
        let mut parser = SseParser::new();
        let mut events = Vec::new();
        for chunk in chunks {
            events.extend(parser.feed(chunk));
        }
        (events, parser)
    }

    fn triples(events: &[SseEvent]) -> Vec<(Option<String>, Option<String>, String)> {
        events
            .iter()
            .map(|event| (event.event.clone(), event.id.clone(), event.data.clone()))
            .collect()
    }

    #[test]
    fn fixtures_match_the_reference_package() {
        for (name, chunks, want_events, want_retries, want_comments, want_errors) in FIXTURES {
            let bytes: Vec<&[u8]> = chunks.iter().map(|chunk| chunk.as_bytes()).collect();
            let (events, mut parser) = run(&bytes);
            let want: Vec<(Option<String>, Option<String>, String)> = want_events
                .iter()
                .map(|(event, id, data)| {
                    (
                        event.map(String::from),
                        id.map(String::from),
                        data.to_string(),
                    )
                })
                .collect();
            assert_eq!(triples(&events), want, "events of {name}");
            assert_eq!(
                parser.retry_ms(),
                want_retries.last().copied(),
                "retry of {name}"
            );
            let retries: Vec<u64> = events.iter().filter_map(|event| event.retry).collect();
            let expected_retries: Vec<u64> = want_retries.to_vec();
            assert_eq!(retries, expected_retries, "event retries of {name}");
            assert_eq!(
                parser.take_comments(),
                want_comments.to_vec(),
                "comments of {name}"
            );
            let kinds: Vec<&str> = parser.take_issues().iter().map(SseIssue::kind).collect();
            assert_eq!(kinds, want_errors.to_vec(), "errors of {name}");
        }
    }

    #[test]
    fn every_split_of_every_fixture_yields_the_same_events() {
        for (name, chunks, want_events, _, _, _) in FIXTURES {
            let whole: Vec<u8> = chunks.iter().flat_map(|chunk| chunk.bytes()).collect();
            for split in 0..=whole.len() {
                let (events, _) = run(&[&whole[..split], &whole[split..]]);
                assert_eq!(events.len(), want_events.len(), "{name} split at {split}");
                for (event, (kind, id, data)) in events.iter().zip(want_events.iter()) {
                    assert_eq!(event.event.as_deref(), *kind, "{name} split at {split}");
                    assert_eq!(event.id.as_deref(), *id, "{name} split at {split}");
                    assert_eq!(event.data, *data, "{name} split at {split}");
                }
            }
        }
    }

    #[test]
    fn a_utf8_byte_order_mark_is_dropped_even_when_split() {
        let text = b"\xEF\xBB\xBFdata: x\n\n";
        let (events, _) = run(&[text]);
        assert_eq!(triples(&events), [(None, None, "x".to_string())]);
        for split in 1..4 {
            let (events, parser) = run(&[&text[..split], &text[split..]]);
            assert_eq!(
                triples(&events),
                [(None, None, "x".to_string())],
                "split at {split}"
            );
            assert!(!parser.is_terminated());
        }
        let (events, _) = run(&[b"\xEF", b"\xBB", b"\xBF", b"data: y\n\n"]);
        assert_eq!(triples(&events), [(None, None, "y".to_string())]);
        let (events, _) = run(&[b"\xEFdata: z\n\n"]);
        assert!(events.is_empty(), "a partial BOM is data, not a BOM");
        let (events, _) = run(&[b"d", b"ata: q\n\n"]);
        assert_eq!(triples(&events), [(None, None, "q".to_string())]);
    }

    #[test]
    fn multi_byte_characters_survive_any_split_and_bad_bytes_become_replacement_characters() {
        let text = "data: h\u{e9}llo \u{1f600} w\u{f6}rld\n\n".as_bytes();
        for split in 0..=text.len() {
            let (events, _) = run(&[&text[..split], &text[split..]]);
            assert_eq!(
                events[0].data, "h\u{e9}llo \u{1f600} w\u{f6}rld",
                "split at {split}"
            );
        }
        let (events, _) = run(&[b"data: a\xFFb\n\n"]);
        assert_eq!(events[0].data, "a\u{fffd}b");
    }

    #[test]
    fn finish_resolves_a_final_carriage_return_but_drops_unterminated_input() {
        let mut parser = SseParser::new();
        let events = parser.feed(b"data: a\r\rdata: b\r\r");
        assert_eq!(triples(&events), [(None, None, "a".to_string())]);
        let last = parser.finish();
        assert_eq!(triples(&last), [(None, None, "b".to_string())]);
        assert!(parser.finish().is_empty());
        let mut unfinished = SseParser::new();
        assert!(unfinished.feed(b"data: a\n\ndata: b").len() == 1);
        assert!(unfinished.finish().is_empty());
        let mut event_only = SseParser::new();
        assert!(event_only.feed(b"data: x\n").is_empty());
        assert!(event_only.finish().is_empty());
    }

    #[test]
    fn the_buffer_limit_stops_the_parser_until_reset() {
        let mut parser = SseParser::with_max_buffer(16);
        assert!(parser.feed(b"data: tiny\n\n").len() == 1);
        assert!(!parser.is_terminated());
        assert!(
            parser
                .feed(b"data: this line is much longer than the limit allows")
                .is_empty()
        );
        assert!(parser.is_terminated());
        assert!(parser.feed(b"\n\n").is_empty());
        let issues = parser.take_issues();
        assert_eq!(issues, [SseIssue::MaxBufferExceeded { limit: 16 }]);
        assert_eq!(issues[0].kind(), "max-buffer-size-exceeded");
        parser.reset();
        assert!(!parser.is_terminated());
        assert_eq!(parser.feed(b"data: ok\n\n").len(), 1);
        let mut many_lines = SseParser::with_max_buffer(20);
        many_lines.feed(b"data: 0123456789\ndata: 0123456789\ndata: 0123456789\n");
        assert!(
            many_lines.is_terminated(),
            "the data of an unfinished event counts too"
        );
    }

    #[test]
    fn unknown_field_names_are_cut_in_issues_and_retry_is_clamped() {
        let mut parser = SseParser::new();
        parser.feed(b"abcdefghijklmnopqrstuvwxyz: v\nretry: 99999999999999999999999\n\n");
        assert_eq!(
            parser.take_issues(),
            [SseIssue::UnknownField(
                "abcdefghijklmnopqrst\u{2026}".to_string()
            )]
        );
        assert_eq!(parser.retry_ms(), Some(u64::MAX));
    }

    #[test]
    fn a_long_line_in_tiny_chunks_is_not_rescanned_quadratically() {
        let mut parser = SseParser::new();
        let payload = "x".repeat(200_000);
        let line = format!("data: {payload}\n\n");
        let mut events = Vec::new();
        for chunk in line.as_bytes().chunks(7) {
            events.extend(parser.feed(chunk));
        }
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data.len(), 200_000);
    }

    #[test]
    fn the_stream_reader_returns_events_in_order_and_ends() {
        let body = Body::from_bytes(
            b"event: a\ndata: 1\n\n: c\n\ndata: 2\r\n\r\ndata: 3\n\ndata: tail".to_vec(),
        );
        let mut stream = SseStream::new(body);
        let token = CancelToken::new();
        let mut seen = Vec::new();
        while let Some(event) = stream.next(&token).unwrap() {
            seen.push((event.event, event.data));
        }
        assert_eq!(
            seen,
            [
                (Some("a".to_string()), "1".to_string()),
                (None, "2".to_string()),
                (None, "3".to_string())
            ]
        );
        assert!(stream.next(&token).unwrap().is_none());
        assert_eq!(stream.parser_mut().take_comments(), ["c"]);
        assert!(stream.into_body().is_finished());
    }

    #[test]
    fn the_stream_reader_reports_cancellation_and_a_full_buffer() {
        let mut stream = SseStream::new(Body::from_bytes(b"data: x\n\n".to_vec()));
        let token = CancelToken::new();
        token.cancel(CancelReason::User);
        assert!(stream.next(&token).unwrap_err().is_cancelled());
        let mut limited = SseStream::with_parser(
            Body::from_bytes(vec![b'x'; 5000]),
            SseParser::with_max_buffer(100),
        );
        let err = limited.next(&CancelToken::new()).unwrap_err();
        assert!(
            matches!(err, NetError::Protocol(ref text) if text.contains("100 bytes")),
            "{err}"
        );
    }

    /// True when `text` holds `secret` as text or as the numbers of its bytes.
    fn holds(text: &str, secret: &str) -> bool {
        let numbers: Vec<String> = secret.bytes().map(|byte| byte.to_string()).collect();
        text.contains(secret) || text.contains(&numbers.join(", "))
    }

    #[test]
    fn the_debug_texts_hold_a_kind_and_a_length_and_no_payload() {
        let secret = "invented-payload-012";
        let fed = |stream: String| {
            let mut parser = SseParser::new();
            assert!(parser.feed(stream.as_bytes()).is_empty());
            format!("{parser:?}")
        };
        let event = |event: Option<&str>, data: &str, id: Option<&str>| {
            let event = SseEvent {
                event: event.map(str::to_string),
                data: data.to_string(),
                id: id.map(str::to_string),
                retry: Some(7),
            };
            format!("{event:?}")
        };
        let mut stream = SseStream::new(Body::from_bytes(
            format!("data: x\n\ndata: {secret}\n\n").into_bytes(),
        ));
        let first = stream.next(&CancelToken::new()).expect("an event");
        assert!(first.is_some_and(|event| event.data == "x"));
        let cases = [
            (
                "SseEvent.event",
                event(Some(secret), "x", None),
                "SseEvent { event: Some(20 bytes), data: 1 bytes, id: None, retry: Some(7) }",
            ),
            (
                "SseEvent.data",
                event(None, secret, None),
                "SseEvent { event: None, data: 20 bytes, id: None, retry: Some(7) }",
            ),
            (
                "SseEvent.id",
                event(None, "x", Some(secret)),
                "SseEvent { event: None, data: 1 bytes, id: Some(20 bytes), retry: Some(7) }",
            ),
            (
                "SseIssue::UnknownField",
                format!("{:?}", SseIssue::UnknownField(secret.to_string())),
                "UnknownField(20 bytes)",
            ),
            (
                "SseIssue::InvalidRetry",
                format!("{:?}", SseIssue::InvalidRetry(secret.to_string())),
                "InvalidRetry(20 bytes)",
            ),
            (
                "SseParser.pending",
                fed(secret.to_string()),
                "pending: 20 bytes",
            ),
            (
                "SseParser.id",
                fed(format!("id: {secret}\n")),
                "id: Some(20 bytes)",
            ),
            (
                "SseParser.data",
                fed(format!("data: {secret}\n")),
                "data: 20 bytes, data_lines: 1",
            ),
            (
                "SseParser.event",
                fed(format!("event: {secret}\n")),
                "event: Some(20 bytes)",
            ),
            (
                "SseParser.comments",
                fed(format!(": {secret}\n")),
                "comments: 1, issues: 0",
            ),
            (
                "SseParser.issues, a field",
                fed(format!("{secret}: x\n")),
                "comments: 0, issues: 1",
            ),
            (
                "SseParser.issues, a retry",
                fed(format!("retry: {secret}\n")),
                "comments: 0, issues: 1",
            ),
            (
                "SseStream.queue",
                format!("{stream:?}"),
                "queue: [SseEvent { event: None, data: 20 bytes, id: None, retry: None }]",
            ),
        ];
        let leaking: Vec<&str> = cases
            .iter()
            .filter(|(_, text, _)| holds(text, secret))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(leaking.is_empty(), "these hold the payload: {leaking:?}");
        let misshapen: Vec<&str> = cases
            .iter()
            .filter(|(_, text, shape)| !text.contains(shape))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(misshapen.is_empty(), "not kind and length: {misshapen:?}");
        assert_eq!(
            format!("{:?}", SseIssue::MaxBufferExceeded { limit: 16 }),
            "MaxBufferExceeded { limit: 16 }"
        );
    }
}

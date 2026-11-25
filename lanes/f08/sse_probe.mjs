// Observes REF/eventsource-parser (3.1.0, the package the AI SDK transport uses) on fixed fixtures.
// Run: bun lanes/f08/sse_probe.mjs
// Output is Rust source (table rows) for the test module of crates/zc-net/src/sse.rs.
import { createParser } from "/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/eventsource-parser/dist/index.js";

function rs(text) {
  let out = '"';
  for (const ch of text) {
    const cp = ch.codePointAt(0);
    if (ch === "\\") out += "\\\\";
    else if (ch === '"') out += '\\"';
    else if (cp < 0x20 || cp >= 0x7f) out += `\\u{${cp.toString(16)}}`;
    else out += ch;
  }
  return out + '"';
}

function opt(value) {
  return value === undefined ? "None" : `Some(${rs(value)})`;
}

const fixtures = [
  ["basic", ["data: hello\n\n"]],
  ["event_and_id", ["event: foo\nid: 42\ndata: bar\n\n"]],
  ["multi_line_data", ["data: a\ndata: b\ndata: c\n\n"]],
  ["crlf", ["data: a\r\n\r\ndata: b\r\n\r\n"]],
  ["cr_only_defers_the_last_blank_line", ["data: a\rdata: b\r\rdata: c\r\r"]],
  ["lf_after_cr_in_the_next_chunk", ["data: a\r", "\n\r", "\ndata: b\n\n"]],
  ["mixed_terminators", ["data: a\r\ndata: b\ndata: c\r\n\n"]],
  ["comments_are_not_events", [": keep-alive\n\ndata: x\n\n: another\n"]],
  ["bom", ["﻿data: x\n\n"]],
  ["split_chunks", ["da", "ta: he", "llo\n", "\ndata: w", "orld\n\n"]],
  ["one_char_chunks", [..."event: e\ndata: 1\ndata: 2\n\n"]],
  ["no_space_after_colon", ["data:x\n\n"]],
  ["two_spaces_keep_one", ["data:  x\n\n"]],
  ["empty_data_value", ["data:\n\n"]],
  ["data_without_colon", ["data\n\n"]],
  ["unknown_fields_are_ignored", ["foo: bar\ndata: x\n\n"]],
  ["id_with_nul_is_dropped", ["id: a\u0000b\ndata: x\n\n"]],
  ["id_resets_after_each_event", ["id: 1\ndata: a\n\ndata: b\n\n"]],
  ["event_cleared_by_an_empty_value", ["event: a\nevent:\ndata: x\n\n"]],
  ["event_without_colon", ["event\ndata: x\n\n"]],
  ["retry_field", ["retry: 3000\ndata: x\n\n"]],
  ["bad_retry_field", ["retry: soon\ndata: x\n\n"]],
  ["no_trailing_blank_line", ["data: x\n"]],
  ["unterminated_last_line", ["data: a\n\ndata: b"]],
  ["leading_blank_lines", ["\n\n\ndata: x\n\n"]],
  ["blank_line_without_data_dispatches_nothing", ["event: a\n\ndata: x\n\n"]],
  ["colon_inside_the_value", ["data: a:b: c\n\n"]],
  ["json_payload", ['event: content_block_delta\ndata: {"type":"content_block_delta","delta":{"text":"Hi"}}\n\n']],
  ["openai_style", ['data: {"choices":[{"delta":{"content":"a"}}]}\n\ndata: [DONE]\n\n']],
  ["event_then_data_in_one_chunk_per_line", ["event: x\n", "data: y\n", "\n"]],
  ["trailing_cr_then_data", ["data: a\r", "data: b\n\n"]],
  ["empty_chunks", ["", "data: x\n\n", ""]],
  ["field_names_are_case_sensitive", ["Data: x\nDATA: y\ndata: z\n\n"]],
  ["space_only_value", ["data: \n\n"]],
];

for (const [name, chunks] of fixtures) {
  const events = [];
  const retries = [];
  const comments = [];
  const errors = [];
  const parser = createParser({
    onEvent: (event) => events.push(event),
    onRetry: (retry) => retries.push(retry),
    onComment: (comment) => comments.push(comment),
    onError: (error) => errors.push(error.type),
  });
  for (const chunk of chunks) parser.feed(chunk);
  const chunkList = chunks.map(rs).join(", ");
  const eventList = events.map((event) => `(${opt(event.event)}, ${opt(event.id)}, ${rs(event.data)})`).join(", ");
  const retryList = retries.map(String).join(", ");
  const commentList = comments.map(rs).join(", ");
  const errorList = errors.map(rs).join(", ");
  console.log(
    `        (${rs(name)}, &[${chunkList}][..], &[${eventList}][..], &[${retryList}][..], &[${commentList}][..], &[${errorList}][..]),`,
  );
}

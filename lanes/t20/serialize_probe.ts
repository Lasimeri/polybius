// What the original's logging/serialize.ts answers for fixed inputs.
// Run: HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/serialize_probe.ts
// Rows: kind TAB input-json TAB output. Replayed by crates/zc-adapters/src/logging/serialize.rs.
import {
  DefaultLogRedactor,
  formatConsoleLine,
  serializeLogError,
  stripReservedContext,
  toSerializableEntry,
} from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/adapters/src/logging/serialize.ts";

function ascii(s: string): string {
  return s.replace(/[\u0080-\uffff]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
}
const out = (kind: string, input: string, output: string) =>
  console.log(`${kind}\t${ascii(input)}\t${ascii(output)}`);

let deep: unknown = "leaf";
for (let i = 0; i < 11; i++) deep = { level: i, next: deep };
const redactInputs: unknown[] = [
  null,
  "text",
  42,
  [1, { password: "p" }],
  { apiKey: "k", api_key: "k", "api-key": "k", APIKEY: "k", apikeys: 1, api__key: "kept" },
  { Authorization: "Bearer x", cookie: "c", myCredentials: "c", secretName: "s", accessToken: "t", tokenizer: "t" },
  { b: 1, a: 2, "10": 3, "2": 4, nested: { password: { deep: 1 }, ok: [{ token: 1 }] } },
  deep,
  [[[[[[[[[["ten"]]]]]]]]]],
  { "\u00e9token": "x", "caf\u00e9": "ok" },
];
const redactor = new DefaultLogRedactor();
for (const value of redactInputs) {
  out("redact", JSON.stringify(value), JSON.stringify(redactor.redact(value)));
}

let chain: Record<string, unknown> = { message: "root" };
for (let i = 0; i < 10; i++) chain = { name: `E${i}`, message: `m${i}`, cause: chain };
const errorInputs: [boolean, unknown][] = [
  [false, null],
  [false, "plain string"],
  [false, 12.5],
  [false, true],
  [false, {}],
  [false, [1, null, "x"]],
  [false, { name: "TypeError", message: "bad", code: "E_X", type: "t", stack: "at a", context: { k: 1, token: "s" } }],
  [true, { name: "TypeError", message: "bad", code: "", type: 5, stack: "at a", context: [1] }],
  [true, { name: 7, message: { nested: true }, cause: "inner" }],
  [false, { message: "outer", cause: { name: "Inner", message: "inner", cause: null } }],
  [false, chain],
];
for (const [stack, value] of errorInputs) {
  out("error", `${stack ? "stack" : "nostack"} ${JSON.stringify(value)}`, JSON.stringify(serializeLogError(value, stack)));
}

const entries: Record<string, unknown>[] = [
  { timestamp: "2026-01-02T03:04:05.678Z", level: 1, levelName: "INFO", message: "hello" },
  {
    timestamp: "2026-01-02T03:04:05.000Z", level: 3, levelName: "ERROR", event: "tool.failed", module: "core.tool",
    message: "boom", traceId: "abcdef0123456789", sessionId: "sess_1", turnId: "turn_1", spanId: "s1",
    parentSpanId: "p1", toolCallId: "call_1", durationMs: 12, status: "failed",
    context: { b: 1, password: "x", list: [{ token: 2 }] },
    error: { name: "Error", message: "inner", code: "E1", context: { secret: 1 } },
  },
  { timestamp: "2026-01-02T03:04:05.000Z", level: 0, levelName: "DEBUG", module: "m", message: "t", traceId: "abc", event: "" },
  { timestamp: "2026-01-02T03:04:05.000Z", level: 2, levelName: "WARN", message: "w", traceId: "\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9" },
];
for (const entry of entries) {
  const live = { ...entry, timestamp: new Date(entry.timestamp as string) } as never;
  out("entry", JSON.stringify(entry), `${JSON.stringify(toSerializableEntry(live, redactor))}\t${formatConsoleLine(live)}`);
}

const contexts: Record<string, unknown>[] = [
  {},
  { traceId: "t", sessionId: "s", turnId: "u", spanId: "x", parentSpanId: "p", toolCallId: "c", event: "e", module: "m", durationMs: 1, status: "started" },
  { event: "e", z: 1, a: { b: 2 }, module: "m" },
];
for (const context of contexts) {
  const stripped = stripReservedContext(context as never);
  out("strip", JSON.stringify(context), stripped === undefined ? "undefined" : JSON.stringify(stripped));
}

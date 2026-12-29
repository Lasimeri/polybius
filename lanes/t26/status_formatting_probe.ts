// Rows of packages/services/src/bots/statusFormatting.ts, over values in memory alone, and rows of
// redactFeedbackText (packages/shared/src/feedbackPrivacy.ts) over command lines with INVENTED keys.
// No program is started. The time is a fixed one that stands in the place of Date.now.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/status_formatting_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/status_formatting_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const status = await import(`${PACKAGES}/services/src/bots/statusFormatting.ts`);
const { redactFeedbackText } = await import(`${PACKAGES}/shared/src/feedbackPrivacy.ts`);

const NOW = 1_800_000_000_000;
Date.now = () => NOW;

type Row = Record<string, unknown>;
const rows: Row[] = [];

for (const ms of [
  -1, 0, 1, 999, 1000, 1999.5, 59_999, 60_000, 61_000, 3_599_999, 3_600_000, 3_601_000, 3_660_000,
  86_399_999, 86_400_000, 86_401_000, 90_061_000, 172_800_000.5, 1e15,
]) rows.push({ kind: "duration", ms, value: status.formatTaskRunningDuration(ms) });

const task = (more: Row = {}): Row => ({
  taskId: "t1", traceId: "tr", title: "A title", workspacePath: "/w", createdAt: NOW - 5000,
  updatedAt: NOW - 1000, ...more,
});
const user = (more: Row = {}): Row => ({ role: "user", content: "u", timestamp: NOW - 9000, ...more });
const assistant = (more: Row = {}): Row =>
  ({ role: "assistant", content: "", timestamp: NOW - 7000, ...more });
const turn = (turnIndex: number, path: string): Row => ({
  turnIndex, snapshots: [{ path,beforeContent: "a\n", afterContent: "b\nc\n", writeCount: 1 }],
});

const snapshots: (Row | null)[] = [
  null, { messages: [] }, { messages: [user()] }, { messages: [assistant()] },
  { messages: [assistant(), user()] }, { messages: [user({ timestamp: NOW + 1000 })] },
  { messages: [assistant({ durationMs: 1234.5 }), assistant({ durationMs: 0 }), user()] },
  { messages: [assistant({ durationMs: 77 }), assistant()] },
];
for (const snapshot of snapshots) {
  for (const more of [
    {}, { status: "running" }, { status: "completed" }, { status: "error" },
    { status: "completed", createdAt: NOW, updatedAt: NOW - 1 },
    { status: "completed", createdAt: NOW, updatedAt: NOW },
  ]) {
    rows.push({
      kind: "worked", snapshot, task: task(more), status: status.taskStatus(task(more)),
      value: status.readTaskWorkedDurationMs(snapshot, task(more)),
    });
  }
}
rows.push({ kind: "line", label: null, task: task(), value: status.formatStatusTaskLine(task()) });
rows.push({
  kind: "line", label: "", task: task({ title: "" }),
  value: status.formatStatusTaskLine(task({ title: "" }), ""),
});

for (const snapshot of [
  null, { messages: [assistant({ turnIndex: 1 })] },
  { messages: [assistant({ turnIndex: 1 })], fileChanges: [] },
  { messages: [assistant()], fileChanges: [turn(1, "a.txt")] },
  { messages: [assistant({ turnIndex: 1 })], fileChanges: [turn(1, "a.txt"), turn(2, "b.txt")] },
  { messages: [assistant({ turnIndex: 2 }), assistant(), user({ turnIndex: 1 })],
    fileChanges: [turn(1, "a.txt"), turn(2, "b.txt")] },
  { messages: [assistant({ turnIndex: 3 })], fileChanges: [turn(1, "a.txt")] },
  { messages: [assistant({ turnIndex: 1 })], fileChanges: [{ turnIndex: 1, snapshots: [] }] },
]) {
  rows.push({
    kind: "summary", snapshot, value: status.readLatestAssistantTurnChangeSummary(snapshot),
  });
}

const PAIR = "\ud834\udd1e";
for (const text of ["", " ", "a", " a \n\t b ", "\ufeffa\u00a0\u2003b\u2028", "a\u200bb", "\u0085a"]) {
  rows.push({ kind: "normalize", text, value: status.normalizeStatusProgressText(text) });
}
for (const [text, max] of [
  ["abc", null], ["x".repeat(1000), null], [`ab${"x".repeat(999)}`, null], ["abcdef", 3],
  ["abc", 3], ["abc", 0], [`a${PAIR}b`, 2], [`a${PAIR}b`, 3],
] as [string, number | null][]) {
  const value = max === null
    ? status.truncateLiveStatusProgressText(text)
    : status.truncateLiveStatusProgressText(text, max);
  rows.push({ kind: "live", text, max, value });
}

const KEYS = ["command", "path", "file_path", "filePath", "prompt"];
const payloads: unknown[] = [
  undefined, null, "", " ", " a \n b ", 5, true, [], ["ls"], {}, { other: "x" }, { command: " " },
  { command: ["ls"], path: "a/b" }, { command: 5, prompt: "p" }, { command: "  ls   -l " },
  Object.fromEntries([...KEYS].reverse().map((key) => [key, `the ${key}`])),
  ...KEYS.map((key) => ({ [key]: `the ${key}` })),
];
const call = (more: Row): Row => ({
  type: "tool_call", taskId: "t1", traceId: "tr", toolId: "id", kind: "Bash", title: "Run", input: null,
  raw: null, ...more,
});
const update = (more: Row): Row => ({
  type: "tool_call_update", taskId: "t1", traceId: "tr", toolId: "id", status: "completed", raw: null,
  ...more,
});
const events: Row[] = [call({ title: "" }), call({ title: " a \n b " }), update({}), update({ kind: "Read" })];
for (const state of ["pending", "in_progress", "completed", "failed", "denied", "stopped"]) {
  events.push(update({ status: state, title: "T" }));
}
for (const payload of payloads) {
  events.push(call({ input: payload }), call({ raw: payload }));
  events.push(update({ input: payload, raw: "the raw" }), update({ content: payload, raw: "the raw" }));
}
for (const event of events) {
  rows.push({ kind: "event", event, value: status.formatStatusStreamToolProgress(event) });
}

const messages: Row[][] = [
  [], [user()], [assistant()], [assistant({ content: "text" }), user({ content: "asked" })],
  [assistant({ content: "older" }), assistant()], [assistant({ thought: " a  thought " })],
  [assistant({ content: "text", thought: "thought" })],
  [assistant({ content: "x", parts: [] })],
  [assistant({ content: "x", parts: [{ type: "content", content: "one" }, { type: "thought", content: "two" }] })],
  [assistant({ content: "x", parts: [{ type: "content", content: "one" }, { type: "content", content: " " }] })],
  [assistant({ content: "x", parts: [{ type: "tool-call", toolIndex: 0 }] })],
  [assistant({ content: "x", tools: [{ title: "T", input: null }], parts: [{ type: "tool-call", toolIndex: 1 }] })],
  [assistant({ tools: [{ title: "one", input: null }, { title: "two", input: { command: "ls" } }],
    parts: [{ type: "tool-call", toolIndex: 1 }, { type: "tool-call", toolIndex: 0 }] })],
  [assistant({ tools: [{ title: "one", input: null }, { title: "two", input: null }] })],
  [assistant({ tools: [{ title: " ", input: null }] }), user()],
  [assistant({ content: "older" }), assistant({ tools: [{ title: "", input: null }] })],
];
for (const length of [179, 180, 181]) {
  messages.push([assistant({ content: "x".repeat(length) })]);
  messages.push([assistant({ parts: [{ type: "content", content: "x".repeat(length) }] })]);
  messages.push([assistant({ tools: [{ title: "T", input: { command: "x".repeat(length - 3) } }] })]);
}
for (const lead of [175, 176, 177]) {
  messages.push([assistant({ content: `${"x".repeat(lead)}${PAIR}yyyyy` })]);
}
for (const tool of [
  { input: null }, { kind: "K", input: null }, { toolName: "N", kind: "K", input: null },
  { title: "T", toolName: "N", input: null },
  ...["pending", "in_progress", "completed", "failed", "denied", "stopped"].map((state) => (
    { title: "T", status: state, input: null })),
  ...payloads.flatMap((payload) => [
    { title: "T", input: payload, raw: "the raw" }, { title: "T", input: null, output: payload, raw: "the raw" },
    { title: "T", input: null, raw: payload },
  ]),
]) messages.push([assistant({ tools: [tool] })]);
rows.push({ kind: "progress", snapshot: null, value: status.readLatestTaskProgress(null) });
for (const list of messages) {
  const snapshot = { messages: list };
  rows.push({ kind: "progress", snapshot, value: status.readLatestTaskProgress(snapshot) });
}

// Command lines: K stands for an invented key.
const K = "Invented1234567890abcdefKEY";
const commands: Record<string, string> = {
  "flag --api-key, blank": `tool --api-key ${K} run`,
  "flag --api-key, equals": `tool --api-key=${K} run`,
  "flag --token, blank": `tool --token ${K} run`,
  "flag --token, equals": `tool --token=${K} run`,
  "flag --password, blank": `tool --password ${K} run`,
  "flag --password, equals": `tool --password=${K} run`,
  "flag --secret, blank": `tool --secret ${K} run`,
  "flag -p, blank": `tool -p ${K} run`,
  "flag -p, joined": `mysql -p${K} base`,
  "flag -u, name and key": `curl -u name:${K} https://host.example.test/a`,
  "variable API_KEY": `API_KEY=${K} tool run`,
  "variable EXAMPLE_API_KEY": `EXAMPLE_API_KEY=${K} tool run`,
  "variable GITHUB_TOKEN, exported": `export GITHUB_TOKEN=${K}`,
  "variable GITHUB_TOKEN, quoted": `GITHUB_TOKEN="${K}" tool run`,
  "variable PGPASSWORD": `PGPASSWORD=${K} psql`,
  "variable AWS_SECRET_ACCESS_KEY": `AWS_SECRET_ACCESS_KEY=${K} tool`,
  "variable with a plain name": `SESSION=${K} tool`,
  "address https, name and key": `curl https://name:${K}@host.example.test/a`,
  "address postgres, name and key": `psql postgres://name:${K}@host.example.test/base`,
  "address, key in the query": `curl "https://host.example.test/a?token=${K}&b=1"`,
  "address, api_key in the query": `curl "https://host.example.test/a?api_key=${K}"`,
  "address, key in the path": `curl https://host.example.test/hooks/${K}`,
  "address, bot token in the path": `curl https://host.example.test/bot123456:${K}/send`,
  "header bearer, double quotes": `curl -H "Authorization: Bearer ${K}" https://host.example.test`,
  "header bearer, single quotes": `curl -H 'Authorization: Bearer ${K}' https://host.example.test`,
  "header basic": `curl -H "Authorization: Basic ${K}" https://host.example.test`,
  "header x-api-key": `curl -H "x-api-key: ${K}" https://host.example.test`,
  "header cookie": `curl -H "Cookie: session=${K}" https://host.example.test`,
  "json apiKey, single quotes": `curl -d '{"apiKey":"${K}","a":1}' https://host.example.test`,
  "json password, single quotes": `curl -d '{"password":"${K}"}' https://host.example.test`,
  "json token, escaped quotes": `curl -d "{\\"token\\":\\"${K}\\"}" https://host.example.test`,
  "bare key, no name": `echo ${K}`,
  "bare key, sk- in front": `echo sk-${K}`,
  "bare key, ghp_ in front": `echo ghp_${K}`,
  "key into stdin": `echo ${K} | tool login --password-stdin`,
  "private key block": `echo "-----BEGIN PRIVATE KEY-----\n${K}\n-----END PRIVATE KEY-----"`,
};
for (const [form, text] of Object.entries(commands)) {
  const value = redactFeedbackText(text);
  rows.push({ kind: "redact", form, text, value, passes: value.includes(K) });
}
for (const text of ["ls -l", "cat /Users/example-user/project/a.txt", "/Users/example-user/project/a.txt"]) {
  rows.push({ kind: "redact", form: "plain", text, value: redactFeedbackText(text), passes: false });
}

// A cut inside a pair leaves a half that is no text of JSON: such a value is written as its units.
for (const row of rows) {
  if (typeof row.value === "string" && !row.value.isWellFormed()) {
    const half = row.value;
    row.units = Array.from({ length: half.length }, (_, at) => half.charCodeAt(at));
    delete row.value;
  }
}

const mode = process.argv[2];
const seen = new Set<unknown>();
const shown = mode === "small"
  ? rows.filter((row) => !seen.has(row.kind) && seen.add(row.kind))
  : rows;
const escape = (text: string): string =>
  text.replace(/[^\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const text = `${[{ kind: "meta", now: NOW, rows: shown.length }, ...shown]
  .map((row) => escape(JSON.stringify(row))).join("\n")}\n`;
if (mode === "small") {
  for (const row of shown) console.log(row.kind, escape(JSON.stringify(row.value)));
} else if (mode === "record") {
  const out = new URL("./status_formatting_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`rows ${shown.length + 1}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}

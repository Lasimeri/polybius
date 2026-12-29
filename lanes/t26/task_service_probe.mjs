// Rows of the original for session/zcodeTaskService.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/task_service_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/task_service_probe.mjs record
//
// A `trajectory` row is what the original's own reader (zcode-agent/modelTrajectory.ts) makes of an
// invented log. Its directory listing, its file reader and its logger are doubles: no file is read.
// The row holds the calls of the doubles.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const calls = [];
let log = { text: "", truncated: false };
globalThis.trajectoryDouble = {
  readdir: async (dir) => {
    calls.push(["readdir", dir]);
    return ["model-io-task.jsonl", "model-io-other.jsonl"];
  },
  readTrajectoryFileTail: async (path) => {
    calls.push(["read", path]);
    return { text: log.text, bytesRead: log.text.length, truncated: log.truncated };
  },
  resolveModelIODirs: () => ["/invented"],
  sanitizeSessionSegment: (value) => value,
  createServiceLogger: () => ({ debug: () => {} }),
};
const doubles = {
  "node:fs/promises": ["readdir"],
  "#src/zcode-agent/modelTrajectoryFileTail.js": ["readTrajectoryFileTail", "resolveModelIODirs", "sanitizeSessionSegment"],
  "#src/logger/serviceLogger.js": ["createServiceLogger"],
};
registerHooks({
  resolve: (specifier, context, next) =>
    specifier in doubles && context.parentURL?.endsWith("/modelTrajectory.ts")
      ? { url: `data:text/javascript,export const { ${doubles[specifier].join(", ")} } = globalThis.trajectoryDouble;`, format: "module", shortCircuit: true }
      : next(specifier, context),
});

const out = fileURLToPath(new URL("./task_service_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const load = (path) => import(new URL(path, packages).href);
const contract = await load("services/src/session/zcodeTaskService.ts");
const { readModelTrajectory } = await load("services/src/zcode-agent/modelTrajectory.ts");

const rows = [{ kind: "meta", node: process.version }];
const name = "IZCodeTaskService";
rows.push({ kind: "descriptor", name, values: Object.keys(contract), descriptor: contract[name] });

const record = (more) => ({ type: "model_io", sessionId: "task", ...more });
const said = (content, role = "user") => record({ requestId: "request", startedAt: "2030-01-01T00:00:00.000Z", request: { messages: [{ role, content }] } });
const parts = {
  text: { type: "text", text: "one" },
  reasoning: { type: "reasoning", text: "why" },
  "tool-call": { type: "tool-call", toolCallId: "call", toolName: "Read", input: { path: "a", deep: [1, null] } },
  "tool-call-least": { type: "tool-call" },
  "tool-call-null": { type: "tool-call", toolName: "Read", input: null, args: null },
  "tool-result": { type: "tool-result", toolCallId: "call", toolName: "Read", output: "text" },
  "tool-result-least": { type: "tool-result" },
  "tool-result-null": { type: "tool-result", output: null, result: null },
  image: { type: "image", mediaType: "image/png" },
  "image-least": { type: "image" },
  unknown: { type: "other", value: [true] },
  "unknown-null": null,
};
const full = record({
  requestId: "request",
  attempt: 2,
  startedAt: "2030-01-01T00:00:00.000Z",
  completedAt: "2030-01-01T00:00:01.500Z",
  durationMs: 1500.25,
  turnId: "turn",
  traceId: "trace",
  querySource: "main",
  model: { modelId: "model", providerId: "provider", role: "main", source: "config" },
  request: { messages: [{ role: "system", content: "rules" }, { role: "user", content: [parts.text] }], toolNames: ["Read", "Edit"] },
  response: {
    finishReason: "stop",
    text: "answer",
    reasoningText: "why",
    toolCalls: [{ toolCallId: "call", toolName: "Read", input: { path: "a" } }],
    usage: { inputTokens: 10, outputTokens: 5, totalTokens: 15, cacheReadTokens: 3, reasoningTokens: 2 },
    responseId: "response",
    modelId: "model-answered",
  },
  error: { name: "TypeError", message: "failed", stack: "at one" },
});
const cases = [
  ["no-record", [], {}],
  ["least", [record({})], {}],
  ["full", [full], {}],
  ["response-least", [record({ response: {} })], {}],
  ["error-least", [record({ error: { message: "failed" } })], {}],
  ["cut-by-the-reader", [full], { truncated: true }],
  ["cut-by-the-limit", [record({ requestId: "a" }), record({ requestId: "b" })], { limit: 1 }],
  ...["subagent", "compact", "session_title", "invented"].map((source) => [`source-${source}`, [record({ querySource: source })], {}]),
  ...Object.entries(parts).map(([form, part]) => [`part-${form}`, [said([part], form.startsWith("tool-result") ? "tool" : "user")], {}]),
];
for (const [form, records, { truncated = false, limit }] of cases) {
  calls.length = 0;
  log = { text: records.map((value) => JSON.stringify(value)).join("\n"), truncated };
  rows.push({ kind: "trajectory", form, result: await readModelTrajectory("task", limit), calls: [...calls] });
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  console.log(lines.filter((line) => /"descriptor"|"form":"(full|least|part-tool-call-null|part-tool-call-least)"/.test(line)).join("\n"));
  console.log(rows.filter(({ kind }) => kind === "trajectory").map(({ form, result }) => `${form}: ${result.records.map(({ callSource }) => callSource?.kind)}`).join("; "));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}

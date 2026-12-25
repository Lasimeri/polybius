// Lane t23 run 52, item 2: `readSessionContextHandler` (core, tool/handlers/read-session-context.ts
// 119 to 157) with `extractWithLite` (228 to 283) and `generateLiteExtraction` (285 to 365) of the
// compiled original, over a model DOUBLE. No network, no real model.
// Pinned in crates/zc-core/src/tool/handlers/read_session_context.rs.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/read_session_context_lite_probe.mjs
// node 26.15.0; 24.14.0 is not measured (no row holds an error text of the engine).
// With a word behind it, only the case of that name runs and nothing is written.
// One JSON object per case, in read_session_context_lite_probe.out:
//   { case, input, session, messages, turnId, maxOutput, answers, asked, out, text }
//   maxOutput: the model's largest output. answers: what the double gives, call by call: a text, or
//              { fails } for a rejection, or { cancels } for one after the call was cancelled.
//   asked:     of each call { messages, tools, options, signal, context }; signal: whether it is the
//              tool's own; context: the model invocation context that surrounds the call.
//   out:       { value } or { error: [name, message] }; text: what the model reads of it.
// A run of one letter of 40 or more stands in the record as {{letter*count}}.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const PACKAGES = new URL("../../../ref/ZCodium-build/apps/zcode-cli/packages/", import.meta.url);
const load = (path) => import(new URL(path, PACKAGES).href);
const { readSessionContextHandler } = await load("core/dist/tool/handlers/read-session-context.js");
const { formatReadSessionContextModelContent } = await load("core/dist/session-context/read-session-context.js");
const { getCurrentModelInvocationContext } = await load("contracts/dist/model/invocation-context.js");

const SESSION = {
  id: "sess_a", projectID: "p", taskType: "interactive", slug: "s", version: "1", title: "Fix the build", directory: "/w",
  time: { created: 1, updated: 1 },
};
const base = (id) => ({ id, sessionID: "sess_a" });
const text = (id, content) => ({ id: `${id}-p`, sessionID: "sess_a", messageID: id, type: "text", text: content });
const user = (id, content) => ({
  info: { ...base(id), role: "user", time: { created: 1700000000000 }, agent: "build" }, parts: [text(id, content)],
});
const assistant = (id, content) => ({
  info: {
    ...base(id), role: "assistant", time: { created: 1700000001000 }, parentID: "m0", mode: "build", agent: "build",
    path: { cwd: "/w", root: "/w" }, cost: 0, tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } },
  },
  parts: [text(id, content)],
});
const TALK = [user("m0", "Fix the build in src/main.rs"), assistant("m1", "The build is fixed."), user("m2", "Thanks")];
// 90 messages of about 3,000 characters: over the 80,000 that one call takes, and more than the
// five chunks of 28,000 that are read. The last ones do not hold the query's word: the last chunk
// is read beside the four best.
const LONG = Array.from({ length: 90 }, (_, at) =>
  (at % 2 === 0 ? user : assistant)(`m${at}`, `${at < 70 ? "build" : "later"} step ${at}${"abcdefg"[at % 7].repeat(3000)} end ${at}`));

const only = process.argv[2];
const rows = [];
const run = async (name, more, answers, { session = SESSION, messages = TALK, turnId = "turn_1", maxOutput = 32000 } = {}) => {
  if (only !== undefined && only !== name) return;
  const input = { sessionId: "sess_a", query: "build", ...more };
  const asked = [];
  const controller = new AbortController();
  const model = {
    optionSpecs: { reasoningLevel: { values: ["low", "high"] }, maxOutputTokens: { max: maxOutput } },
    generateText: async (request) => {
      const { messages: sent, tools, options, abortSignal, ...others } = request;
      if (Object.keys(others).length > 0) throw new Error(`${name}: an unknown member of the request`);
      asked.push(structuredClone({
        messages: sent, tools, options, signal: abortSignal === controller.signal, context: getCurrentModelInvocationContext() ?? null,
      }));
      const answer = answers[asked.length - 1];
      if (answer === undefined) return { text: "NO ANSWER LEFT" };
      if (typeof answer === "string") return { text: answer };
      if (answer.cancels !== undefined) controller.abort();
      throw new Error(answer.fails ?? answer.cancels);
    },
  };
  const context = {
    sessionId: "sess_current", toolCallId: "call_1", traceId: "trace_a", ...(turnId === null ? {} : { turnId }),
    abortSignal: controller.signal, model,
    sessionStore: { getSession: async () => session, messages: async () => messages },
  };
  let out;
  let shown = null;
  try {
    const value = await readSessionContextHandler(input, context);
    out = { value };
    shown = formatReadSessionContextModelContent(value);
  } catch (error) {
    out = { error: [error.name, error.message] };
  }
  if (asked.length !== answers.length) throw new Error(`${name}: ${asked.length} calls, ${answers.length} answers`);
  if (asked.some((call) => call.context === null)) throw new Error(`${name}: no invocation context`);
  rows.push({ case: name, input, session, messages, turnId, maxOutput, answers, asked, out, text: shown });
};
const HANDOFF = { strategy: "handoff" };
const NONE = "NO_RELEVANT_CONTEXT";

await run("one call", {}, ["  The build is fixed in `src/main.rs`.\n"]);
await run("one call handoff", { ...HANDOFF, maxTokens: 5000 }, ["# Handoff"]);
await run("one call of a small model", { maxTokens: 9000 }, ["Notes"], { maxOutput: 3000 });
await run("one call without a turn", {}, ["Notes"], { turnId: null });
await run("one call with a path", {}, ["Notes"], { session: { ...SESSION, path: "sub" } });
await run("one call with an empty path", {}, ["Notes"], { session: { ...SESSION, path: "" } });
await run("one call fails", {}, [{ fails: "the model is gone" }]);
await run("one call is cancelled", {}, [{ cancels: "stopped" }]);
await run("one call answers nothing", {}, [" \n "]);
await run("one call finds nothing", {}, [` ${NONE.toLowerCase()} \n`]);
await run("one call mentions the mark", {}, [`${NONE}.`]);
await run("chunks and a synthesis", { maxTokens: 4000 }, ["one", "two", NONE, "", "five", "All of it"], { messages: LONG });
await run("chunks handoff", HANDOFF, ["one", "two", "three", "four", "five", "# Handoff"], { messages: LONG });
await run("chunks and one answer", { maxTokens: 500 }, [NONE, "", "three", "", NONE], { messages: LONG });
await run("chunks and one long answer", { maxTokens: 1000 }, ["", "", `three ${"n".repeat(4500)}`, "", "", "Short"], { messages: LONG });
await run("chunks find nothing", {}, [NONE, NONE, "", "", ""], { messages: LONG });
await run("a chunk fails", {}, ["one", { fails: "the model is gone" }], { messages: LONG });
await run("a chunk is cancelled", {}, ["one", { cancels: "stopped" }], { messages: LONG });
await run("the synthesis finds nothing", {}, ["one", "two", "three", "four", "five", NONE], { messages: LONG });
await run("notes over the limit", {}, [..."pqrst"].map((letter) => letter.repeat(17000)).concat("Cut"), { messages: LONG });

const ascii = (line) => line.replace(/[^\x20-\x7e]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const plain = rows.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
if (plain.includes("{{") || plain.includes("*}")) throw new Error("the record holds the form of a run already");
const record = plain.replace(/([a-z])\1{39,}/g, (found, letter) => `{{${letter}*${found.length}}}`);
if (/home|1TB|NVMe/.test(record)) throw new Error("a fact of the machine stands in the record");
if (only === undefined) writeFileSync(fileURLToPath(new URL("read_session_context_lite_probe.out", import.meta.url)), record);
console.log(JSON.stringify({
  node: process.version, rows: rows.length, bytes: record.length, errors: rows.filter((row) => row.out.error).length,
  calls: rows.map((row) => row.asked.length).join(" "), ...(only === undefined ? {} : { sources: rows.map((row) => row.out.value?.source) }),
}));

// Lane t23 run 52, item 3: the topic branch of `readSessionContextHandler` (core, tool/handlers/
// read-session-context.ts 94 to 98) of the compiled original: the archive of the session's own user
// messages, and an attachment where the context has no `topicResourcePort`.
// Pinned in crates/zc-core/src/tool/handlers/read_session_context.rs.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/read_session_context_topic_probe.mjs
// node 26.15.0; 24.14.0 is not measured (the row "cancelled" holds an error text of the engine).
// With a word behind it, only the case of that name runs and nothing is written.
// One JSON object per case, in read_session_context_topic_probe.out:
//   { case, input, session, messages, cancelled, asked, out, text }
//   cancelled: whether the call is cancelled while the store answers `messages`.
//   asked:     [method, session id] of each call of the store. The context has a model; asking it is
//              an error of the probe.
//   out:       { value } or { error: [name, message] }; text: what the model reads of it.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const DIST = new URL("../../../ref/ZCodium-build/apps/zcode-cli/packages/core/dist/", import.meta.url);
const { readSessionContextHandler } = await import(new URL("tool/handlers/read-session-context.js", DIST).href);
const { formatReadSessionContextModelContent } = await import(new URL("session-context/read-session-context.js", DIST).href);

const SESSION = {
  id: "sess_current", projectID: "p", taskType: "interactive", slug: "s", version: "1", title: "Fix the build", directory: "/w",
  time: { created: 1, updated: 1 },
};
const user = (id, metadata) => ({
  info: { id, sessionID: "sess_current", role: "user", time: { created: 1700000000000 }, agent: "build", ...(metadata ? { metadata } : {}) },
  parts: [{ id: `${id}-p`, sessionID: "sess_current", messageID: id, type: "text", text: "build" }],
});
const record = (id, text, more = {}) => ({
  id, chatId: "chat", threadId: "thread", text, senderId: "ann", senderType: "user", createdAt: 1, ...more,
});
const source = (messages, more = {}) => ({
  botId: "bot", chatId: "chat", threadId: "thread", authorizationId: "auth", topicContext: { messages, hasGap: false }, ...more,
});
const intent = (command, botGroupSource) => ({ inputIntent: { sourceCommandId: command, botGroupSource } });
const TOPIC = [
  user("m1", intent("cmd1", source([record("r1", "The build is red"), record("r2", "Lunch?")]))),
  user("m2", intent("cmd2", source([
    record("r3", "The BUILD is green", { attachments: [{ name: "log" }] }), record("r4", "build bot", { senderType: "app" }),
  ]))),
];

const only = process.argv[2];
const rows = [];
const run = async (name, more, { messages = TOPIC, cancelled = false } = {}) => {
  if (only !== undefined && only !== name) return;
  const input = { query: "build", strategy: "topic", ...more };
  const asked = [];
  const controller = new AbortController();
  const context = {
    sessionId: "sess_current", toolCallId: "call_1", traceId: "trace_a", abortSignal: controller.signal,
    model: { generateText: () => { throw new Error(`${name}: the model was asked`); } },
    sessionStore: {
      getSession: async (id) => { asked.push(["getSession", id]); return SESSION; },
      messages: async ({ sessionID }) => {
        asked.push(["messages", sessionID]);
        if (cancelled) controller.abort();
        return messages;
      },
    },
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
  rows.push({ case: name, input, session: SESSION, messages, cancelled, asked, out, text: shown });
};

await run("archive", {});
await run("archive by the session's own id", { sessionId: "sess_current" });
await run("archive without a match", { query: "zzz" });
await run("archive of a session without a topic", {}, { messages: [user("m1")] });
await run("archive page", { cursor: 1 });
await run("archive pages", {}, {
  messages: [user("m1", intent("cmd1", source(Array.from({ length: 22 }, (_, at) => record(`r${at}`, `build ${at}`)))))],
});
await run("archive under a budget that is too small", { maxTokens: 200 });
await run("archive cancelled", {}, { cancelled: true });
await run("attachment without a port", { attachment: { messageId: "r3" } });
await run("attachment of an input without a port", { attachment: { inputId: "cmd2", messageId: "r3", index: 0 } });
await run("attachment that is not indexed", { attachment: { inputId: "cmd1", messageId: "r3" } });
await run("attachment without an authorization", { attachment: { messageId: "r3" } }, { messages: [user("m1")] });
await run("attachment cancelled", { attachment: { messageId: "r3" } }, { cancelled: true });

const ascii = (line) => line.replace(/[^\x20-\x7e]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const written = rows.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
if (/home|1TB|NVMe/.test(written)) throw new Error("a fact of the machine stands in the record");
if (only === undefined) writeFileSync(fileURLToPath(new URL("read_session_context_topic_probe.out", import.meta.url)), written);
console.log(JSON.stringify({
  node: process.version, rows: rows.length, bytes: written.length,
  ends: rows.map((row) => row.out.value?.status ?? row.out.error[1]),
}));

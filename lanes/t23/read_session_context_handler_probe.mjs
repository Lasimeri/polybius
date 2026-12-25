// Lane t23 run 51, item 2 step one: `readSessionContextHandler` (core, tool/handlers/
// read-session-context.ts 40 to 158) of the compiled original where a saved session is read and no
// model is asked. Pinned in crates/zc-core/src/tool/handlers/read_session_context.rs.
// Run from the repository: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/read_session_context_handler_probe.mjs
// node 26.15.0; 24.14.0 is not measured (no row holds an error text of the engine).
// One JSON object per case, in read_session_context_handler_probe.out:
//   { case, input, session, messages, model, fails, asked, out, text }
//   session, messages: what the store answers; fails: the message of the error of `messages`.
//   model:             whether the context has a model; asking it is an error of the probe.
//   asked:             [method, session id] of each call of the store.
//   out:               { value } or { error: [name, message] }; text: what the model reads of it.
import { writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("./node_ts_hooks.mjs");
const DIST = new URL("../../../ref/ZCodium-build/apps/zcode-cli/packages/core/dist/", import.meta.url);
const { readSessionContextHandler } = await import(new URL("tool/handlers/read-session-context.js", DIST).href);
const { formatReadSessionContextModelContent } = await import(new URL("session-context/read-session-context.js", DIST).href);

const SESSION = {
  id: "sess_a", projectID: "p", taskType: "interactive", slug: "s", version: "1", title: "Fix the build", directory: "/w",
  time: { created: 1, updated: 1 },
};
const base = (id) => ({ id, sessionID: "sess_a" });
const text = (id, content) => ({ id: `${id}-p`, sessionID: "sess_a", messageID: id, type: "text", text: content });
const user = (id, content, more = {}) => ({
  info: { ...base(id), role: "user", time: { created: 1700000000000 }, agent: "build", ...more }, parts: [text(id, content)],
});
const assistant = (id, content, more = {}) => ({
  info: {
    ...base(id), role: "assistant", time: { created: 1700000001000 }, parentID: "m0", mode: "build", agent: "build",
    path: { cwd: "/w", root: "/w" }, cost: 0, tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } }, ...more,
  },
  parts: [text(id, content)],
});
const TALK = [user("m0", "Fix the build in src/main.rs"), assistant("m1", "The build is fixed."), user("m2", "Thanks")];

const rows = [];
const run = async (name, input, { session = SESSION, messages = TALK, model = false, fails } = {}) => {
  const asked = [];
  const context = {
    sessionId: "sess_current", toolCallId: "call_1", traceId: "trace_a", abortSignal: new AbortController().signal,
    sessionStore: {
      getSession: async (id) => { asked.push(["getSession", id]); return session; },
      messages: async ({ sessionID }) => {
        asked.push(["messages", sessionID]);
        if (fails !== undefined) throw new Error(fails);
        return messages;
      },
    },
    ...(model ? { model: { generateText: () => { throw new Error(`${name}: the model was asked`); } } } : {}),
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
  rows.push({ case: name, input, session, messages, model, ...(fails === undefined ? {} : { fails }), asked, out, text: shown });
};
const ask = (more = {}) => ({ sessionId: "sess_a", query: "build", ...more });

await run("relevant", ask());
await run("handoff", ask({ strategy: "handoff" }));
await run("current", ask({ sessionId: "current" }), { session: { ...SESSION, id: "sess_current" } });
await run("session with a path", ask(), { session: { ...SESSION, path: "sub" } });
await run("session with an empty path", ask(), { session: { ...SESSION, path: "" } });
await run("no message", ask(), { messages: [] });
await run("no message and a model", ask(), { messages: [], model: true });
await run("nothing readable and a model", ask(), { messages: [user("m0", "hidden", { visibility: "model-only" })], model: true });
await run("nothing matches", ask({ query: "zzz" }));
await run("over a small budget", ask({ maxTokens: 500 }), { messages: [user("m0", `build ${"a".repeat(4500)}`), assistant("m1", "build b")] });
await run("messages fail", ask(), { fails: "database is locked" });
// A session with a compaction: the summary stands as a message beside those it sums up.
await run("compaction", ask(), {
  messages: [
    ...TALK,
    { ...user("m3", ""), parts: [{ id: "m3-p", sessionID: "sess_a", messageID: "m3", type: "compaction", auto: true, tail_start_id: "m2", summaryMessageId: "m4" }] },
    assistant("m4", "Summary: the build was fixed.", { summary: true, mode: "compaction", agent: "compaction" }),
    user("m5", "Now the build of the tests"),
  ],
});
// A cut branch: the session names the message it was taken back to, the store still has the rest.
const cut = { ...SESSION, revert: { messageID: "m2" } };
await run("cut branch", ask({ query: "thanks" }), { session: cut });
await run("cut branch handoff", ask({ strategy: "handoff" }), { session: cut });

const ascii = (line) => line.replace(/[^\x20-\x7e]/g, (unit) => "\\u" + unit.charCodeAt(0).toString(16).padStart(4, "0"));
const record = rows.map((row) => ascii(JSON.stringify(row))).join("\n") + "\n";
if (/home|1TB|NVMe/.test(record)) throw new Error("a fact of the machine stands in the record");
writeFileSync(fileURLToPath(new URL("read_session_context_handler_probe.out", import.meta.url)), record);
console.log(JSON.stringify({ node: process.version, rows: rows.length, bytes: record.length, errors: rows.filter((row) => row.out.error).length }));

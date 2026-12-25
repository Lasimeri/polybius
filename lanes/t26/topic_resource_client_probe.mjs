// Rows of the original for zcode-agent/topicResourceRelayClient.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_client_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_client_probe.mjs record
//
// Nothing is sent: the channel is a double of this probe that gives the replies of a row one after
// the other. A reply is `answer` (a value), `filled` (a chunk of that many bytes 0x61) or `fail`
// (a message); with `abort` the caller's signal fires while the call is open, before it is
// answered. A call beyond the replies is answered with null. Each row holds the calls (command,
// argument, whether it came with a token, whether that token's listener was called) and the
// result or the error. A text of base64 longer than 64 characters is written as its length and
// the SHA-256 of the text.
import { createHash } from "node:crypto";
import { existsSync, writeFileSync } from "node:fs";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./topic_resource_client_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const client = await import(new URL("services/src/zcode-agent/topicResourceRelayClient.ts", packages).href);
const rows = [{ kind: "meta", node: process.version }];

const sha256 = (data) => createHash("sha256").update(data).digest("hex");
const short = (text) => (text.length > 64 ? { length: text.length, sha256: sha256(text) } : text);

const run = async (what, name, replies, { value = request, aborted = false } = {}) => {
  const controller = new AbortController();
  if (aborted) controller.abort(new Error("stopped"));
  const calls = [];
  const channel = {
    async call(command, argument, token) {
      const call = { command, argument, token: token !== undefined, heard: false };
      const reply = replies[calls.length] ?? { answer: null };
      calls.push(call);
      token?.onCancellationRequested(() => {
        call.heard = true;
      });
      await setImmediate();
      if (reply.abort) controller.abort(new Error("stopped"));
      if (reply.fail !== undefined) throw new Error(reply.fail);
      return reply.filled === undefined ? reply.answer : { dataBase64: Buffer.alloc(reply.filled, 0x61).toString("base64") };
    },
  };
  let ended;
  try {
    const result = await client[what === "read" ? "readTopicResourceFromRelay" : "validateTopicResourceFromRelay"](channel, value, controller.signal);
    ended = { result: result === undefined ? null : { ...result, dataBase64: short(result.dataBase64) } };
  } catch (error) {
    ended = { error: error.message };
  }
  for (let turn = 0; turn < 4; turn += 1) await setImmediate();
  rows.push({ kind: what, name, value, aborted, replies, calls, ...ended });
};

const request = {
  requestId: "r",
  taskId: "t",
  inputId: "i",
  authorizationId: "a",
  messageId: "m",
  resourceIndex: 0,
  workspacePath: "/work",
  workspaceIdentity: "ssh://host/work",
  remoteSessionId: "remote",
};
const about = (data, more = {}) => ({
  answer: { fileName: "a.txt", mime: "text/plain", bytes: data.length, totalChunks: Math.ceil(data.length / 393216), checksum: `sha256:${sha256(data)}`, ...more },
});
const hello = about(Buffer.from("hello"));
const chunk = { answer: { dataBase64: "aGVsbG8=" } };
const done = { answer: { completed: true } };
const read = (name, replies, more) => run("read", name, replies, more);
const validate = (name, replies, more) => run("validate", name, replies, more);

await read("one-chunk", [hello, chunk, done]);
await read("two-chunks", [about(Buffer.alloc(393223, 0x61)), { filled: 393216 }, { filled: 7 }, done]);
await read("an-empty-file", [about(Buffer.alloc(0)), done]);
await read("bits-behind-the-end", [hello, { answer: { dataBase64: "aGVsbG9=" } }]);
await read("another-file-of-the-same-size", [hello, { answer: { dataBase64: "SEVMTE8=" } }]);
// What the beginning answers.
for (const [name, reply] of [
  ["null", { answer: null }],
  ["no-name", about(Buffer.from("a"), { fileName: "" })],
  ["a-foreign-member", about(Buffer.from("a"), { path: "/other" })],
  ["another-hash", about(Buffer.from("a"), { checksum: "md5:00" })],
  ["too-many-bytes", about(Buffer.from("a"), { bytes: 20971521 })],
  ["too-many-chunks", about(Buffer.from("a"), { totalChunks: 2 })],
  ["too-few-chunks", about(Buffer.from("a"), { totalChunks: 0 })],
  ["an-empty-file-with-a-chunk", about(Buffer.alloc(0), { totalChunks: 1 })],
  ["an-error", { fail: "Topic resource transfer busy" }],
]) {
  await read(`begin-${name}`, [reply]);
}
// What a chunk answers.
for (const [name, reply] of [
  ["null", { answer: null }],
  ["a-foreign-member", { answer: { dataBase64: "aGVsbG8=", more: 1 } }],
  ["too-short", { answer: { dataBase64: "aGVsbA==" } }],
  ["too-long", { answer: { dataBase64: "aGVsbG8h" } }],
  ["no-padding", { answer: { dataBase64: "aGVsbG8" } }],
  ["a-line-feed", { answer: { dataBase64: "aGVsbG8=\n" } }],
  ["above-the-limit", { filled: 393217 }],
  ["an-error", { fail: "Topic resource chunk unavailable" }],
]) {
  await read(`chunk-${name}`, [hello, reply]);
}
await read("the-second-chunk-fails", [about(Buffer.alloc(393223, 0x61)), { filled: 393216 }, { fail: "gone" }]);
await read("the-first-chunk-is-not-whole", [about(Buffer.alloc(393223, 0x61)), { filled: 7 }]);
// What the end answers.
for (const [name, reply] of [
  ["null", { answer: null }],
  ["false", { answer: { completed: false } }],
  ["one", { answer: { completed: 1 } }],
  ["a-text", { answer: "completed" }],
  ["a-foreign-member", { answer: { completed: true, more: 1 } }],
  ["an-error", { fail: "Group disabled" }],
]) {
  await read(`finish-${name}`, [hello, chunk, reply]);
}
await read("the-cleanup-fails-too", [{ fail: "busy" }, { fail: "closed" }]);
// The caller's signal.
await read("aborted-before", [], { aborted: true });
await read("aborted-during-the-beginning", [{ ...hello, abort: true }]);
await read("aborted-during-a-chunk", [hello, { ...chunk, abort: true }]);
await read("aborted-during-the-end", [hello, chunk, { ...done, abort: true }]);
await read("aborted-and-the-channel-fails", [hello, { fail: "Canceled", abort: true }]);
await read("aborted-during-a-wrong-beginning", [{ answer: null, abort: true }]);
await read("a-refused-request", [], { value: { ...request, file: "/other" } });
await read("a-refused-request-with-an-aborted-signal", [], { value: {}, aborted: true });
// The question alone.
for (const [name, reply] of [
  ["true", { answer: { valid: true } }],
  ["true-and-more", { answer: { valid: true, more: 1 } }],
  ["false", { answer: { valid: false } }],
  ["one", { answer: { valid: 1 } }],
  ["null", { answer: null }],
  ["a-text", { answer: "valid" }],
  ["an-error", { fail: "Group disabled" }],
  ["aborted-during-the-call", { answer: { valid: true }, abort: true }],
  ["aborted-and-the-channel-fails", { fail: "Canceled", abort: true }],
]) {
  await validate(name, [reply]);
}
await validate("aborted-before", [], { aborted: true });
await validate("a-refused-request", [], { value: { ...request, taskId: "" } });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, calls ${rows.flatMap(({ calls }) => calls ?? []).length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  for (const name of ["one-chunk", "aborted-and-the-channel-fails"]) {
    const { calls, result, error } = rows.find((row) => row.name === name);
    console.log(JSON.stringify({ name, calls: calls.map(({ command, token, heard }) => [command, token, heard]), result, error }));
  }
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

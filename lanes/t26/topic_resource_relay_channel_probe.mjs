// Rows of the original for zcode-agent/topicResourceRelayChannel.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_relay_channel_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_relay_channel_probe.mjs record
//
// Nothing is read, sent or asked: the three ports are doubles of this probe that wait until a step
// settles them. Each row is one channel under a mocked clock. A step is `call` (a name, a command,
// its value and, where there is one, the name of a token), `answer` and `fail` (the number of a
// port call, and what it gives), `fire` (the name of a token), `tick`, `listen` or `dispose`.
// Beside each step stand what `listen` threw, the port calls that began (with the number of their
// arguments), the open port calls whose signal fired, with its reason, and the calls that ended.
//
// A token comes from the original's own CancellationTokenSource, whose flag stays false when it is
// fired. The token named `flagged` is one whose flag is true from the start, which the interface
// allows and that source never makes. A row of the kind `difference` shows what the port does not
// do. Every text that could be a user's begins with MARK.
import { existsSync, writeFileSync } from "node:fs";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./topic_resource_relay_channel_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const { createTopicResourceRelayChannel } = await import(new URL("services/src/zcode-agent/topicResourceRelayChannel.ts", packages).href);
const { CancellationTokenSource, Event } = await import(new URL("rpc/src/foundation.ts", packages).href);
mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 });
const rows = [{ kind: "meta", node: process.version }];

const script = async (name, steps, { reply = true, kind = "script" } = {}) => {
  let calls = [];
  let aborted = [];
  let ended = [];
  const open = [];
  const sources = new Map();
  const port = (what) => (...args) => {
    const [request, signal] = args;
    const number = open.length;
    calls.push({ number, port: what, args: args.length, request });
    return new Promise((resolve, reject) => {
      const call = { settled: false, resolve, reject };
      open.push(call);
      if (!signal) return;
      const fired = () => {
        if (!call.settled) aborted.push([number, signal.reason.message]);
      };
      if (signal.aborted) fired();
      else signal.addEventListener("abort", fired);
    });
  };
  const source = (token) => {
    if (!sources.has(token)) sources.set(token, new CancellationTokenSource());
    return sources.get(token);
  };
  const tokenOf = (token) => {
    if (token === undefined) return undefined;
    if (token === "flagged") return { isCancellationRequested: true, onCancellationRequested: Event.None };
    return source(token).token;
  };
  const deps = { validate: port("validate"), read: port("read"), ...(reply ? { reply: port("reply") } : {}) };
  const { channel, dispose } = createTopicResourceRelayChannel(deps);
  const answers = [];
  for (const step of steps) {
    const [what, first, second, value, token] = step;
    let answer = null;
    if (what === "call") {
      channel.call("context", second, value, tokenOf(token)).then(
        (result) => ended.push({ name: first, result }),
        (error) => ended.push({ name: first, type: error.name, error: error.message }),
      );
    } else if (what === "answer") {
      open[first].settled = true;
      open[first].resolve(second);
    } else if (what === "fail") {
      open[first].settled = true;
      open[first].reject(new Error(second));
    } else if (what === "fire") {
      source(first).cancel();
    } else if (what === "tick") {
      mock.timers.tick(first);
    } else if (what === "listen") {
      try {
        channel.listen("context", "event");
      } catch (error) {
        answer = error.message;
      }
    } else if (what === "dispose") {
      dispose();
    } else {
      throw new Error("no such step");
    }
    for (let turn = 0; turn < 4; turn += 1) await setImmediate();
    ended.sort((a, b) => (a.name < b.name ? -1 : 1));
    answers.push({ step, answer, calls, aborted, ended });
    calls = [];
    aborted = [];
    ended = [];
  }
  rows.push({ kind, name, reply, answers });
};

const file = { kind: "file", filename: "a.txt", mimeType: "text/plain", dataBase64: "aGVsbG8=" };
const request = (id = "a", more = {}) => ({
  requestId: `read-${id}`,
  taskId: "task-a",
  inputId: "input-a",
  authorizationId: "auth-a",
  messageId: "message-a",
  resourceIndex: 0,
  workspacePath: "/work",
  workspaceIdentity: "ssh://host/work",
  remoteSessionId: "remote-a",
  ...more,
});
const key = (id = "a", taskId = "task-a") => ({ requestId: `read-${id}`, taskId });
const replyRequest = (more = {}) => ({
  taskId: "task-a",
  inputId: "input-a",
  toolCallId: "tool-a",
  parts: [{ type: "text", text: "MARK text" }],
  workspacePath: "/work",
  ...more,
});
const sent = { status: "sent", deliveryId: "delivery-a" };
const validate = (name, id = "a", token) => ["call", name, "validate", request(id), token];
const begin = (name = "b", id = "a", token) => ["call", name, "begin", request(id), token];
const chunk = (name = "c", token) => ["call", name, "chunk", { ...key(), index: 0 }, token];
const finish = (name = "f", token) => ["call", name, "finish", key(), token];
const cancel = (name = "x", token) => ["call", name, "cancel", key(), token];
const reply = (name = "r", token, more) => ["call", name, "reply", replyRequest(more), token];
const yes = (number) => ["answer", number, null];
const got = (number) => ["answer", number, file];
const fail = (number, text = "gone") => ["fail", number, text];
const fire = (token = "t") => ["fire", token];
const tick = (ms) => ["tick", ms];
const dispose = ["dispose"];
const ready = [begin(), yes(0), got(1), yes(2)];

// The transfer, through the channel.
await script("a-whole-transfer", [...ready, chunk(), yes(3), finish(), yes(4), cancel()]);
await script("cancel-says-whether-there-was-a-transfer", [...ready, cancel(), cancel("y")]);
await script("a-token-that-does-not-fire", [begin("b", "a", "t"), yes(0), got(1), yes(2), chunk("c", "t"), yes(3), finish("f", "t"), yes(4)]);
await script("the-token-fires-during-begin", [begin("b", "a", "t"), yes(0), fire(), begin("again")]);
await script("the-token-fires-during-a-chunk", [...ready, chunk("c", "t"), fire(), cancel()]);
await script("the-token-fires-during-the-end", [...ready, finish("f", "t"), fire(), cancel()]);
await script("the-token-fires-behind-the-answer", [begin("b", "a", "t"), yes(0), got(1), yes(2), fire(), cancel()]);
await script("the-token-of-a-second-begin-closes-the-first", [begin(), begin("again", "a", "t"), fire(), cancel()]);
await script("the-token-of-a-chunk-for-another-task", [...ready, ["call", "c", "chunk", { ...key("a", "other"), index: 0 }, "t"], fire(), cancel()]);
// Validations.
await script("a-validation", [validate("v"), yes(0)]);
await script("a-validation-that-is-refused", [validate("v"), fail(0, "Foreign workspace"), validate("w"), validate("x"), validate("y")]);
await script("two-validations-and-no-third", [validate("v"), validate("w", "b"), validate("x", "c"), yes(0), validate("y", "d"), yes(1), yes(2)]);
await script("a-bad-request-while-two-are-open", [validate("v"), validate("w", "b"), ["call", "x", "validate", {}]]);
await script("validations-and-transfers-are-counted-apart", [validate("v"), validate("w", "b"), begin("b", "c")]);
await script("the-token-fires-during-a-validation", [validate("v", "a", "t"), fire(), yes(0)]);
await script("the-token-fires-and-the-port-fails", [validate("v", "a", "t"), fire(), fail(0)]);
await script("an-aborted-validation-keeps-its-place-until-the-port-ends", [validate("v", "a", "t"), validate("w", "b"), fire(), validate("x", "c"), yes(0), validate("y", "d")]);
await script("the-token-fires-behind-a-validation", [validate("v", "a", "t"), yes(0), fire()]);
await script("the-limit-of-a-validation", [validate("v"), tick(119999), tick(1), yes(0)]);
await script("the-limit-and-the-port-fails", [validate("v"), tick(120000), fail(0)]);
await script("no-limit-behind-a-validation", [validate("v"), yes(0), validate("w"), tick(119999), yes(1)]);
// Replies.
await script("a-reply", [reply(), ["answer", 0, sent]]);
await script("a-reply-that-fails", [reply(), fail(0)]);
await script("a-reply-runs-on-behind-a-fired-token", [reply("r", "t"), fire(), ["answer", 0, sent]]);
await script("a-reply-has-no-limit", [reply(), tick(1000000), ["answer", 0, sent]]);
await script("a-reply-runs-on-behind-dispose", [reply(), dispose, ["answer", 0, sent]]);
await script("three-replies", [reply("p"), reply("q"), reply("r"), ["answer", 2, sent], ["answer", 0, sent], ["answer", 1, sent]]);
await script("a-host-without-a-reply", [reply()], { reply: false });
await script("a-bad-reply-on-a-host-without-one", [["call", "r", "reply", {}]], { reply: false, kind: "difference" });
for (const [name, more] of [
  ["a-foreign-member", { other: "MARK value" }],
  ["a-foreign-member-with-a-marked-name", { "MARK name": 1 }],
  ["no-parts", { parts: [] }],
  ["a-foreign-kind", { parts: [{ type: "MARK kind", text: "MARK text" }] }],
  ["a-foreign-member-of-a-part", { parts: [{ type: "text", text: "MARK text", other: "MARK value" }] }],
  ["a-long-text", { parts: [{ type: "text", text: `MARK ${"n".repeat(2000)}` }] }],
  ["a-text-that-is-a-number", { parts: [{ type: "text", text: 7 }] }],
  ["parts-that-are-a-text", { parts: "MARK text" }],
  ["an-empty-path", { workspacePath: "" }],
  ["a-foreign-trace", { trace: "MARK trace" }],
]) {
  await script(`refused-reply-${name}`, [reply("r", undefined, more)]);
}
// What is no command, and what is no request.
await script("no-such-command", [["call", "a", "arbitrary-method", request()], ["call", "b", "", request()], ["call", "c", "Begin", request()]]);
await script("listen", [["listen"], dispose, ["listen"]]);
for (const command of ["validate", "reply", "begin", "chunk", "finish", "cancel"]) {
  await script(`${command}-refuses`, [
    ["call", "a", command, null],
    ["call", "b", command, "MARK text"],
    ["call", "c", command, 7],
    ["call", "d", command, []],
    ["call", "e", command, {}],
    ["call", "f", command, { requestId: "read-a" }],
    ["call", "g", command, { requestId: 7, taskId: "" }],
  ]);
}
await script("no-argument", [["call", "a", "begin"], ["call", "b", "cancel"], ["call", "c", "validate"]], { kind: "difference" });
await script("a-foreign-member-behind-a-good-key", [
  ["call", "b", "begin", request("a", { other: "MARK value" })],
  ["call", "c", "chunk", { ...key(), index: 0, other: "MARK value" }],
  ["call", "f", "finish", { ...key(), other: "MARK value" }],
  ["call", "x", "cancel", { ...key(), other: "MARK value" }],
]);
// The end of the connection.
await script("dispose-during-a-validation", [validate("v"), validate("w", "b"), dispose, yes(0), fail(1)]);
await script("dispose-during-begin", [begin(), yes(0), dispose]);
await script("dispose-with-an-open-transfer", [...ready, dispose, cancel(), dispose]);
await script("every-command-behind-dispose", [
  dispose,
  validate("v"),
  reply(),
  begin(),
  chunk(),
  finish(),
  cancel(),
  ["call", "n", "arbitrary-method", {}],
  ["call", "o", "validate", {}],
]);
await script("a-token-whose-flag-is-true", [
  validate("v", "a", "flagged"),
  reply("r", "flagged"),
  begin("b", "a", "flagged"),
  chunk("c", "flagged"),
  finish("f", "flagged"),
  cancel("x", "flagged"),
  ["call", "n", "arbitrary-method", {}, "flagged"],
]);
await script("a-source-that-fired-before-the-call", [fire(), validate("v", "a", "t"), yes(0), begin("b", "a", "t"), yes(1)], { kind: "difference" });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const ends = rows.flatMap(({ answers }) => answers ?? []).flatMap(({ ended }) => ended);
const quoted = ends.filter(({ error }) => error?.includes("MARK")).length;
const summary = `rows ${rows.length}, steps ${rows.flatMap(({ answers }) => answers ?? []).length}, ends ${ends.length}, errors with a marked text ${quoted}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  for (const name of ["the-token-fires-during-a-validation", "a-reply-runs-on-behind-a-fired-token", "the-token-fires-during-begin"]) {
    const { answers } = rows.find((row) => row.name === name);
    for (const { step, ...rest } of answers) console.log(JSON.stringify([step.slice(0, 3), rest]).slice(0, 400));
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

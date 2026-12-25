// Rows of the original for zcode-agent/topicResourceRelay.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_relay_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_relay_probe.mjs record
//
// Nothing is read, sent or asked: the two ports are doubles of this probe that wait until a step
// settles them. Each row is one relay under a mocked clock. A step is `begin`, `chunk` or `finish`
// (a name and the value), `answer` and `fail` (the number of a port call, and what it gives),
// `answer-filled` (the number of a port call and a size: a file of that many bytes 0x61),
// `cancel`, `tick` or `dispose`. Beside each step stand what `cancel` answered, the port calls that
// began, the open port calls whose signal fired, with its reason, and the calls that ended. A chunk
// of more than 64 characters is written as its length and the SHA-256 of its text.
import { createHash } from "node:crypto";
import { existsSync, writeFileSync } from "node:fs";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./topic_resource_relay_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const { createTopicResourceRelay } = await import(new URL("services/src/zcode-agent/topicResourceRelay.ts", packages).href);
mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 });
const rows = [{ kind: "meta", node: process.version }];

const file = { kind: "file", filename: "a.txt", mimeType: "text/plain", dataBase64: "aGVsbG8=" };
const short = (result) =>
  result.dataBase64?.length > 64
    ? { length: result.dataBase64.length, sha256: createHash("sha256").update(result.dataBase64).digest("hex") }
    : result;

const script = async (name, steps) => {
  let calls = [];
  let aborted = [];
  let ended = [];
  const open = [];
  const port = (what) => (request, signal) => {
    const number = open.length;
    calls.push({ number, port: what, request });
    return new Promise((resolve, reject) => {
      const call = { settled: false, resolve, reject };
      open.push(call);
      const fired = () => {
        if (!call.settled) aborted.push([number, signal.reason.message]);
      };
      if (signal.aborted) fired();
      else signal.addEventListener("abort", fired);
    });
  };
  const relay = createTopicResourceRelay({ validate: port("validate"), read: port("read") });
  const answers = [];
  for (const step of steps) {
    const [what, first, second] = step;
    let answer = null;
    if (what === "begin" || what === "chunk" || what === "finish") {
      relay[what](second).then(
        (result) => ended.push({ name: first, result: short(result) }),
        (error) => ended.push({ name: first, error: error.message }),
      );
    } else if (what === "answer" || what === "answer-filled") {
      open[first].settled = true;
      open[first].resolve(what === "answer" ? second : { ...file, dataBase64: Buffer.alloc(second, 0x61).toString("base64") });
    } else if (what === "fail") {
      open[first].settled = true;
      open[first].reject(new Error(second));
    } else if (what === "cancel") {
      try {
        answer = relay.cancel(first);
      } catch (error) {
        answer = error.message;
      }
    } else if (what === "tick") {
      mock.timers.tick(first);
    } else if (what === "dispose") {
      relay.dispose();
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
  rows.push({ kind: "script", name, answers });
};

const request = (id = "a") => ({
  requestId: `read-${id}`,
  taskId: "task-a",
  inputId: "input-a",
  authorizationId: "auth-a",
  messageId: "message-a",
  resourceIndex: 0,
  workspacePath: "/work",
  workspaceIdentity: "ssh://host/work",
  remoteSessionId: "remote-a",
});
const key = (id = "a", taskId = "task-a") => ({ requestId: `read-${id}`, taskId });
const begin = (name = "b", id = "a") => ["begin", name, request(id)];
const chunk = (name, index, id = "a") => ["chunk", name, { ...key(id), index }];
const finish = (name = "f", id = "a") => ["finish", name, key(id)];
const cancel = (id = "a") => ["cancel", key(id)];
const yes = (number) => ["answer", number, null];
const got = (number, more = {}) => ["answer", number, { ...file, ...more }];
const filled = (number, size) => ["answer-filled", number, size];
const dispose = ["dispose"];
const ready = [begin(), yes(0), got(1), yes(2)];

// The cases of the original's own test.
await script("a-whole-transfer", [...ready, ["chunk", "other", { ...key("a", "other"), index: 0 }], chunk("c", 0), yes(3), finish(), yes(4), chunk("late", 0), dispose]);
await script("the-group-is-switched-off-before-the-end", [...ready, finish(), ["fail", 3, "Group disabled"], cancel(), dispose]);
await script("dispose-during-the-read", [begin(), yes(0), dispose, got(1)]);
await script("two-transfers-and-no-third", [...ready, begin("c", "b"), yes(3), got(4), yes(5), begin("d", "c"), ["tick", 119999], ["tick", 1], cancel(), begin("e", "c")]);
await script("a-late-answer-for-a-reused-id", [begin("old"), yes(0), cancel(), begin("new"), yes(2), got(3), yes(4), got(1), chunk("c", 0), yes(5)]);
await script("a-late-error-for-a-reused-id", [begin("old"), yes(0), cancel(), begin("new"), yes(2), got(3), yes(4), ["fail", 1, "gone"], chunk("c", 0), yes(5)]);
// Where a transfer begins.
await script("refused-by-the-first-question", [begin(), ["fail", 0, "Group disabled"], cancel(), begin("again")]);
await script("the-read-fails", [begin(), yes(0), ["fail", 1, "gone"], cancel()]);
await script("refused-by-the-second-question", [begin(), yes(0), got(1), ["fail", 2, "Group disabled"], cancel()]);
await script("the-same-id-while-it-is-open", [begin(), begin("again"), yes(0), got(1), yes(2), begin("third")]);
await script("cancelled-in-the-first-question", [begin(), cancel(), yes(0)]);
await script("cancelled-in-the-second-question", [begin(), yes(0), got(1), cancel(), yes(2), chunk("c", 0)]);
await script("cancel-with-another-task", [begin(), ["cancel", key("a", "other")], cancel(), cancel()]);
await script("the-limit-during-the-read", [begin(), yes(0), ["tick", 119999], ["tick", 1], got(1)]);
await script("the-limit-counts-from-the-beginning", [begin(), yes(0), ["tick", 60000], got(1), yes(2), ["tick", 59999], chunk("c", 0), ["tick", 1], yes(3)]);
await script("no-limit-behind-the-end", [...ready, finish(), yes(3), begin("again"), ["tick", 119999], yes(4)]);
// What the file may be.
await script("an-empty-file", [begin(), yes(0), got(1, { dataBase64: "" }), yes(2), finish(), yes(3)]);
await script("an-empty-file-has-no-chunk", [begin(), yes(0), got(1, { dataBase64: "" }), yes(2), chunk("c", 0), yes(3), cancel()]);
await script("no-data", [begin(), yes(0), ["answer", 1, { kind: "file", filename: "a.txt", mimeType: "text/plain", localPath: "/work/a.txt" }], cancel()]);
for (const [name, dataBase64] of [
  ["no-padding", "aGVsbG8"],
  ["a-blank", "aGVs bG8="],
  ["a-line-feed", "aGVsbG8=\n"],
  ["the-other-alphabet", "-_-_"],
  ["bits-behind-the-end", "aGVsbG9="],
  ["no-base64", "!!!!"],
  ["one-character", "a"],
]) {
  await script(`encoding-${name}`, [begin(), yes(0), got(1, { dataBase64 }), cancel()]);
}
await script("no-name", [begin(), yes(0), got(1, { filename: "" }), cancel()]);
await script("a-long-name", [begin(), yes(0), got(1, { filename: "n".repeat(1025) }), cancel()]);
await script("no-mime", [begin(), yes(0), got(1, { mimeType: "" }), cancel()]);
await script("one-whole-chunk", [begin(), yes(0), filled(1, 393216), yes(2), chunk("c", 0), yes(3), chunk("d", 1), yes(4), cancel()]);
await script("one-byte-more-than-a-chunk", [begin(), yes(0), filled(1, 393217), yes(2), chunk("c", 1), yes(3), chunk("d", 0), yes(4), finish(), yes(5)]);
await script("the-largest-file", [begin(), yes(0), filled(1, 20971520), yes(2), chunk("c", 53), yes(3), chunk("d", 54), yes(4)]);
await script("one-byte-above-the-largest-file", [begin(), yes(0), filled(1, 20971521), cancel()]);
await script("two-bytes-above-the-largest-file", [begin(), yes(0), filled(1, 20971522), cancel()]);
// Chunks and the end.
await script("a-chunk-before-the-bytes-closes-the-transfer", [begin(), yes(0), chunk("c", 0), yes(2), cancel(), got(1)]);
await script("an-end-before-the-bytes-closes-the-transfer", [begin(), yes(0), finish(), cancel(), got(1)]);
await script("a-chunk-that-is-not-there-closes-the-transfer", [...ready, chunk("c", 1), yes(3), chunk("d", 0)]);
await script("the-group-is-switched-off-before-a-chunk", [...ready, chunk("c", 0), ["fail", 3, "Group disabled"], cancel()]);
await script("cancelled-during-a-chunk", [...ready, chunk("c", 0), cancel(), yes(3)]);
await script("two-chunks-and-the-first-fails", [...ready, chunk("c", 0), chunk("d", 0), ["fail", 3, "Group disabled"], yes(4)]);
await script("the-same-chunk-twice", [...ready, chunk("c", 0), yes(3), chunk("d", 0), yes(4)]);
await script("the-end-during-a-chunk", [...ready, chunk("c", 0), finish(), yes(4), yes(3)]);
await script("a-chunk-during-the-end", [...ready, finish(), chunk("c", 0), yes(4), yes(3), cancel()]);
await script("cancelled-during-the-end", [...ready, finish(), cancel(), yes(3)]);
await script("two-ends", [...ready, finish("f"), finish("g"), yes(3), yes(4)]);
await script("the-end-with-another-task", [...ready, ["finish", "f", key("a", "other")], cancel()]);
// Dispose.
await script("nothing-behind-dispose", [...ready, dispose, chunk("c", 0), finish(), cancel(), begin("again"), dispose]);
await script("a-wrong-request-behind-dispose", [dispose, ["begin", "b", {}], ["chunk", "c", {}], ["finish", "f", {}], ["cancel", {}]]);
// What the schemas refuse.
for (const [name, more] of [
  ["a-foreign-member", { file: "/other" }],
  ["an-empty-id", { requestId: "" }],
  ["no-path", { workspacePath: "" }],
  ["a-broken-index", { resourceIndex: 0.5 }],
  ["a-foreign-trace", { trace: { other: 1 } }],
]) {
  await script(`refused-request-${name}`, [["begin", "b", { ...request(), ...more }]]);
}
await script("a-request-with-a-trace", [["begin", "b", { ...request(), trace: { traceId: "0123456789abcdef0123456789abcdef" } }]]);
await script("refused-keys-leave-the-transfer", [...ready, chunk("c", -1), chunk("d", 0.5), ["chunk", "e", key()], ["finish", "f", { ...key(), index: 0 }], ["cancel", { requestId: "read-a" }], cancel()]);

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, steps ${rows.flatMap(({ answers }) => answers ?? []).length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (process.argv[2] === "small") {
  for (const name of ["a-chunk-before-the-bytes-closes-the-transfer", "encoding-no-padding"]) {
    const { answers } = rows.find((row) => row.name === name);
    for (const { step, ...rest } of answers) console.log(JSON.stringify([step.slice(0, 2), rest]).slice(0, 700));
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

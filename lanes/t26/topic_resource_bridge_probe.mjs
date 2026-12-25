// Rows of the original for zcode-agent/topicResourceBridge.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_bridge_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/topic_resource_bridge_probe.mjs record
//
// Nothing is read, sent or asked: the three ports are doubles of this probe that wait until a step
// settles them. Each row is one bridge under a mocked clock. A step is `new` (how the ports are
// handed in), `read` (a name, the request, a trace or null), `answer` and `fail` (the number of a
// port call, and what it gives), `cancel`, `tick`, `dispose`, or `turn` (the ports that a bridge
// with a function gets from now on). Beside each step stand what `cancel` answered, the port calls
// that began, the open port calls whose signal fired, with its reason, and the reads that ended.
import { existsSync, writeFileSync } from "node:fs";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./topic_resource_bridge_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const { createTopicResourceBridge } = await import(new URL("services/src/zcode-agent/topicResourceBridge.ts", packages).href);
mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 });
const rows = [{ kind: "meta", node: process.version }];

const script = async (name, steps) => {
  let bridge;
  let via = "A";
  let calls = [];
  let aborted = [];
  let ended = [];
  const open = [];
  const port = (from, what) => (request, ...rest) => {
    const attachment = what === "upload" ? rest.shift() : undefined;
    const [signal, trace] = rest;
    const number = open.length;
    calls.push({ number, via: from, port: what, request, attachment: attachment ?? null, trace: trace ?? null });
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
  const ports = (from) => ({ validate: port(from, "validate"), read: port(from, "read"), upload: port(from, "upload") });
  const answers = [];
  for (const step of steps) {
    const [what, first, second, third] = step;
    let answer = null;
    if (what === "new") {
      if (first === "value") bridge = createTopicResourceBridge(ports("A"));
      else
        bridge = createTopicResourceBridge(() => {
          if (via === "none") throw new Error("no ports");
          return ports(via);
        });
    } else if (what === "read") {
      bridge.read(second, third ?? undefined).then(
        (result) => ended.push({ name: first, result }),
        (error) => ended.push({ name: first, error: error.message }),
      );
    } else if (what === "answer") {
      open[first].settled = true;
      open[first].resolve(second);
    } else if (what === "fail") {
      open[first].settled = true;
      open[first].reject(new Error(second));
    } else if (what === "cancel") {
      answer = bridge.cancel(first);
    } else if (what === "tick") {
      mock.timers.tick(first);
    } else if (what === "dispose") {
      bridge.dispose();
    } else if (what === "turn") {
      via = first;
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

const request = (id = "a", task = "task-a") => ({
  requestId: `request-${id}`,
  taskId: task,
  inputId: "input-a",
  authorizationId: "auth-a",
  messageId: "file-a",
  resourceIndex: 0,
});
const attachment = { kind: "file", filename: "a.txt", mimeType: "text/plain", sizeBytes: 2, dataBase64: "aGk=" };
const result = { ref: "artifact://a", fileName: "a.txt", mime: "text/plain", bytes: 2 };
const value = ["new", "value"];
const factory = ["new", "function"];
const read = ["read", "r", request(), null];
const got = ["answer", 0, attachment];
const sent = ["answer", 1, result];
const allowed = ["answer", 2, null];
const cancel = ["cancel", { requestId: "request-a", taskId: "task-a" }];
const dispose = ["dispose"];

await script("a-whole-read", [value, read, got, sent, allowed, cancel, dispose]);
await script("the-trace-reaches-every-port", [value, ["read", "r", request(), { traceId: "0123456789abcdef0123456789abcdef" }], got, sent, allowed]);
await script("the-authorization-ends-during-the-upload", [value, read, got, sent, ["fail", 2, "Group disabled"], cancel]);
await script("the-read-fails", [value, read, ["fail", 0, "gone"], cancel]);
await script("the-upload-fails", [value, read, got, ["fail", 1, "refused"], cancel]);
await script("cancelled-while-reading", [value, read, ["cancel", { requestId: "request-a", taskId: "other" }], cancel, got]);
await script("cancelled-while-uploading", [value, read, got, cancel, sent]);
await script("cancelled-while-validating", [value, read, got, sent, cancel, allowed]);
await script("cancelled-twice", [value, read, cancel, cancel, got, cancel]);
await script("a-port-that-fails-with-its-own-error-after-the-cancel", [value, read, cancel, ["fail", 0, "gave up"]]);
await script("cancel-of-nothing", [value, cancel]);
await script("the-limit-while-reading", [value, read, ["tick", 119999], ["tick", 1], got]);
await script("the-limit-over-all-three", [value, read, ["tick", 60000], got, ["tick", 30000], sent, ["tick", 29999], ["tick", 1], allowed]);
await script("a-cancel-behind-the-limit", [value, read, ["tick", 120000], cancel, got]);
await script("the-limit-behind-a-cancel", [value, read, cancel, ["tick", 120000], got]);
await script("no-limit-behind-the-end", [value, read, got, sent, allowed, ["tick", 120000], ["read", "s", request(), null], ["answer", 3, attachment], ["answer", 4, result], ["answer", 5, null]]);
await script("the-same-id-while-it-is-open", [value, read, ["read", "s", request("a", "task-b"), null], got, sent, allowed]);
await script("a-cancelled-id-stays-taken-until-its-port-ends", [value, read, cancel, ["read", "s", request(), null], got, ["read", "t", request(), null]]);
await script("two-reads-side-by-side", [value, read, ["read", "s", request("b"), null], cancel, got, ["answer", 1, attachment], ["answer", 2, result], ["answer", 3, null]]);
await script("dispose-with-two-reads-open", [value, read, ["read", "s", request("b"), null], ["answer", 1, attachment], dispose, cancel, got, ["answer", 2, result], ["read", "t", request("c"), null]]);
await script("a-cancel-then-dispose", [value, read, cancel, dispose, got]);
await script("dispose-twice", [value, dispose, dispose, read]);
await script("a-wrong-request-behind-dispose", [value, dispose, ["read", "r", {}, null]]);
await script("the-ports-of-a-function-stay-for-one-read", [factory, read, ["turn", "B"], got, ["read", "s", request("b"), null], sent, allowed]);
await script("a-function-that-fails-frees-the-id", [factory, ["turn", "none"], read, cancel, ["turn", "A"], ["read", "s", request(), null]]);
for (const [name, more] of [
  ["a-foreign-member", { workspacePath: "/other" }],
  ["an-empty-id", { requestId: "" }],
  ["a-long-task", { taskId: "t".repeat(257) }],
  ["a-negative-index", { resourceIndex: -1 }],
  ["a-broken-index", { resourceIndex: 0.5 }],
  ["no-text", { messageId: 7 }],
]) {
  await script(`refused-request-${name}`, [value, ["read", "r", { ...request(), ...more }, null]]);
}
await script("refused-request-null", [value, ["read", "r", null, null]]);
for (const [name, more] of [
  ["no-reference", { ref: "" }],
  ["no-name", { fileName: "" }],
  ["a-long-name", { fileName: "n".repeat(1025) }],
  ["no-mime", { mime: "" }],
  ["too-many-bytes", { bytes: 1_000_000_000_000 }],
]) {
  await script(`refused-result-${name}`, [value, read, got, ["answer", 1, { ...result, ...more }], allowed, cancel]);
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, steps ${rows.flatMap(({ answers }) => answers ?? []).length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const name of ["cancelled-while-uploading", "refused-request-an-empty-id"]) console.log(ascii(rows.find((row) => row.name === name)));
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

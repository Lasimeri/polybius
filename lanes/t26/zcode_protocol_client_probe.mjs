// Rows of the original for zcode-agent/zcodeProtocolClient.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/zcode_protocol_client_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/zcode_protocol_client_probe.mjs record
//
// Nothing is started or opened: the transport is a double, the timers are mocked. Each `script` row
// is one client. A step is an object with a member `do`: `new` (the client's options, whether the
// transport offers a wait), `request` (its name, its method, what else it is given), `message` and
// `close` (what the transport hands on), `tick`, `abort` (a request's name), `send` (how the
// transport takes what comes: `ok`, `fail`, `hold`), `release` (ends the held sends, by an error or
// not), `notify`, `respond`, `respondError`, `dispose`, `disposeAndWait`, `react` (steps that the
// next event of a kind takes from inside). `log` holds, in the order in which it happened, what the
// transport was given, each event with the client's state as its listener saw it, and each call that
// ended. Calls that end in one step without an event between them stand in the order of their names.
import { existsSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./zcode_protocol_client_probe.out", import.meta.url));
const taken = existsSync(out);
const services = new URL("../../../ref/ZCodium-build/packages/services/", import.meta.url);
const { DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS, ZCodeProtocolClient } = await import(
  new URL("src/zcode-agent/zcodeProtocolClient.ts", services).href
);
const { z } = createRequire(new URL("package.json", services))("zod");
const { Emitter } = await import(new URL("../rpc/src/foundation.ts", services).href);
mock.timers.enable({ apis: ["setTimeout"] });

const okSchema = z.object({ ok: z.boolean() });
const rows = [
  { kind: "meta", node: process.version },
  { kind: "constant", DEFAULT_ZCODE_PROTOCOL_REQUEST_TIMEOUT_MS },
];

const plain = (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));

// Without this listener node ends the process: a request that ends while its send is still awaited
// rejects a promise that nobody holds yet. `unhandled` in a log is such an error's text.
let unhandled = () => {};
process.on("unhandledRejection", (error) => unhandled(error));

const script = async (name, steps) => {
  let client;
  let log = [];
  unhandled = (error) => log.push({ unhandled: error.message });
  let sending = "ok";
  let held = [];
  const reactions = new Map();
  const signals = new Map();
  const message = new Emitter();
  const close = new Emitter();
  const state = () => ({
    pending: client.pendingRequestCount,
    operations: client.pendingOperationRequestCount,
    disposed: client.isDisposed,
  });
  const failure = (error, signal) => {
    if (signal?.aborted && error === signal.reason) return { cancelled: true };
    if (error.name === "ZodError") {
      return { name: error.name, issues: error.issues.map(({ code, path }) => ({ code, path })) };
    }
    const { name, message: text, code, data, method, requestId, timeoutMs } = error;
    return plain({ name, message: text, code, data, method, requestId, timeoutMs });
  };
  const follow = (label, promise, signal) => {
    promise.then(
      (value) => log.push({ ended: label, value: value === undefined ? "UNDEFINED" : plain(value) }),
      (error) => log.push({ ended: label, error: failure(error, signal) }),
    );
  };
  const listen = (event, kind) =>
    event((value) => {
      log.push({ event: kind, value: plain(value), state: state() });
      const now = reactions.get(kind) ?? [];
      reactions.delete(kind);
      for (const step of now) take(step);
    });
  const take = (step) => {
    const { do: what } = step;
    if (what === "new") {
      const transport = {
        kind: "memory",
        onMessage: message.event,
        onClose: close.event,
        send: (sent) => {
          log.push({ sent: plain(sent) });
          if (sending === "fail") return Promise.reject(new Error("the pipe is broken"));
          if (sending === "hold") return new Promise((resolve, reject) => held.push({ resolve, reject }));
          return Promise.resolve();
        },
        dispose: () => log.push({ transport: "dispose" }),
      };
      if (step.waits) {
        transport.disposeAndWait = async () => {
          log.push({ transport: "disposeAndWait" });
          if (step.waits === "fail") throw new Error("the transport did not end");
        };
      }
      client = step.options ? new ZCodeProtocolClient(transport, step.options) : new ZCodeProtocolClient(transport);
      listen(client.onNotification, "notification");
      listen(client.onRequest, "request");
      listen(client.onRequestTimeout, "timeout");
      listen(client.onPendingRequestsDrained, "drained");
      listen(client.onClose, "close");
    } else if (what === "request") {
      const controller = new AbortController();
      signals.set(step.name, controller);
      if (step.aborted) controller.abort(new Error("stopped"));
      const options = { ...step.options, signal: controller.signal };
      const promise = client.request(step.method, step.params, step.schema ? okSchema : undefined, options);
      follow(step.name, promise, controller.signal);
    } else if (what === "message") {
      message.fire(step.message);
    } else if (what === "close") {
      close.fire(step.event);
    } else if (what === "tick") {
      mock.timers.tick(step.ms);
    } else if (what === "abort") {
      signals.get(step.name).abort(new Error("stopped"));
    } else if (what === "send") {
      sending = step.how;
    } else if (what === "release") {
      const now = held;
      held = [];
      for (const { resolve, reject } of now) {
        if (step.fail) reject(new Error("the pipe is broken"));
        else resolve();
      }
    } else if (what === "notify") {
      follow(step.name, client.notify(step.method, step.params));
    } else if (what === "respond") {
      follow(step.name, client.respond(step.id, step.result));
    } else if (what === "respondError") {
      follow(step.name, client.respondError(step.id, step.error));
    } else if (what === "dispose") {
      client.dispose();
    } else if (what === "disposeAndWait") {
      follow(step.name, client.disposeAndWait());
    } else if (what === "react") {
      reactions.set(step.to, step.steps);
    } else {
      throw new Error("no such step");
    }
  };
  // Neighbouring ends are put in the order of their names.
  const ordered = (entries) => {
    const answer = [];
    let ends = [];
    const flush = () => {
      answer.push(...ends.sort((a, b) => (a.ended < b.ended ? -1 : 1)));
      ends = [];
    };
    for (const entry of entries) {
      if (entry.ended !== undefined) ends.push(entry);
      else {
        flush();
        answer.push(entry);
      }
    }
    flush();
    return answer;
  };
  const answers = [];
  for (const step of steps) {
    take(step);
    for (let turn = 0; turn < 4; turn += 1) await setImmediate();
    answers.push({ step, log: ordered(log), state: state() });
    log = [];
  }
  client.dispose();
  for (let turn = 0; turn < 4; turn += 1) await setImmediate();
  rows.push({ kind: "script", name, answers });
};

const fresh = (options, waits) => ({ do: "new", ...(options ? { options } : {}), ...(waits ? { waits } : {}) });
const request = (name, more = {}) => ({ do: "request", name, method: "session/read", params: { from: name }, ...more });
const observe = (name, more = {}) => request(name, { ...more, options: { lifecycle: "observation", ...more.options } });
const message = (value) => ({ do: "message", message: value });
const result = (id, value = { ok: true }) => message({ id, result: value });
const refusal = (id, error) => message({ id, error });
const tick = (ms) => ({ do: "tick", ms });
const abort = (name) => ({ do: "abort", name });
const send = (how) => ({ do: "send", how });
const release = (fail) => ({ do: "release", ...(fail ? { fail } : {}) });
const close = (event = {}) => ({ do: "close", event });
const dispose = { do: "dispose" };
const disposeAndWait = { do: "disposeAndWait", name: "end" };
const react = (to, ...steps) => ({ do: "react", to, steps });
const notify = { do: "notify", name: "n", method: "session/send", params: { text: "hello" } };
const respond = { do: "respond", name: "r", id: "s-1", result: { fine: true } };
const respondError = { do: "respondError", name: "e", id: 7, error: { code: -32000, message: "no", data: null } };
const frame = (phase, sequence, more = {}) =>
  message({
    method: "startup/storageState",
    params: {
      schemaVersion: 1,
      attemptId: "attempt-1",
      sequence,
      databaseId: "opaque-db",
      databaseKind: "session",
      phase,
      elapsedMs: 0,
      ...more,
    },
  });
const limit = (requestTimeoutMs) => ({ requestTimeoutMs });

const small = process.argv[2] === "small";
await script("an-answer", [fresh(), request("a", { schema: true }), result(1)]);
await script("a-limit", [fresh(limit(50)), request("a"), tick(49), tick(1)]);
await script("a-disposed-client", [fresh(), request("a"), dispose, request("b"), dispose]);
if (!small) {
  // The cases of the original's own test.
  await script("dispose-ends-every-request", [fresh(), request("a"), observe("b"), dispose]);
  await script("an-observation-out-of-time", [fresh(limit(100)), request("a"), observe("b", { options: { timeoutMs: 10 } }), tick(10), result(1), tick(100)]);
  await script("observations-do-not-drain", [fresh(), observe("a"), result(1), observe("b"), abort("b"), request("c"), observe("d"), result(3), result(4)]);
  await script("requests-wait-for-the-database", [fresh({ requireStorageStartup: true, requestTimeoutMs: 20 }), request("a"), frame("checking", 1), tick(1000), frame("ready", 2), tick(19), tick(1)]);
  await script("a-first-frame-stops-the-clocks", [fresh(limit(20)), request("a"), tick(19), frame("migrating", 1), tick(1000), request("b"), frame("ready", 2), tick(19), tick(1)]);
  await script("a-refused-result", [fresh(), request("a", { schema: true }), result(1, { ok: "yes" })]);
  await script("a-notification", [fresh(), message({ method: "session/event", params: { n: 1 } }), message({ method: "bare" })]);
  await script("a-trace", [fresh(), request("a", { options: { trace: { traceId: "trace-1" } } }), result(1)]);
  await script("a-limit-of-its-own", [fresh(limit(1000)), request("a", { options: { timeoutMs: 5 } }), request("b"), tick(5), tick(994), tick(1)]);
  await script("the-default-limit", [fresh(), request("a"), tick(179999), tick(1)]);
  await script("a-cancel", [fresh(), request("a"), abort("a"), result(1)]);
  await script("cancelled-before", [fresh(), request("a", { aborted: true }), request("b"), result(1)]);
  await script("a-request-of-the-agent", [fresh(), message({ id: "s-1", method: "session/ask", params: { q: 1 } }), respond, respondError]);
  // Answers.
  await script("answers-out-of-order", [fresh(), request("a"), request("b"), request("c"), result(3, 3), result(1, null), result(2, "two")]);
  await script("an-id-as-a-text", [fresh(), request("a"), result("1", "text")]);
  await script("ids-of-nobody", [fresh(), request("a"), result("01"), result(2), result(-1), result(""), refusal(9, { code: 1, message: "no" }), result(1)]);
  await script("an-answer-twice", [fresh(), request("a"), result(1, 1), result(1, 2), refusal(1, { code: 1, message: "late" })]);
  await script("an-error", [fresh(), request("a"), request("b"), request("c"), refusal(1, { code: -32601, message: "not known", data: { why: "x" } }), refusal(2, { code: 4, message: "null data", data: null }), refusal(3, { code: 0, message: "no data" })]);
  await script("no-params-and-null", [fresh(), request("a", { params: undefined }), request("b", { params: null }), result(1), result(2)]);
  await script("a-method-of-version-four", [fresh(), request("a", { method: "v4/controller/resync" }), result(1)]);
  await script("an-answer-behind-the-limit", [fresh(limit(10)), request("a"), tick(10), result(1)]);
  await script("a-refused-result-of-an-observation", [fresh(), observe("a", { schema: true }), result(1, null)]);
  // The transport.
  await script("a-send-that-fails", [fresh(), send("fail"), request("a"), send("ok"), request("b"), result(2)]);
  await script("an-answer-before-the-send-ends", [fresh(), send("hold"), request("a"), result(1), release()]);
  await script("a-send-that-fails-behind-its-answer", [fresh(), send("hold"), request("a"), result(1), release(true)]);
  await script("a-limit-during-a-send", [fresh(limit(10)), send("hold"), request("a"), tick(10), release()]);
  await script("a-cancel-during-a-send", [fresh(), send("hold"), request("a"), abort("a"), release()]);
  await script("a-dispose-during-a-send", [fresh(), send("hold"), request("a"), dispose, release(true)]);
  await script("calls-whose-send-fails", [fresh(), send("fail"), notify, respond, respondError]);
  await script("a-close", [fresh(), request("a"), observe("b"), close({ code: 1, reason: "exit code 1" }), request("c"), tick(180000), close()]);
  await script("a-close-without-a-reason", [fresh(), request("a"), close({ reason: "" })]);
  await script("a-close-with-observations-alone", [fresh(), observe("a"), close()]);
  await script("a-close-at-the-gate", [fresh({ requireStorageStartup: true }), request("a"), close(), request("b")]);
  // The end.
  await script("calls-behind-the-end", [fresh(), dispose, notify, respond, respondError, disposeAndWait, message({ method: "late" }), close()]);
  await script("an-end-that-waits", [fresh(null, "ok"), request("a"), disposeAndWait, dispose]);
  await script("an-end-that-waits-twice", [fresh(null, "ok"), dispose, disposeAndWait, disposeAndWait]);
  await script("an-end-that-fails", [fresh(null, "fail"), request("a"), disposeAndWait]);
  await script("an-end-without-a-wait", [fresh(), request("a"), disposeAndWait, disposeAndWait]);
  await script("a-dispose-at-the-gate", [fresh({ requireStorageStartup: true }), request("a"), dispose]);
  // The start of the database.
  await script("a-start-that-fails", [fresh({ requireStorageStartup: true }), request("a"), frame("failed", 1, { errorCode: "corrupt" }), request("b")]);
  await script("a-start-that-fails-behind-requests", [fresh(limit(20)), request("a"), observe("b"), frame("failed", 1, { errorCode: "io_error" }), request("c")]);
  await script("a-start-that-is-ready-at-once", [fresh(limit(20)), request("a"), tick(15), frame("ready", 1), tick(19), tick(1)]);
  await script("a-ready-that-comes-twice", [fresh(limit(20)), frame("ready", 1), request("a"), tick(15), frame("ready", 2), tick(5)]);
  await script("a-frame-that-is-refused", [fresh(limit(20)), request("a"), frame("checking", 0), tick(20)]);
  await script("a-silent-start", [fresh({ requireStorageStartup: true }), request("a"), tick(30000), request("b")]);
  await script("a-cancel-at-the-gate", [fresh({ requireStorageStartup: true }), request("a"), abort("a"), frame("ready", 1), request("b"), result(1)]);
  await script("an-answer-while-the-clocks-stand", [fresh(limit(20)), request("a"), request("b"), frame("migrating", 1), result(1), abort("b"), frame("ready", 2), tick(20)]);
  await script("a-limit-of-its-own-behind-ready", [fresh(limit(1000)), request("a", { options: { timeoutMs: 5 } }), frame("checking", 1), frame("ready", 2), tick(4), tick(1)]);
  // A listener that calls the client.
  await script("a-dispose-inside-a-timeout", [fresh(limit(10)), request("a"), request("b", { options: { timeoutMs: 50 } }), react("timeout", dispose), tick(10)]);
  await script("a-dispose-inside-a-drain", [fresh(), request("a"), react("drained", dispose), result(1)]);
  await script("a-dispose-inside-a-close", [fresh(), request("a"), react("close", dispose), close()]);
  await script("a-dispose-inside-a-notification", [fresh(), request("a"), react("notification", dispose), message({ method: "bye" })]);
  await script("an-answer-inside-a-request-of-the-agent", [fresh(), react("request", respond), message({ id: "s-1", method: "session/ask" })]);
  await script("a-notify-inside-a-drain", [fresh(), request("a"), react("drained", notify), result(1)]);
}

if (small) {
  for (const { name, answers } of rows.slice(2)) {
    for (const { step, log, state } of answers) console.log(name, step.do, JSON.stringify(log), JSON.stringify(state));
  }
} else if (process.argv[2] === "record" && !taken) {
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  // eslint-disable-next-line no-control-regex
  if (/[^\x00-\x7e]/.test(text) || /\/home|1TB-NVMe/.test(text)) throw new Error("a row names this machine");
  writeFileSync(out, text, { flag: "wx" });
  console.log(`${rows.length} rows`);
} else {
  console.log(taken ? "the record stands" : "small or record");
}

// Lane t23 run 30, item C1: app/node-repl-browser-broker.ts of the original, asked over its own socket.
// Run: HOME=<scratch home> TMPDIR=<probe-scratch> /usr/bin/node lanes/t23/node_repl_broker_probe.mjs [small]
// `small` prints the row of one case and writes nothing. The record is taken once, under real node,
// because a refused text answers with the engine's own message; every row names node and zod.
// No network: a socket file in the scratch folder. A scripted port, no browser.
//
// Kinds of rows:
// - exchange: `writes` go to the socket (a text; {bytes}; {fillTo: n} = spaces in front of the next text
//   until all bytes are n), TOKEN stands for the broker's token; `then` is what the client does next: "wait",
//   "half-close" (it ends its own side), "destroy". `port` is what the port answers: {value}, {throws: message},
//   {untilAbort: value} (it answers when its signal is aborted). `answer` is the WHOLE text the client got,
//   an id the client did not send stands as RANDOM-ID. `calls` is what reached the port. `logs` is the logger's.
// - life: creation, a directory that is missing, a path that is too long, close.
// - inject: injectNodeReplBrowserBroker; `same` says whether the answer is the object that went in.
import fs from "node:fs";
import { createRequire } from "node:module";
import { createConnection } from "node:net";
import { fileURLToPath } from "node:url";

const BUILD = "/path/to/polybius-dev/ref/ZCodium-build";
const SCRATCH = "/path/to/polybius-dev/target/t23/probe-scratch";
const OUT = fileURLToPath(new URL("./node_repl_broker_probe.out", import.meta.url));
const small = process.argv[2] === "small";
if (process.versions.bun) throw new Error("this probe asks node");
if (process.env.TMPDIR !== SCRATCH) throw new Error("TMPDIR is not the scratch folder");
// Taken twice: in the first take the folder of "a directory that is missing" was called no-such-folder,
// which made the path too long for a socket, so that row asked the wrong question. The second take
// changed that one row; it prints how many rows differ from the first.
const older = fs.existsSync(OUT) ? fs.readFileSync(OUT, "utf8") : "no-such-folder";
if (!small && !older.includes("no-such-folder")) throw new Error("the record exists");
const node = process.version;
const zod = createRequire(`${BUILD}/packages/shared/package.json`)("zod/package.json").version;

await import("./node_ts_hooks.mjs");
const { createNodeReplBrowserBroker, injectNodeReplBrowserBroker } = await import(
  `${BUILD}/apps/zcode-cli/packages/bootstrap/dist/app/node-repl-browser-broker.js`
);

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const rows = [];
const units = (text) => Array.from({ length: text.length }, (_, at) => text.charCodeAt(at));
const whole = (value) =>
  Array.isArray(value)
    ? value.map(whole)
    : value !== null && typeof value === "object"
      ? Object.fromEntries(Object.entries(value).map(([key, member]) => (typeof member === "string" && !member.isWellFormed() ? [`${key}Units`, units(member)] : [key, whole(member)])))
      : value;
const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const masked = (text) => text.replaceAll(SCRATCH, "SCRATCH");
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

let logs = [];
const log = (level) => (message, ...rest) => {
  const error = rest[0] instanceof Error ? rest.shift() : undefined;
  logs.push(JSON.parse(masked(JSON.stringify({ level, message, ...(error ? { error: error.message } : {}), fields: rest[0] })).replace(UUID, "RANDOM-ID")));
};
const logger = { debug: log("debug"), info: log("info"), warn: log("warn"), error: log("error"), child: () => logger };

let calls = [];
let script = {};
const answer = async (op, input) => {
  const { signal, ...rest } = input;
  const call = { op, input: JSON.parse(JSON.stringify(rest)), signal: signal instanceof AbortSignal };
  calls.push(call);
  if ("throws" in script) throw new Error(script.throws);
  if ("untilAbort" in script) {
    if (!signal.aborted) await new Promise((resolve) => signal.addEventListener("abort", resolve, { once: true }));
    call.aborted = signal.aborted;
    return script.untilAbort;
  }
  return script.value;
};
const port = { list: (input) => answer("list", input), execute: (input) => answer("execute", input) };

const broker = createNodeReplBrowserBroker({ browserControlPort: port, logger });
await broker.ready;

const ID = "3f0c2a52-8a63-4d0e-9b55-0c6a6a1f7d11";
const BROWSER = { id: "iab-1", generation: 7, type: "iab", name: "Browser", capabilities: { browser: [], tab: [] } };
const LIST = { id: ID, op: "list", runtimeScope: "main", token: "TOKEN", sessionId: "s-1" };
const EXECUTE = { id: ID, op: "execute", runtimeScope: "main", token: "TOKEN", sessionId: "s-1", browserId: "iab-1", browserGeneration: 7, command: { method: "getState" } };
const without = (value, ...keys) => Object.fromEntries(Object.entries(value).filter(([key]) => !keys.includes(key)));
const line = (value) => `${JSON.stringify(value)}\n`;
const command = (value) => ({ ...EXECUTE, command: value });
const locator = (more) => command({ method: "playwright", action: { name: "locator", selector: "button", operation: "click", ...more } });
const DONE = { value: { ok: true, value: "ready", elapsedMs: 1 } };
const SOME = { value: [BROWSER] };

const exchange = async (name, writes, { then = "wait", answers = DONE, spy } = {}) => {
  calls = [];
  logs = [];
  script = answers;
  const socket = createConnection(broker.socketPath);
  await new Promise((resolve, reject) => socket.once("connect", resolve).once("error", reject));
  const parts = [];
  socket.on("data", (part) => parts.push(part));
  const errors = [];
  socket.on("error", (error) => errors.push(error.code));
  const closed = new Promise((resolve) => socket.once("close", resolve));
  let fill = 0;
  for (const write of writes) {
    if (write.fillTo) {
      fill = write.fillTo;
      continue;
    }
    let bytes = write.bytes ? Buffer.from(write.bytes) : Buffer.from(write.replaceAll("TOKEN", broker.token));
    if (fill) bytes = Buffer.concat([Buffer.alloc(fill - bytes.length, 0x20), bytes]);
    fill = 0;
    await new Promise((resolve) => socket.write(bytes, resolve));
    // Two writes are two reads of the broker only when the first has arrived.
    if (writes.length > 1) await wait(20);
  }
  if (then === "half-close") socket.end();
  if (then === "destroy") {
    await wait(20);
    socket.destroy();
  }
  if (spy) await spy(socket);
  await closed;
  await wait(20);
  const text = Buffer.concat(parts).toString("utf8").replace(UUID, (id) => (writes.some((write) => typeof write === "string" && write.includes(id)) ? id : "RANDOM-ID"));
  rows.push({ kind: "exchange", name, writes, then, port: answers, answer: masked(text), calls, logs, ...(errors.length ? { clientErrors: errors } : {}), node, zod });
};
const one = (name, value, more) => exchange(name, [line(value)], more);

if (small) {
  await one("list", { ...LIST, turnId: "t-1" }, { answers: SOME });
  await one("a wrong member", { ...LIST, runtimeScope: "other" });
  await broker.close();
  for (const row of rows) console.log(ascii(whole(row)).slice(0, 900));
  process.exit(0);
}

// The good requests.
await one("list, every member", { ...LIST, turnId: "t-1", trace: { traceId: "tr-1", spanId: "sp-1", parentSpanId: "sp-0" } }, { answers: SOME });
await one("list, a subagent, no browser", { ...LIST, runtimeScope: "subagent" }, { answers: { value: [] } });
await one("execute, every member", { ...EXECUTE, turnId: "t-1", trace: { traceId: "tr-1" } });
await one("execute, a locator with every member", locator({ value: "v", arg: { a: [1, null] }, force: true, button: "left", modifiers: ["ControlOrMeta", "Shift"], state: "visible", selections: [{ value: "x" }, { index: 0 }], timeoutMs: 10000 }));
await one("execute, a command that failed", EXECUTE, { answers: { value: { ok: false, error: { code: "timeout", message: "the page did not answer" }, elapsedMs: 5 } } });
await one("execute, a value that is null", EXECUTE, { answers: { value: { ok: true, value: null, elapsedMs: 0 } } });
await one("the texts are trimmed", { ...EXECUTE, sessionId: "  s-1\t", turnId: " t-1 ", browserId: " iab-1\u00a0", trace: { traceId: " tr-1 " } });
await one("an id in capitals", { ...LIST, id: ID.toUpperCase() }, { answers: SOME });
await one("the nil id", { ...LIST, id: "00000000-0000-0000-0000-000000000000" }, { answers: SOME });
await exchange("a line that ends in CR LF", [`  ${JSON.stringify(LIST)}\r\n`], { answers: SOME });
await exchange("two lines in one write", [line(LIST) + line({ ...EXECUTE, id: "00000000-0000-4000-8000-000000000002" })], { answers: SOME });
await exchange("one line in three writes", [line(LIST).slice(0, 10), line(LIST).slice(10, 60), line(LIST).slice(60)], { answers: SOME });
await one("a text outside ASCII", { ...LIST, sessionId: "s-\u00e9\u4e2d" }, { answers: SOME });
{
  const [before, after] = JSON.stringify({ ...LIST, sessionId: "s-|" }).split("|");
  await exchange("a character cut between two writes", [before, { bytes: [0xc3] }, { bytes: [0xa9] }, `${after}\n`], { answers: SOME });
}
await exchange("a request of exactly 1 MiB", [{ fillTo: 1024 * 1024 }, line(LIST)], { answers: SOME });

// The port refuses.
await one("the port throws", EXECUTE, { answers: { throws: "Session s-1 is not controlled" } });
await one("the port throws on list", LIST, { answers: { throws: "no backend" } });
await one("the port throws without a text", EXECUTE, { answers: { throws: "" } });

// The token.
await one("a wrong token of the same length", { ...LIST, token: "0".repeat(64) });
await one("a wrong token of another length", { ...LIST, token: "0".repeat(40) });
await one("the token and one more", { ...LIST, token: "TOKEN0" });
await one("a token of 64 characters and more bytes", { ...LIST, token: "\u00e9".repeat(64) });
await one("a token of 64 bytes and fewer characters", { ...LIST, token: "\u00e9".repeat(32) });
await one("a token under 32 characters", { ...LIST, token: "0".repeat(31) });
await one("no token", without(LIST, "token"));
await one("a token that is a number", { ...LIST, token: 5 });
await one("a wrong token under the nil id", { ...LIST, id: "00000000-0000-0000-0000-000000000000", token: "0".repeat(64) });

// The id.
await one("no id", without(LIST, "id"));
await one("an id that is no UUID", { ...LIST, id: "request-1" });
await one("an id that is a number", { ...LIST, id: 7 });
await one("an id that is null", { ...LIST, id: null });
await one("an id of version 9", { ...LIST, id: "3f0c2a52-8a63-9d0e-9b55-0c6a6a1f7d11" });
await one("the nil id and an unknown key", { ...LIST, id: "00000000-0000-0000-0000-000000000000", extra: 1 });
await one("an id in capitals and an unknown key", { ...LIST, id: ID.toUpperCase(), extra: 1 });

// The members of the request.
await one("an unknown key", { ...LIST, timeout: 5 });
await one("two unknown keys", { ...EXECUTE, timeout: 5, more: null });
await one("a member of execute in list", { ...LIST, browserId: "iab-1" });
await exchange("an unknown key named __proto__", [`${JSON.stringify(LIST).slice(0, -1)},"__proto__":1}\n`]);
await one("no op", without(LIST, "op"));
await one("an unknown op", { ...LIST, op: "close" });
await one("an op that is null", { ...LIST, op: null });
await one("an unknown runtime scope", { ...LIST, runtimeScope: "other" });
await one("a session id that is a number", { ...LIST, sessionId: 5 });
await one("a session id of white space", { ...LIST, sessionId: " \u00a0" });
await one("an empty turn id", { ...LIST, turnId: "" });
await one("a turn id that is null", { ...LIST, turnId: null });
await one("a trace that is null", { ...LIST, trace: null });
await one("an empty trace", { ...LIST, trace: {} });
await one("an unknown key in the trace", { ...LIST, trace: { traceId: "t", flags: 1 } });
for (const [name, generation] of [["negative", -1], ["with a fraction", 1.5], ["a text", "7"], ["null", null], ["above the safe integers", 2 ** 53]]) await one(`a generation: ${name}`, { ...EXECUTE, browserGeneration: generation });
await one("no browser id, no generation, no command", without(EXECUTE, "browserId", "browserGeneration", "command"));
await one("many faults at once", { ...EXECUTE, id: 1, runtimeScope: 2, token: "short", browserGeneration: -1.5, command: { method: "click", x: "1", extra: 1 }, extra: 1 });

// The command.
await one("a command that is null", command(null));
await one("a command that is a text", command("getState"));
await one("an empty command", command({}));
await one("an unknown method", command({ method: "fly" }));
await one("an unknown key in the command", command({ method: "getState", timeout: 5 }));
await one("a member of a wrong type", command({ method: "click", x: "1", y: null }));
await one("a tab id that is null", command({ method: "getState", tabId: null }));
await one("an empty url", command({ method: "navigate", url: "" }));
await one("no url", command({ method: "navigate" }));
await one("an unknown button", command({ method: "click", x: 1, y: 1, button: "side" }));
await one("an unknown key modifier", command({ method: "click", x: 1, y: 1, modifiers: ["Shift", "Hyper"] }));
await one("modifiers that are a text", command({ method: "click", x: 1, y: 1, modifiers: "Shift" }));
await one("a count that is zero", command({ method: "snapshot", maxElements: 0 }));
await one("playwright without an action", command({ method: "playwright" }));
await one("an unknown action name", command({ method: "playwright", action: { name: "fly" } }));
await one("an unknown operation", locator({ operation: "fly" }));
await one("playwright's own name of the timeout", locator({ timeout: 10000 }));
for (const [name, timeoutMs] of [["null", null], ["zero", 0], ["negative", -5], ["with a fraction", 1.5], ["a text", "5"]]) await one(`a timeout: ${name}`, locator({ timeoutMs }));
await one("an unknown modifier of playwright", locator({ modifiers: ["Hyper"] }));
await one("an unknown state", locator({ state: "gone" }));
await one("no selection", locator({ operation: "selectOption", selections: [] }));
await one("a selection without a member", locator({ operation: "selectOption", selections: [{}] }));
await one("a selection with a wrong index", locator({ operation: "selectOption", selections: [{ value: "a" }, { index: -1 }] }));
await one("an empty selector", locator({ selector: "" }));

// No request at all.
for (const [name, text] of [["an empty line", ""], ["white space", " \t"], ["no JSON", "nope"], ["a cut object", '{"id":"3f0c2a52'], ["a trailing comma", '{"a":1,}'], ["a byte order mark", "\ufeff{}"], ["null", "null"], ["a number", "7"], ["a text", '"list"'], ["an array", "[]"], ["an empty object", "{}"]]) await exchange(`the line is ${name}`, [`${text}\n`]);
await exchange("bytes that are no UTF-8", [{ bytes: [0x7b, 0xff, 0xfe, 0x7d, 0x0a] }]);
await exchange("a request of 1 MiB and one byte", [{ fillTo: 1024 * 1024 + 1 }, line(LIST)]);
await exchange("more than 1 MiB without a line end", [{ fillTo: 1024 * 1024 + 1 }, "x"]);

// The client leaves.
await exchange("the client ends its side before the line ends", ['{"id":'], { then: "half-close" });
await exchange("the client ends its side and has sent nothing", [], { then: "half-close" });
await exchange("the client is gone before the line ends", ['{"id":'], { then: "destroy" });
await exchange("the client ends its side while the port works", [line(EXECUTE)], { then: "half-close", answers: { untilAbort: DONE.value } });
await exchange("the client is gone while the port works", [line(EXECUTE)], { then: "destroy", answers: { untilAbort: DONE.value } });
{
  // As the original's own test: gone and answered in one turn, so that the answer is written to nobody.
  calls = [];
  logs = [];
  let finish;
  let begun;
  const working = new Promise((resolve) => (begun = resolve));
  const held = new Promise((resolve) => (finish = resolve));
  const execute = port.execute;
  port.execute = async () => {
    begun();
    return { ok: true, value: await held, elapsedMs: 1 };
  };
  const socket = createConnection(broker.socketPath);
  await new Promise((resolve) => socket.once("connect", resolve));
  socket.write(line(EXECUTE).replace("TOKEN", broker.token));
  await working;
  socket.destroy();
  finish("A".repeat(4 * 1024 * 1024));
  await wait(200);
  port.execute = execute;
  rows.push({ kind: "exchange-dropped-in-the-answer", name: "the client is gone when 4 MiB are written", logs, node, zod });
}
await one("the broker still serves", LIST, { answers: SOME });

// Life.
const settled = async (promise, ms) => await Promise.race([promise.then(() => "resolved", (error) => `rejected: ${masked(error.message).replace(UUID, "RANDOM-ID")}`), wait(ms).then(() => "pending")]);
const shape = (it) => ({ socketPath: masked(it.socketPath).replace(UUID, "RANDOM-ID"), token: /^[0-9a-f]{64}$/.test(it.token) ? "64 hexadecimal digits" : it.token });
const life = (name, told) => rows.push({ kind: "life", name, ...told, logs, node, zod });
const connects = (path) => new Promise((resolve) => {
  const socket = createConnection(path);
  socket.once("connect", () => { socket.destroy(); resolve("connected"); });
  socket.once("error", (error) => resolve(error.code));
});
{
  logs = [];
  const guest = createConnection(broker.socketPath);
  await new Promise((resolve) => guest.once("connect", resolve));
  await wait(20);
  const exists = fs.existsSync(broker.socketPath);
  const closing = broker.close();
  const withGuest = await settled(closing, 200);
  const connectsMeanwhile = await connects(broker.socketPath);
  guest.destroy();
  const afterGuest = await settled(closing, 2000);
  const again = await settled(broker.close(), 2000);
  life("close with a guest inside", { ...shape(broker), exists, withGuest, connectsMeanwhile, afterGuest, existsAfter: fs.existsSync(broker.socketPath), connectsAfter: await connects(broker.socketPath), again });
}
{
  logs = [];
  const it = createNodeReplBrowserBroker({ browserControlPort: port, logger });
  const closed = await settled(it.close(), 2000);
  life("close before ready was awaited", { ...shape(it), closed, ready: await settled(it.ready, 200), existsAfter: fs.existsSync(it.socketPath) });
}
for (const [name, directory] of [["a directory that is missing", `${SCRATCH}/x`], ["a path that is too long", `${SCRATCH}/${"d".repeat(60)}`]]) {
  logs = [];
  process.env.TMPDIR = directory;
  const it = createNodeReplBrowserBroker({ browserControlPort: port, logger });
  process.env.TMPDIR = SCRATCH;
  const ready = await settled(it.ready, 2000);
  const closed = await settled(it.close(), 2000);
  life(name, { ...shape(it), ready, closed });
}
{
  logs = [];
  process.chdir(SCRATCH);
  const it = createNodeReplBrowserBroker({ browserControlPort: port, logger, platform: "win32" });
  const ready = await settled(it.ready, 2000);
  const closed = await settled(it.close(), 2000);
  life("the platform win32", { ...shape(it), ready, closed });
}

// The servers.
const given = { socketPath: "SCRATCH/broker.sock", token: "TOKEN" };
const inject = (name, servers, it) => {
  const before = JSON.stringify(servers);
  const result = injectNodeReplBrowserBroker(servers, it);
  rows.push({ kind: "inject", name, servers: JSON.parse(before), ...(it ? { broker: it } : {}), result, same: result === servers, untouched: JSON.stringify(servers) === before, node, zod });
};
const REPL = { type: "stdio", command: "node", args: ["server.js"] };
const REMOTE = { type: "http", url: "https://example.test/mcp" };
inject("no broker", { node_repl: REPL }, undefined);
inject("no server", {}, given);
inject("no node_repl", { other: REPL }, given);
inject("a node_repl of the type http", { node_repl: REMOTE }, given);
inject("a node_repl without an environment", { first: REPL, node_repl: REPL, remote: REMOTE }, given);
inject("a node_repl with an environment", { node_repl: { ...REPL, env: { A: "1", ZCODE_NODE_REPL_BROWSER_BROKER_TOKEN: "old", B: "2" }, cwd: "SCRATCH" } }, given);

fs.writeFileSync(OUT, rows.map((row) => `${ascii(whole(row))}\n`).join(""));
const kinds = Object.entries(Object.groupBy(rows, (row) => row.kind)).map(([kind, of]) => `${kind} ${of.length}`);
const olderLines = older.split("\n");
const changed = rows.filter((row, at) => ascii(whole(row)) !== olderLines[at]).map((row) => row.name);
console.log(`${rows.length} rows (${kinds.join(", ")}) under node ${node}, zod ${zod}; other than in the older take: ${changed.slice(0, 5).join(", ")} (${changed.length})`);
process.exit(0);

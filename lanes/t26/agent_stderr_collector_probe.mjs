// Rows of the original for zcode-agent/agentStderrCollector.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/agent_stderr_collector_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/agent_stderr_collector_probe.mjs record
//
// Each row is a script on one collector over a stream of the probe's own; nothing is started. A
// step is `collect` (the collector is made), `write` (one chunk, in hex), `end`, `error`,
// `destroy`, `read-out` (the stream is read by somebody else before the collector is made), `wait`
// (a name, a limit or null for the default), `tick` (the collector's clock moves, which is the
// probe's mock) or `pause` (real time goes by: readline keeps a clock of its own for a CR and the
// LF behind it, which no mock reaches). Beside each step stand the lines and the ended waits that
// came of it.
import { existsSync, writeFileSync } from "node:fs";
import { Readable } from "node:stream";
import { mock } from "node:test";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./agent_stderr_collector_probe.out", import.meta.url));
const taken = existsSync(out);
const { AgentStderrCollector, EXIT_STDERR_DRAIN_MS } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/zcode-agent/agentStderrCollector.ts");
mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 });
const rows = [{ kind: "meta", node: process.version, limit: EXIT_STDERR_DRAIN_MS }];

const script = async (name, steps, { silent = false } = {}) => {
  const input = new Readable({ read() {} });
  let lines = [];
  let drained = [];
  let collector;
  const answers = [];
  for (const step of steps) {
    const [what, first, limit] = step;
    if (what === "collect") {
      collector = silent ? new AgentStderrCollector(input) : new AgentStderrCollector(input, (line) => lines.push(line));
    } else if (what === "write") {
      input.push(Buffer.from(first, "hex"));
    } else if (what === "end") {
      input.push(null);
    } else if (what === "error") {
      input.destroy(new Error("refused"));
    } else if (what === "destroy") {
      input.destroy();
    } else if (what === "read-out") {
      input.resume();
    } else if (what === "wait") {
      (limit === null ? collector.waitForDrain() : collector.waitForDrain(limit)).then(() => drained.push(first));
    } else if (what === "tick") {
      mock.timers.tick(first);
    } else if (what === "pause") {
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, first);
    } else {
      throw new Error("no such step");
    }
    for (let turn = 0; turn < 4; turn += 1) await setImmediate();
    answers.push({ step, lines, drained: drained.sort() });
    lines = [];
    drained = [];
  }
  rows.push({ kind: "script", name, silent, answers });
};
const text = (value) => ["write", Buffer.from(value, "utf8").toString("hex")];
const hex = (value) => ["write", value];
const collect = ["collect"];
const end = ["end"];

await script("lf", [collect, text("a\nb\n"), end]);
await script("cr-lf", [collect, text("a\r\nb\r\n"), end]);
await script("cr", [collect, text("a\rb\r"), end]);
await script("line-separators", [collect, text("a\u2028b\u2029c\n"), end]);
await script("no-line-ends", [collect, text("a\u0085b\u000bc\u000cd\u0000e\n"), end]);
await script("empty-lines", [collect, text("\n\n\r\n\r\r\n\n"), end]);
await script("spaces-stay", [collect, text(" a \t\n"), end]);
await script("last-line-without-an-end", [collect, text("a\nb"), end]);
await script("only-a-last-line", [collect, text("a"), end]);
await script("nothing", [collect, end]);
await script("a-line-in-three-chunks", [collect, text("a"), text("b"), text("c\nd"), text("e\n"), end]);
await script("cr-then-lf-at-once", [collect, text("a\r"), text("\nb\n"), end]);
await script("cr-then-lf-late", [collect, text("a\r"), ["pause", 300], text("\nb\n"), end]);
await script("cr-then-two-lf", [collect, text("a\r"), text("\n\nb\n"), end]);
await script("cr-then-lf-alone-twice", [collect, text("a\r"), text("\n"), text("\n"), end]);
await script("cr-then-text", [collect, text("a\r"), text("b\r"), text("\nc"), end]);
await script("cr-then-cr", [collect, text("a\r"), text("\r"), text("\n"), end]);
await script("cr-then-late-text-then-lf", [collect, text("a\r"), ["pause", 300], text("b"), text("\n"), end]);
await script("separator-then-lf", [collect, text("a\u2028"), text("\nb"), end]);
await script("cr-lf-inside-a-longer-line", [collect, text("ab"), text("c\r"), text("\nd\r\ne"), end]);
await script("two-byte-character-cut", [collect, hex("61c3"), hex("a40a"), end]);
await script("three-byte-character-cut", [collect, hex("e2"), hex("82"), hex("ac0a"), end]);
await script("four-byte-character-cut", [collect, hex("f090"), hex("8d880a"), end]);
await script("line-separator-cut", [collect, hex("61e280"), hex("a8620a"), end]);
await script("cut-character-at-the-end", [collect, hex("61e282"), end]);
await script("cut-character-alone-at-the-end", [collect, hex("e282"), end]);
await script("cut-character-after-a-line-at-the-end", [collect, hex("610ae282"), end]);
await script("cut-character-then-a-letter", [collect, hex("e282"), hex("410a"), end]);
await script("cut-character-then-a-line-end", [collect, hex("61f09f98"), hex("0a"), end]);
await script("cr-then-half-a-character", [collect, hex("610d"), hex("e2"), hex("82ac0a"), end]);
await script("no-utf-8", [collect, hex("61ff620a"), hex("c0800a"), hex("eda0800a"), hex("e282410a"), hex("f09f410a"), hex("f59080800a"), hex("80800a"), end]);
await script("byte-order-mark", [collect, hex("efbbbf610a"), hex("efbbbf620a"), end]);
await script("an-error-with-a-line-open", [collect, text("a\nb"), ["wait", "w", 1000], ["error"]]);
await script("closed-with-a-line-open", [collect, text("a\nb"), ["wait", "w", 1000], ["destroy"]]);
await script("written-before-the-collector", [text("a\nb"), text("c\n"), end, collect, ["wait", "w", 1000]]);
await script("read-out-before-the-collector", [text("a\n"), end, ["read-out"], collect, ["wait", "w", 1000]]);
await script("closed-before-the-collector", [text("a\n"), ["destroy"], collect, ["wait", "w", 1000]]);
await script("default-limit", [collect, ["wait", "w", null], ["tick", 249], text("a\n"), ["tick", 1], text("b\n"), end]);
await script("a-wait-of-nothing", [collect, ["wait", "w", 0], ["tick", 1], text("a\n"), end]);
await script("the-end-before-the-limit", [collect, ["wait", "w", 100], text("a\nb"), end, ["tick", 100]]);
await script("no-wait-no-limit", [collect, text("a\n"), ["tick", 100000], text("b\n"), end, ["wait", "w", 100]]);
await script("a-shorter-wait-behind-a-longer", [collect, ["wait", "long", 200], ["tick", 50], ["wait", "short", 100], ["tick", 99], text("a\n"), ["tick", 1], text("b\n"), ["tick", 100]]);
await script("a-longer-wait-behind-a-shorter", [collect, ["wait", "short", 100], ["wait", "long", 200], ["tick", 99], text("a\n"), ["tick", 1], text("b\n"), ["tick", 100]]);
await script("a-later-wait-with-an-earlier-end", [collect, ["wait", "first", 100], ["tick", 60], ["wait", "second", 30], ["tick", 30], text("a\n")]);
await script("a-line-open-at-the-limit", [collect, text("a"), ["wait", "w", 100], ["tick", 100], text("b\n"), end]);
await script("a-wait-behind-the-limit", [collect, ["wait", "w", 100], ["tick", 100], ["wait", "later", 100], text("a\n"), end]);
await script("an-error-behind-the-limit", [collect, ["wait", "w", 100], ["tick", 100], ["error"], ["wait", "later", 100]]);
await script("nobody-hears", [collect, text("a\nb"), ["wait", "w", 100], end], { silent: true });

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, steps ${rows.flatMap(({ answers }) => answers ?? []).length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const name of ["cr-then-lf-late", "a-longer-wait-behind-a-shorter"]) console.log(ascii(rows.find((row) => row.name === name)));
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

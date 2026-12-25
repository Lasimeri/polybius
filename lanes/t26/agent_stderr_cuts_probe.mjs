// Rows of the original for zcode-agent/agentStderrCollector.ts: bytes that are no UTF-8, cut
// between two chunks at every place.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/agent_stderr_cuts_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/agent_stderr_cuts_probe.mjs record
//
// Each row holds the chunks in hex and the lines that the collector reported. Nothing is started.
import { existsSync, writeFileSync } from "node:fs";
import { Readable } from "node:stream";
import { setImmediate } from "node:timers/promises";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./agent_stderr_cuts_probe.out", import.meta.url));
const taken = existsSync(out);
const { AgentStderrCollector } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/zcode-agent/agentStderrCollector.ts");
const rows = [{ kind: "meta", node: process.version }];

const take = async (chunks) => {
  const input = new Readable({ read() {} });
  const lines = [];
  new AgentStderrCollector(input, (line) => lines.push(line));
  for (const chunk of chunks) {
    input.push(Buffer.from(chunk, "hex"));
    for (let turn = 0; turn < 3; turn += 1) await setImmediate();
  }
  input.push(null);
  for (let turn = 0; turn < 4; turn += 1) await setImmediate();
  rows.push({ kind: "cut", chunks, lines });
};
const sequences = [
  "e282ac0a", "f0908d880a", "eda0800a", "edb0800a", "eda080edb0800a", "c0800a", "e080800a", "f08080800a",
  "f59080800a", "f48fbfbf0a", "f49080800a", "ff0a", "c3c3a40a", "e2e282ac0a", "e282e282ac0a", "f0f0908d880a",
  "f0908df0908d880a", "80808080800a", "c3410a", "e28241e2820a", "f090410a", "c30d0a", "e2820d0a", "f8888080800a",
  "e282", "f0908d", "61c3", "eda0", "f490", "e080",
];
for (const sequence of sequences) {
  const bytes = sequence.match(/../g);
  await take([sequence]);
  for (let at = 1; at < bytes.length; at += 1) await take([bytes.slice(0, at).join(""), bytes.slice(at).join("")]);
  if (bytes.length > 2) await take(bytes);
}

const ascii = (row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  console.log(lines.slice(1, 4).join("\n"));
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

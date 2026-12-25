// Lane t18, step 4: what becomes of a process that the model's code started, once its call has ended, under the
// ORIGINAL's host and node: one started plain and one started detached, after an end by the call's limit and
// after an end by a value. The code writes the numbers into a file under SCRATCH; this script looks whether
// each still lives after the answer (and after the client ended the host by SIGKILL), then ends them itself.
// The original pins node 24.14.0; that version is NOT measured. No path and no process number in a row.
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_started_probe.mjs one|record
import { readFileSync, writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_started_probe");
const { call, masked, hostVersion, scratch } = await originalHost("node_repl_started");
const SECONDS = 47;

/** The state letter of a process that is ours by its command line, none when it is gone. */
function stateOf(pid) {
  try {
    if (!readFileSync(`/proc/${pid}/cmdline`, "utf8").includes(`\0${SECONDS}\0`)) return null;
    return readFileSync(`/proc/${pid}/stat`, "utf8").split(") ")[1][0];
  } catch {
    return null;
  }
}
const starts = (file) =>
  `const { spawn } = require("node:child_process"); const start = (detached) => spawn("/usr/bin/sleep", ["${SECONDS}"], { detached, stdio: "ignore" }).pid; require("node:fs").writeFileSync("${file}", JSON.stringify({ plain: start(false), detached: start(true) }));`;
const ends = {
  by_the_limit: { code: `${starts("by_the_limit.json")} await new Promise((done) => setTimeout(done, 60000))`, timeoutMs: 1_500 },
  by_a_value: { code: `${starts("by_a_value.json")} "end"`, timeoutMs: 5_000 },
};
const rows = [];
const started = [];
for (const [end, { code, timeoutMs }] of Object.entries(ends)) {
  if (process.argv[2] !== "record" && end !== "by_the_limit") continue;
  writeFileSync(`${scratch}/${end}.json`, "{}");
  const { answer } = await call(code, { timeoutMs });
  await new Promise((done) => setTimeout(done, 500));
  const pids = JSON.parse(readFileSync(`${scratch}/${end}.json`, "utf8"));
  for (const way of ["plain", "detached"]) {
    const state = stateOf(pids[way]);
    if (state) started.push(pids[way]);
    const facts = { runtime: "node", runtime_version: process.versions.node, host_version: hostVersion, not_measured: "node 24.14.0" };
    rows.push(masked(asLine({ kind: "started", end, way, code, timeout_ms: timeoutMs, was_started: Number.isInteger(pids[way]), lives_after_the_call: state !== null && state !== "Z", answer, ...facts })));
  }
}
for (const pid of started) process.kill(pid, "SIGKILL");
await new Promise((done) => setTimeout(done, 200));
const left = started.filter((pid) => stateOf(pid) !== null).length;
if (process.argv[2] === "record") {
  writeFileSync(`${here}/node_repl_started_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { end, way, was_started, lives_after_the_call, answer } = JSON.parse(row);
    console.log(asLine([end, way, was_started, lives_after_the_call, answer.result?.content ?? answer]).slice(0, 300));
  }
}
console.log(`${started.length} processes ended here, ${left} left`);
process.exit(0);

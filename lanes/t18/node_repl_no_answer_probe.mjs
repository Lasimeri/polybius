// Lane t18, step 4: what the ORIGINAL's host answers, under node, when a meta or a structured result holds a
// value that the worker's message carries and the client's JSON cannot (a BigInt, a cycle), and the call's
// own limit then comes: `timeout_ms` 1500, and the client waits 5000 ms; each case three times, each in a
// host of its own. `plain` is the control. (With a limit of 500 one case met the limit before its code ran.)
// The original pins node 24.14.0; that version is NOT measured. No path in a row (SCRATCH, ORIGINAL, PROJECT).
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_no_answer_probe.mjs one|record
import { writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_no_answer_probe");
const { call, masked, hostVersion } = await originalHost("node_repl_no_answer");
const [LIMIT, PATIENCE, TIMES] = [1_500, 5_000, 3];
const CYCLE ="const o = {}; o.o = o; ";
const RESULT = '{ content: [{ type: "text", text: "a" }], structuredContent: ';
const codes = {
  plain: "nodeRepl.setResponseMeta({ v: 5 }); undefined",
  bigint_in_a_meta: "nodeRepl.setResponseMeta({ v: 5n }); undefined",
  cycle_in_a_meta: `${CYCLE}nodeRepl.setResponseMeta({ v: o }); undefined`,
  bigint_in_a_result: `nodeRepl.emitStructuredResult(${RESULT}{ v: 5n } }); undefined`,
  cycle_in_a_result: `${CYCLE}nodeRepl.emitStructuredResult(${RESULT}{ v: o } }); undefined`,
};
const rows = [];
for (const [name, code] of Object.entries(codes)) {
  const seen = [];
  for (let time = 0; time < TIMES; time += 1) {
    seen.push(await call(code, { timeoutMs: LIMIT, patience: PATIENCE }));
  }
  const answers = seen.map((one) => one.answer);
  const stderr = seen.map((one) => one.stderr ?? "").join("");
  rows.push(
    masked(
      asLine({
        name,
        code,
        timeout_ms: LIMIT,
        answers,
        stderr,
        runtime: "node",
        runtime_version: process.versions.node,
        host_version: hostVersion,
        not_measured: "node 24.14.0",
      }),
    ),
  );
}
if (process.argv[2] === "record") {
  writeFileSync(`${here}/node_repl_no_answer_probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { name, answers, stderr } = JSON.parse(row);
    console.log(`${name}: ${answers.map((one) => JSON.stringify(one).slice(0, 110)).join(" | ")} stderr ${JSON.stringify(stderr.slice(0, 200))}`);
  }
}
process.exit(0);

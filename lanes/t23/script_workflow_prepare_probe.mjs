// Lane t23 run 61: the ORIGINAL's bootstrap/src/app/script-workflow-prepare.ts (its compiled copy), whole, with doubles
// in the place of the store, of the document's reader, of the home and of the random source.
// One JSON object per line:
//   {case, input: {args, document, parentSessionId, resumeFromRunId, runId, workingDirectory}, store, log, answer}
//   A member of `input` that is undefined is not there; `args: null` is null.
//   store:  {definitionId: what the written definition is called, existing: the run that is found, fails: a method}
//   log:    [method, its argument] for each call of the store, in order; "randomUUID" where the source was asked
//   answer: {run} (the record that the store gave) | {throws: {name, message}}
// The home is /user, the directory of the process /work/project; the scopes' folders are the original's names.
// Run: HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_prepare_probe.mjs CASE ...   (a small run)
//      HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/script_workflow_prepare_probe.mjs            (the record)
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import os from "node:os";
import { fileURLToPath } from "node:url";

const only = process.argv.slice(2);
const OUT = fileURLToPath(new URL("./script_workflow_prepare_probe.out", import.meta.url));
if (!process.env.HOME?.endsWith("/lanes/t23/scratch/home")) throw new Error("HOME is not the scratch home");
if (!only.length && fs.existsSync(OUT)) throw new Error("the record exists");

let log;
os.homedir = () => "/user";
syncBuiltinESMExports();
Object.defineProperty(globalThis.crypto, "randomUUID", { value: () => { log.push(["randomUUID"]); return "00000000-0000-4000-8000-000000000001"; } });
await import("./node_ts_hooks.mjs");
const DIST = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/dist";
const { prepareScriptWorkflowRun } = await import(`${DIST}/app/script-workflow-prepare.js`);
process.cwd = () => "/work/project";

const document = (path = "/work/other/a.js") => ({
  body: "return 1;", content: "a script", hash: "0123abcd", path,
  meta: { description: "Reads a change", name: "review", phases: [{ title: "a" }], whenToUse: "often" },
});
const run = (id) => ({
  budgetSpent: 0, createdAt: 1, cwd: "/w", id, kind: "script", name: "n", scriptHash: "h", status: "pending", updatedAt: 2,
});
const CASES = [
  ["no arguments", {}],
  ["arguments null", { args: null }],
  ["arguments with names out of order", { args: { b: [1, "x"], a: { d: 1.5, c: false } } }],
  ["arguments of a text", { args: "a text" }],
  ["arguments of an empty text", { args: "" }],
  ["arguments false", { args: false }],
  ["a run id", { runId: "wf_given" }],
  ["an empty run id", { runId: "" }],
  ["a run to resume", { resumeFromRunId: "wf_old", runId: "wf_given", args: 1 }, { existing: run("wf_old") }],
  ["a run to resume that is not there", { resumeFromRunId: "wf_old" }],
  ["an empty id to resume", { resumeFromRunId: "" }],
  ["a script of the project", { document: document("/work/project/.zcode/workflows/a.js") }],
  ["a script of the user", { document: document("/user/.zcodium/workflows/a.js") }],
  ["a script beside the project's folder", { document: document("/work/project/.zcode/a.js") }],
  ["the store names the definition", {}, { definitionId: "script_stored" }],
  ["the definition is not written", {}, { fails: "upsertScriptWorkflowDefinition" }],
  ["the definition is not written, a run to resume", { resumeFromRunId: "wf_old" }, { fails: "upsertScriptWorkflowDefinition" }],
  ["the run is not read", { resumeFromRunId: "wf_old" }, { fails: "getScriptWorkflowRun" }],
  ["the run is not written", {}, { fails: "createScriptWorkflowRun" }],
];
const ROWS = [];
for (const [name, more, store = {}] of CASES) {
  if (only.length && !only.includes(name)) continue;
  const input = { document: document(), parentSessionId: "sess_a", workingDirectory: "/work/project", ...more };
  log = [];
  const method = (called, answer) => async (argument) => {
    log.push([called, JSON.parse(JSON.stringify(argument))]);
    if (store.fails === called) throw new Error("disk");
    return answer(argument);
  };
  const double = {
    upsertScriptWorkflowDefinition: method("upsertScriptWorkflowDefinition", ({ id }) => ({ id: store.definitionId ?? id })),
    getScriptWorkflowRun: method("getScriptWorkflowRun", () => store.existing),
    createScriptWorkflowRun: method("createScriptWorkflowRun", ({ id }) => run(id)),
  };
  let answer;
  try {
    answer = { run: await prepareScriptWorkflowRun({ ...input, store: double }) };
  } catch (error) {
    answer = { throws: { name: error.name, message: error.message } };
  }
  if (log[0]?.[0] !== "upsertScriptWorkflowDefinition") throw new Error("the double was not asked");
  ROWS.push({ case: name, input, store, log, answer });
}
const text = ROWS.map((row) => `${JSON.stringify(row)}\n`).join("");
if (/1TB|home|[^\x00-\x7e]/i.test(text)) throw new Error("a fact of this machine, or no ASCII");
if (only.length) {
  for (const { log: told, answer } of ROWS) console.log(JSON.stringify({ told, answer }).slice(0, 1200));
} else {
  fs.writeFileSync(OUT, text);
  console.log(`${ROWS.length} rows, ${ROWS.reduce((sum, row) => sum + row.log.length, 0)} calls`);
}

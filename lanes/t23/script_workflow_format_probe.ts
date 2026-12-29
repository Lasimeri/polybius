// Lane t23 run 59: the ORIGINAL's bootstrap/src/app/script-workflow-format.ts, whole.
// One JSON object per line, {kind, case, ...the arguments, answer}:
//   empty       emptyScriptWorkflowStats()
//   merge       mergeScriptWorkflowStats(left, right)
//   validation  formatScriptWorkflowValidation({meta, scriptHash, scriptPath})
//   run         formatScriptWorkflowRun({run, activities})
//   list        formatScriptWorkflowList(runs)
// Every record is invented; characters above U+007E are written as escapes. No text of an engine is in
// a row: a failure is a JSON value (a live Error object is no value of a stored record and is not here).
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/script_workflow_format_probe.ts scout
//      HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/script_workflow_format_probe.ts record
import fs from "node:fs";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const original = await import(`${SRC}/app/script-workflow-format.ts`);

const stats = (from: number) => ({
  agentCalls: from, cachedAgentCalls: from + 1, failedAgentCalls: from + 2, toolCalls: from + 3,
  tokens: {
    cacheRead: from + 4, cacheWrite: from + 5, input: from + 6, output: from + 7,
    reasoning: from + 8, total: from + 9,
  },
});
const run = (more: object = {}) => ({
  budgetSpent: 0, createdAt: 1, cwd: "/work", id: "run-1", kind: "script", name: "review",
  scriptHash: "0123456789abcdef", status: "completed", updatedAt: 2, ...more,
});
const activity = (more: object = {}) => ({
  attempt: 1, callIndex: 0, callPath: "0", createdAt: 1, id: "act-1", inputHash: "hash", runId: "run-1",
  status: "completed", type: "agent", updatedAt: 2, ...more,
});
const meta = (phases: string[]) => ({
  description: "Reads a change", name: "review", phases: phases.map((title) => ({ title })),
});

const rows: object[] = [{ kind: "empty", case: "empty", answer: original.emptyScriptWorkflowStats() }];
const merge = (name: string, left: object, right: object) =>
  rows.push({ kind: "merge", case: name, left, right, answer: original.mergeScriptWorkflowStats(left, right) });
merge("two empty", original.emptyScriptWorkflowStats(), original.emptyScriptWorkflowStats());
merge("every counter its own", stats(1), stats(100));

const validation = (name: string, input: object) =>
  rows.push({ kind: "validation", case: name, ...input, answer: original.formatScriptWorkflowValidation(input) });
validation("no phase", { meta: meta([]), scriptHash: "0123456789abcdef", scriptPath: "/work/a.js" });
validation("one phase", { meta: meta(["Read"]), scriptHash: "0123456789ab", scriptPath: "a.js" });
validation("three phases, a short hash", { meta: meta(["Read", "Judge", "Write"]), scriptHash: "0123", scriptPath: "" });

const format = (name: string, theRun: object, activities: object[] = []) =>
  rows.push({
    kind: "run", case: name, run: theRun, activities,
    answer: original.formatScriptWorkflowRun({ run: theRun, activities }),
  });
format("plain", run());
format("a path and counters", run({ scriptPath: "/work/a.js", stats: stats(1) }));
format("an empty path", run({ scriptPath: "" }));
for (const status of ["pending", "running", "paused", "completed", "failed", "cancelled"]) {
  format(`run ${status}`, run({ status }));
}
for (const status of ["queued", "running", "completed", "failed", "skipped", "cancelled", "cached", "lost"]) {
  format(`activity ${status}`, run(), [activity({ status })]);
}
const FAILURES: unknown[] = [
  null, "", false, 0, "it broke", true, 7, 1.5, {}, [], { message: "it broke", code: 3, inner: [1, null] }, ["a", "b"],
  { "10": "b", z: 1, "2": "a" }, "two\nlines",
];
for (const failure of FAILURES) format(`failure ${JSON.stringify(failure)}`, run({ status: "failed", failure }));
format("the type alone", run(), [activity({ type: "log" })]);
format("the phase", run(), [activity({ phase: "Read" })]);
format("the label before the phase", run(), [activity({ label: "first", phase: "Read" })]);
format("an empty label", run(), [activity({ label: "", phase: "Read" })]);
format("an empty phase", run(), [activity({ phase: "" })]);
format("a child session", run(), [activity({ childSessionId: "sess_child" })]);
format("all of it", run({ stats: stats(5), failure: "it broke", status: "failed" }), [
  activity({ label: "first", childSessionId: "sess_a" }), activity({ type: "workflow", status: "failed" }),
]);

const list = (name: string, runs: object[]) =>
  rows.push({ kind: "list", case: name, runs, answer: original.formatScriptWorkflowList(runs) });
list("none", []);
list("one without counters", [run()]);
list("two", [run({ stats: stats(1) }), run({ id: "run-2", name: "other", status: "running" })]);

const ascii = (text: string) =>
  text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (process.argv.includes("scout")) {
  const kinds = ["empty", "merge", "validation", "run", "list"];
  const count = (kind: string) => `${kind} ${rows.filter((row) => (row as { kind: string }).kind === kind).length}`;
  console.log(kinds.map(count).join(", "));
  const last = rows.filter((row) => (row as { case: string }).case === "all of it");
  console.log(ascii(JSON.stringify((last[0] as { answer: string }).answer)));
} else if (process.argv.includes("record")) {
  const text = rows.map((row) => ascii(JSON.stringify(row))).join("\n");
  fs.writeFileSync(`${process.cwd()}/lanes/t23/script_workflow_format_probe.out`, `${text}\n`);
  console.log(`rows ${rows.length}`);
}

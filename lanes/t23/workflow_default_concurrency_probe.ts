// Lane t23 run 59: the ORIGINAL's bootstrap/src/app/workflow-default-concurrency.ts, whole.
// One JSON object per line:
//   {kind: "constant", name, value}
//   {kind: "default", parallelism, answer}             resolveWorkflowDefaultConcurrency, the count handed in
//   {kind: "run", requested, default, answer}          normalizeRunConcurrency; requested is a number, null
//                                                      (undefined) or the text NaN, Infinity, -Infinity
// The count of processors is always handed in: no fact of this machine is in a row, no text of an engine.
// Run: HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/workflow_default_concurrency_probe.ts scout
//      HOME=$PWD/lanes/t23/scratch/home ./x js lanes/t23/workflow_default_concurrency_probe.ts record
import fs from "node:fs";
const SRC = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/bootstrap/src";
const original = await import(`${SRC}/app/workflow-default-concurrency.ts`);
const PARALLELISM = [0, 1, 2, 5, 6, 7, 12, 17, 18, 19, 256];
const REQUESTED: (number | undefined)[] = [
  undefined, NaN, Infinity, -Infinity, 0, -1, -0.5, 0.5, 1, 1.999, 2, 3.7, 6, 40, 9007199254740991,
];
const written = (value: number | undefined) =>
  value === undefined ? null : Number.isFinite(value) ? value : String(value);
const run = (requested: number | undefined, fallback: number) => ({
  kind: "run", requested: written(requested), default: fallback,
  answer: original.normalizeRunConcurrency(requested, fallback),
});
const parallel = (parallelism: number) => ({
  kind: "default", parallelism,
  answer: original.resolveWorkflowDefaultConcurrency(() => parallelism),
});
if (process.argv.includes("scout")) {
  console.log(`12 processors: ${parallel(12).answer}; 3.7 asked: ${run(3.7, 6).answer}; NaN: ${run(NaN, 6).answer}`);
} else if (process.argv.includes("record")) {
  const constants = ["WORKFLOW_DEFAULT_CONCURRENCY_MAX", "WORKFLOW_CONCURRENCY_AUTO_GROWTH_FACTOR"];
  const rows = [
    ...constants.map((name) => ({ kind: "constant", name, value: original[name] })),
    ...PARALLELISM.map(parallel),
    ...REQUESTED.map((requested) => run(requested, 6)),
  ].map((row) => JSON.stringify(row));
  fs.writeFileSync(`${process.cwd()}/lanes/t23/workflow_default_concurrency_probe.out`, `${rows.join("\n")}\n`);
  console.log(`rows ${rows.length}`);
}

// Rows of the original for storage/domain/cleanPlan.ts, the third record: an old transcript beside
// a neighbour whose own path is not plain. The others are clean_plan_probe.out and
// clean_plan_two_probe.out.
// node 26.15.0; 24.14.0, which the original pins, is not measured. The zone is Europe/Berlin.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/clean_plan_three_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/clean_plan_three_probe.mjs record
//
// The function is pure: every path is invented and none is opened. A time that is no date (NaN) is
// null in the record.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.env.TZ = "Europe/Berlin";
await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/storage/domain/cleanPlan.ts`);

const NOW = Date.UTC(2026, 5, 15, 12);
const OLD = NOW - 30 * 24 * 3_600_000;
const CONTEXT = { rootId: "home", hasCustomDataBaseDir: false };
const TRANSCRIPT = "cli/agents/sess_a/x/transcript.jsonl";

const CASES = [
  ["empty-segment", "cli/agents//sess_a/x/output.txt", NOW],
  ["through-another-session", "cli/agents/sess_b/../sess_a/x/output.txt", NOW],
  ["out-and-back", "cli/../cli/agents/sess_a/x/output.txt", NOW],
  ["above-the-root", "../cli/agents/sess_a/x/output.txt", NOW],
  ["above-the-root-from-a-slash", "/../cli/agents/sess_a/x/output.txt", NOW],
  ["no-date", "./cli/agents/sess_a/x/output.txt", Number.NaN],
  ["old", "./cli/agents/sess_a/x/output.txt", OLD],
  ["another-session", "./cli/agents/sess_b/x/output.txt", NOW],
];

const rowOf = ([name, neighbour, mtimeMs]) => {
  const candidates = [
    { relativePath: TRANSCRIPT, bytes: 10, mtimeMs: OLD },
    { relativePath: neighbour, bytes: 10, mtimeMs },
  ];
  const categoryId = "subagentTranscripts";
  const answer = original.planStorageClean({ categoryId, candidates, context: CONTEXT, now: NOW });
  return { kind: "plan", name: `three-${name}`, categoryId, candidates, context: CONTEXT, now: NOW, answer };
};

const mode = process.argv[2];
if (mode === "small") {
  const row = rowOf(CASES[0]);
  console.log(row.name, row.candidates.length, row.answer.targets.length, row.answer.skippedCount);
} else if (mode === "record") {
  const rows = [{ kind: "meta", node: process.version, zone: "Europe/Berlin" }, ...CASES.map(rowOf)];
  const out = fileURLToPath(new URL("./clean_plan_three_probe.out", import.meta.url));
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (existsSync(out) || /[^\n -~]/.test(text)) {
    console.log("REFUSED: the record stands, or a character outside ASCII");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length);
}

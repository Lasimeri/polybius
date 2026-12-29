// Rows of the original for storage/domain/cleanPlan.ts, the second record: paths that are not plain,
// protected paths, and paths with a backslash. The first record is clean_plan_probe.out.
// node 26.15.0; 24.14.0, which the original pins, is not measured. The zone is Europe/Berlin.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/clean_plan_two_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/clean_plan_two_probe.mjs record
//
// The function is pure: every path is invented and none is opened. `about` says what a row is for.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.env.TZ = "Europe/Berlin";
await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/storage/domain/cleanPlan.ts`);

const NOW = Date.UTC(2026, 5, 15, 12);
const OLD = NOW - 30 * 24 * 3_600_000;
const CONTEXT = { rootId: "home", hasCustomDataBaseDir: false };
const LOGS = "logs";
const AGENTS = "subagentTranscripts";

const SMALL = [
  ["leaves-the-category", LOGS, ["v2/logs/../sessions/a.json"]],
  ["protected", LOGS, ["v2/crash/live/a"]],
  ["backslash", LOGS, ["v2\\logs\\a.log"]],
];
const REST = [
  ["leaves-the-category", LOGS, ["v2/logs/../config.json"]],
  ["leaves-the-category", LOGS, ["v2/logs/x/../../db.sqlite"]],
  ["leaves-the-category", "backups", ["backup/../v2/sessions/a.json"]],
  ["leaves-the-category", "exports", ["feedback/../cli/db/db.sqlite"]],
  ["leaves-the-category", AGENTS, ["cli/agents/sess_a/../transcript.jsonl"]],
  ["leaves-the-category", AGENTS, ["cli/agents/../db/transcript.jsonl"]],
  ["leaves-the-root", LOGS, ["v2/logs/../../../x.log"]],
  ["leaves-the-root", LOGS, ["../v2/logs/a.log"]],
  ["leaves-the-root", LOGS, [".."]],
  ["leaves-the-root", "backups", ["backup/../../a"]],
  ["absolute", LOGS, ["/srv/data/v2/logs/a.log"]],
  ["absolute", LOGS, ["//v2/logs/a.log"]],
  ["absolute", "backups", ["/backup/a"]],
  ["absolute", "exports", ["/feedback/a"]],
  ["absolute", AGENTS, ["/cli/agents/sess_a/x/transcript.jsonl"]],
  ["empty-segment", LOGS, ["v2/logs//a.log"]],
  ["empty-segment", LOGS, ["v2/logs/a.log/"]],
  ["empty-segment", AGENTS, ["cli/agents/sess_a//transcript.jsonl"]],
  ["dot-segment", LOGS, ["v2/logs/./a.log"]],
  ["dot-segment", LOGS, ["./v2/logs/a.log"]],
  ["dot-segment", LOGS, ["v2/logs/."]],
  ["dot-segment", AGENTS, ["cli/agents/sess_a/./transcript.jsonl"]],
  ["empty", LOGS, [""]],
  ["empty", LOGS, ["/"]],
  ["empty", LOGS, ["."]],
  ["protected", LOGS, ["v2/crash/live"]],
  ["protected", LOGS, ["v2/logs/credentials.json"]],
  ["protected", LOGS, ["v2/logs/setting.json"]],
  ["protected", LOGS, ["v2/logs/x/.tokens"]],
  ["protected-hidden", LOGS, ["v2/logs/x/../credentials.json"]],
  ["protected-hidden", LOGS, ["v2/logs/credentials.json/."]],
  ["protected-hidden", LOGS, ["v2/logs/credentials.json/"]],
  ["protected-hidden", LOGS, ["v2/crash/../crash/live/a"]],
  ["protected-hidden", LOGS, ["v2/crash/x/../live/a"]],
  ["protected-hidden", LOGS, ["v2/crash/./live/a"]],
  ["protected-hidden", LOGS, ["v2/crash//live/a"]],
  ["plain", LOGS, ["v2/logs"]],
  ["plain", LOGS, ["v2/logs/..."]],
  ["plain", LOGS, ["v2/logs/..a.log"]],
  ["plain", LOGS, ["v2/logs/a..log"]],
  ["plain", LOGS, ["v2/crash/lively"]],
  ["backslash", LOGS, ["\\v2\\logs\\a.log"]],
  ["backslash", LOGS, ["v2\\logs\\..\\sessions\\a.json"]],
  ["backslash", LOGS, ["v2/logs/..\\sessions\\a.json"]],
  ["backslash", LOGS, ["v2/logs/a\\b.log"]],
  ["backslash", LOGS, ["v2/logs/a\\credentials.json"]],
  ["backslash", AGENTS, ["cli\\agents\\sess_a\\x\\transcript.jsonl", ["cli/agents/sess_a/x/output.txt", NOW]]],
  ["neighbour", AGENTS, ["cli/agents/sess_a/x/transcript.jsonl", ["cli/agents/./sess_a/x/output.txt", NOW]]],
  ["neighbour", AGENTS, ["cli/agents/sess_a/x/transcript.jsonl", ["/cli/agents/sess_a/x/output.txt", NOW]]],
  ["neighbour", AGENTS, ["cli/agents/sess_a/x/transcript.jsonl", ["cli\\agents\\sess_a\\x\\output.txt", NOW]]],
  ["neighbour", AGENTS, ["cli/agents/sess_a/x/transcript.jsonl", ["cli/agents/sess_a/../sess_b/output.txt", NOW]]],
  ["neighbour", AGENTS, ["cli/agents/sess_a/x/transcript.jsonl", ["cli/agents/sess_a/./x/output.txt", NOW]]],
];

const rowOf = ([about, categoryId, files], index) => {
  const candidates = files.map((file) => {
    const [relativePath, mtimeMs] = typeof file === "string" ? [file, OLD] : file;
    return { relativePath, bytes: 10, mtimeMs };
  });
  const answer = original.planStorageClean({ categoryId, candidates, context: CONTEXT, now: NOW });
  return { kind: "plan", name: `two-${about}-${index}`, about, categoryId, candidates, context: CONTEXT, now: NOW, answer };
};

const mode = process.argv[2];
if (mode === "small") {
  for (const row of SMALL.map(rowOf)) {
    console.log(row.name, row.candidates[0].relativePath, row.answer.targets.length, row.answer.skippedCount);
  }
} else if (mode === "record") {
  const rows = [{ kind: "meta", node: process.version, zone: "Europe/Berlin" }, ...[...SMALL, ...REST].map(rowOf)];
  const out = fileURLToPath(new URL("./clean_plan_two_probe.out", import.meta.url));
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (existsSync(out) || /[^\n -~]/.test(text)) {
    console.log("REFUSED: the record stands, or a character outside ASCII");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length);
}

// Rows of the original for storage/domain/cleanPlan.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured. The zone is Europe/Berlin.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/clean_plan_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/clean_plan_probe.mjs record
//
// The function is pure: every path is invented and none is opened. A time that is no date (NaN) is
// null in the record.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.env.TZ = "Europe/Berlin";
await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/storage/domain/cleanPlan.ts`);
const { STORAGE_CATEGORY_IDS } = await import(`${SERVICES}/../../shared/src/storage.ts`);

const rows = [{ kind: "meta", node: process.version, zone: "Europe/Berlin", window: original.SUBAGENT_ACTIVE_WINDOW_MS }];
const HOME = { rootId: "home", hasCustomDataBaseDir: false };
const plan = (name, categoryId, files, now, context = HOME) => {
  const candidates = files.map(([relativePath, mtimeMs, bytes = 10]) => ({ relativePath, bytes, mtimeMs }));
  const answer = original.planStorageClean({ categoryId, candidates, context, now });
  rows.push({ kind: "plan", name, categoryId, candidates, context, now, answer });
};

const NOW = Date.UTC(2026, 5, 15, 12);
const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const OLD = NOW - 30 * DAY;
const MIXED = [
  "v2/sessions/a.json", "cli/agents/sess_a/agent_a/transcript.jsonl", "cli/agents/sess_a/agent_a/output.txt",
  "cli/artifacts/a", "cache/a", "tmp/a", "cli/debug/a", "cli/rollout/a.jsonl", "v2/dev/a", "v2/logs/a.log",
  "cli/log/a.log", "computer-use/run/a.log", "v2/a.bak", "backup/a", "cli/config.json.bak1", "export-log/a.zip",
  "cli/plugins/cache/a", "cli/plugins/a", "v2/a.json", "cli/config.json", "AGENTS.md", "cli/db/db.sqlite",
  "v2/a.sqlite-wal", "unknown/a", "a", "", "/v2/logs/b.log", "v2//logs/c.log", "v2/logs/../logs/d.log",
].map((path) => [path, OLD]);

const small = () => {
  plan("mixed-logs", "logs", MIXED, NOW);
  plan("window", "subagentTranscripts", [["cli/agents/sess_a/x/transcript.jsonl", NOW - DAY]], NOW);
};
const rest = () => {
  for (const id of STORAGE_CATEGORY_IDS) {
    plan(`mixed-${id}`, id, MIXED, NOW);
    plan(`mixed-${id}-data-base-dir`, id, MIXED, NOW, { rootId: "dataBaseDir", hasCustomDataBaseDir: true });
    plan(`mixed-${id}-home-beside-a-data-base-dir`, id, MIXED, NOW, { rootId: "home", hasCustomDataBaseDir: true });
    plan(`none-${id}`, id, [], NOW);
  }
  const log = (name, mtime, now) => plan(`log-${name}`, "logs", [["v2/logs/a.log", mtime]], now);
  const midnight = Date.UTC(2026, 5, 14, 22);
  log("first-moment-of-today", midnight, NOW);
  log("last-moment-of-yesterday", midnight - 1, NOW);
  log("half-a-moment-before-today", midnight - 0.5, NOW);
  log("tomorrow", NOW + DAY, NOW);
  log("same-day-of-another-month", Date.UTC(2026, 4, 15, 12), NOW);
  log("same-day-of-another-year", Date.UTC(2025, 5, 15, 12), NOW);
  log("same-day-here-but-not-in-utc", Date.UTC(2026, 5, 14, 23), NOW);
  log("same-day-in-utc-but-not-here", Date.UTC(2026, 5, 15, 22, 30), NOW);
  log("no-date", Number.NaN, NOW);
  log("now-is-no-date", NOW, Number.NaN);
  log("before-1970", -1, NOW);
  log("minus-half-against-zero", -0.5, 0);
  log("beyond-every-date", 8.64e15 + 1, NOW);
  log("both-beyond-every-date", 8.64e15 + 1, 8.64e15 + 1);
  const autumn = Date.UTC(2026, 9, 25, 22, 30);
  log("day-of-25-hours-first", Date.UTC(2026, 9, 24, 22), autumn);
  log("day-of-25-hours-before", Date.UTC(2026, 9, 24, 22) - 1, autumn);
  const spring = Date.UTC(2026, 2, 29, 21, 30);
  log("day-of-23-hours-first", Date.UTC(2026, 2, 28, 23), spring);
  log("day-of-23-hours-before", Date.UTC(2026, 2, 28, 23) - 1, spring);
  const agents = (name, files, now = NOW) => plan(`agents-${name}`, "subagentTranscripts", files.map(([path, ...more]) => [`cli/agents/${path}`, ...more]), now);
  agents("one-moment-over-the-window", [["sess_a/x/transcript.jsonl", NOW - DAY - 1]]);
  agents("half-a-moment-over-the-window", [["sess_a/x/transcript.jsonl", NOW - DAY - 0.5]]);
  agents("another-file-is-fresh", [["sess_a/x/transcript.jsonl", OLD], ["sess_a/x/output.txt", NOW]]);
  agents("another-agent-of-the-session-is-fresh", [["sess_a/x/transcript.jsonl", OLD], ["sess_a/y/transcript.jsonl", NOW]]);
  agents("another-session-is-fresh", [["sess_a/x/transcript.jsonl", OLD], ["sess_b/x/transcript.jsonl", NOW]]);
  agents("a-file-beside-the-agents-is-fresh", [["sess_a/x/transcript.jsonl", OLD], ["sess_a/metadata.json", NOW]]);
  agents("a-fresh-file-behind-an-old-one", [["sess_a/x/meta.json", NOW], ["sess_a/x/transcript.jsonl", OLD], ["sess_a/x/more.json", OLD]]);
  agents("in-the-future", [["sess_a/x/transcript.jsonl", NOW + DAY]]);
  agents("no-date", [["sess_a/x/transcript.jsonl", Number.NaN]]);
  agents("no-date-beside-it", [["sess_a/x/transcript.jsonl", OLD], ["sess_a/x/a.json", Number.NaN], ["sess_a/x/b.json", OLD]]);
  agents("before-1970-early-now", [["sess_a/x/transcript.jsonl", -5 * DAY]], DAY);
  agents("before-1970-late-now", [["sess_a/x/transcript.jsonl", -5 * DAY]], DAY + 1);
  agents("the-same-path-twice", [["sess_a/x/transcript.jsonl", OLD], ["sess_a/x/transcript.jsonl", OLD, 20]]);
};

const mode = process.argv[2];
small();
if (mode === "small") {
  for (const row of rows.slice(1)) console.log(row.name, row.candidates.length, JSON.stringify(row.answer).slice(0, 300));
} else if (mode === "record") {
  rest();
  const out = fileURLToPath(new URL("./clean_plan_probe.out", import.meta.url));
  const text = rows.map((row) => `${JSON.stringify(row)}\n`).join("");
  if (existsSync(out) || /[^\n -~]/.test(text)) {
    console.log("REFUSED: the record stands, or a character outside ASCII");
    process.exit(1);
  }
  writeFileSync(out, text);
  console.log("rows", rows.length);
}

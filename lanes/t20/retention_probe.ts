// What the original's cleanupLogRetention answers for fixed log directories.
// Writes lanes/t20/retention_probe.out. The zone is a fixture, not this machine's.
// Run: TZ=Europe/Berlin HOME=$PWD/lanes/t20/scratch/home ./x js lanes/t20/retention_probe.ts
// Replayed by crates/zc-adapters/src/logging/retention.rs (zone Europe/Berlin passed as `tz`).
// deletedFiles is printed sorted (readdir order is the file system's); a logged context is
// printed in the key order of the Rust LogContext (its ten typed keys first, then the rest).
import { mkdirSync, writeFileSync, existsSync, renameSync } from "node:fs";
import { join } from "node:path";
import { cleanupLogRetention } from "/path/to/polybius-dev/Source_Examples/ZCodium/apps/zcode-cli/packages/adapters/src/logging/retention.ts";

if (Intl.DateTimeFormat().resolvedOptions().timeZone !== "Europe/Berlin") throw new Error("run it under TZ=Europe/Berlin");
const rows: string[] = [];
const record = join(process.cwd(), "lanes/t20/retention_probe.out");
const base = join(process.cwd(), "lanes/t20/scratch");
const root = join(base, "retention");
if (existsSync(root)) renameSync(root, join(base, `retention-old-${Date.now()}`));
mkdirSync(root, { recursive: true });

const RESERVED = ["traceId", "sessionId", "turnId", "spanId", "parentSpanId", "toolCallId", "event", "module", "durationMs", "status"];
function contextJson(context: Record<string, unknown> | undefined): string {
  if (context === undefined) return "undefined";
  const ordered: Record<string, unknown> = {};
  for (const key of RESERVED) if (key in context) ordered[key] = context[key];
  for (const [key, value] of Object.entries(context)) if (!RESERVED.includes(key)) ordered[key] = value;
  return JSON.stringify(ordered);
}
function recorder() {
  const lines: string[] = [];
  const push = (level: string) => (message: string, context?: Record<string, unknown>) =>
    lines.push(`${level} ${message} ${contextJson(context)}`);
  return {
    lines,
    logger: { debug: push("DEBUG"), info: push("INFO"), warn: push("WARN"), error: push("ERROR"), child: () => undefined } as never,
  };
}

const NAMES = [
  "zcode-2026-03-01.jsonl",
  "zcode-2026-03-02.jsonl",
  "zcode-2026-03-08.jsonl",
  "zcode-2026-03-09.jsonl",
  "zcode-2026-03-10.jsonl",
  "zcode-2026-02-30.jsonl",
  "zcode-0050-01-01.jsonl",
  "zcode-2026-3-01.jsonl",
  "zcode-2025-12-31.jsonl",
  "other.jsonl",
  "zcode-2026-03-01.jsonl.bak",
  "zcode-2024-02-29.jsonl",
];
const cases: [string, string, number | undefined][] = [
  ["default 7 days", "2026-03-10T12:00:00Z", undefined],
  ["1 day", "2026-03-10T12:00:00Z", 1],
  ["0.5 days", "2026-03-10T12:00:00Z", 0.5],
  // Already the next day in the fixture zone.
  ["3.9 days, local date", "2026-03-10T23:30:00Z", 3.9],
  ["NaN days", "2026-03-10T12:00:00Z", NaN],
];
for (const [index, [name, now, days]] of cases.entries()) {
  const dir = join(root, String(index));
  mkdirSync(join(dir, "zcode-2000-01-01.jsonl"), { recursive: true });
  for (const file of NAMES) writeFileSync(join(dir, file), "x");
  const { lines, logger } = recorder();
  const result = await cleanupLogRetention({ logDir: dir, logger, now: new Date(now), retentionDays: days });
  result.deletedFiles.sort();
  rows.push(`${name}\t${JSON.stringify(result)}\t${lines.join(" | ").split(dir).join("<dir>")}`);
}
const missing = await cleanupLogRetention({ logDir: join(root, "missing"), now: new Date(0) });
rows.push(`missing directory\t${JSON.stringify(missing)}\t-`);
writeFileSync(record, `${rows.join("\n")}\n`);
console.log(`retention_probe: ${rows.length} lines`);

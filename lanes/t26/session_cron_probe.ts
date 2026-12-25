// Rows of packages/services/src/session/automationCronValidation.ts: which expressions croner
// takes, and what the check of a schedule rule answers.
//
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/session_cron_probe.ts small
//   HOME=$PWD/lanes/t26/scratch/home ./x js lanes/t26/session_cron_probe.ts record
import { existsSync, writeFileSync } from "node:fs";

const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const original = await import(`${PACKAGES}/services/src/session/automationCronValidation.ts`);

const EXPRESSIONS: Record<string, string[]> = {
  five: [
    "* * * * *", "*/5 * * * *", "0 9 * * 1-5", "0 0 1 1 *", "59 23 31 12 7", "0 0 * * 0",
    "60 * * * *", "* 24 * * *", "* * 0 * *", "* * 32 * *", "* * * 0 *", "* * * 13 *",
    "* * * * 8", "5-1 * * * *", "1,2,3 * * * *", "1,,2 * * * *", "*/0 * * * *", "*/60 * * * *",
    "*/61 * * * *", "5/10 * * * *", "1-10/3 * * * *", "-1 * * * *", "1.5 * * * *", "a * * * *",
    "0 0 31 2 *", "0 0 30 2 *",
  ],
  names: [
    "0 0 * JAN *", "0 0 * jan-mar *", "0 0 * * MON", "0 0 * * mon-fri", "0 0 * * SUN",
    "0 0 * * monday", "0 0 * january *", "0 0 * foo *",
  ],
  marks: [
    "0 0 L * *", "0 0 * * L", "0 0 * * 5L", "0 0 * * 5#2", "0 0 * * 5#6", "0 0 * * 5#0",
    "0 0 * * MON#1", "0 0 * * MON#L", "0 0 15W * *", "0 0 W * *", "0 0 LW * *", "0 0 L-3 * *",
    "? ? * * *", "0 0 ? * *", "0 0 1 * +MON", "0 0 1 * +1",
  ],
  six: [
    "0 * * * * *", "*/10 * * * * *", "59 59 23 31 12 7", "60 * * * * *", "0 0 0 * * MON-FRI",
    "0 0 0 L * *",
  ],
  seven: [
    "0 0 0 1 1 * 2030", "0 0 0 1 1 * *", "0 0 0 1 1 * 2030-2035", "0 0 0 1 1 * */2",
    "0 0 0 1 1 * 0", "0 0 0 1 1 * 1", "0 0 0 1 1 * 9999", "0 0 0 1 1 * 10000",
    "0 0 0 1 1 * 1999", "0 0 0 1 1 * 2030,2031",
  ],
  counts: ["", " ", "*", "* *", "* * *", "* * * *", "* * * * * * * *"],
  at: [
    "@yearly", "@annually", "@monthly", "@weekly", "@daily", "@midnight", "@hourly", "@reboot",
    "@DAILY", " @daily ", "@minutely", "@every 5m", "@",
  ],
  iso: [
    "2030-01-01T00:00:00", "2030-01-01T00:00:00Z", "2030-01-01 00:00:00", "2030-01-01",
    "2030-01-01T00:00", "2030-13-01T00:00:00", "2030-02-30T00:00:00", "2030-01-01T25:00:00",
    "2030-01-01T00:00:00+02:00", "2020-01-01T00:00:00", "2030-01-01T00:00:00.000Z",
    "2030-1-1T0:0:0", "20300101T000000",
  ],
  spaces: [
    "  * * * * *  ", "*  *  *  *  *", "*\t*\t*\t*\t*", "* * * * *\n", "*\n* * * *",
    "*\u00a0* * * *",
  ],
};

const BASE = { unit: "daily", interval: 1, hour: 9, minute: 30, anchorAt: 1767258000000 };
const RULES: Record<string, unknown>[] = [
  {},
  ...["minute", "hourly", "daily", "yearly", "second", "", "Daily"].map((unit) => ({ unit })),
  ...[0, 1, 2, 1200, 1201, 100000, -1, 1.5, "1", null].map((interval) => ({ interval })),
  ...[0, 23, 24, -1, 9.5, null].map((hour) => ({ hour })),
  ...[0, 59, 60, -1, 0.5, null].map((minute) => ({ minute })),
  ...[1.5, 0, -5, null].map((anchorAt) => ({ anchorAt })),
  { monthlyMode: "date" }, { monthlyMode: "weekday" }, { monthlyMode: "other" },
  ...[[], [0], [6], [7], [-1], [1, 1], [1, 9], [1.5], null].map((weekdays) => ({ weekdays })),
  ...[[], [1], [12], [0], [13], [3, 3], null].map((months) => ({ months })),
  ...[[], [1], [31], [0], [32], [2.5], null].map((monthDays) => ({ monthDays })),
  { unit: "weekly" }, { unit: "weekly", weekdays: [] }, { unit: "weekly", weekdays: [1, 3] },
  { unit: "monthly" }, { unit: "monthly", monthDays: [1] }, { unit: "monthly", monthDays: [] },
  { unit: "monthly", weekdays: [1] },
  { unit: "monthly", monthlyMode: "date" },
  { unit: "monthly", monthlyMode: "date", monthDays: [15] },
  { unit: "monthly", monthlyMode: "date", weekdays: [1] },
  { unit: "monthly", monthlyMode: "weekday" },
  { unit: "monthly", monthlyMode: "weekday", weekdays: [1] },
  { unit: "monthly", monthlyMode: "weekday", weekdays: [1, 2] },
  { unit: "monthly", monthlyMode: "weekday", monthDays: [1] },
  ...[1200, 1201].map((interval) => ({ unit: "monthly", interval, monthDays: [1] })),
  ...["minute", "hourly", "weekly", "yearly"].map((unit) => ({ unit, interval: 1201, weekdays: [1] })),
  { unit: "yearly", months: [2], monthDays: [30] }, { unit: "yearly", months: [13] },
  // The order of the checks: every later one is wrong too.
  { unit: "x", interval: 0, hour: 24, minute: 60, monthlyMode: "x", weekdays: [], months: [], monthDays: [] },
  { interval: 0, hour: 24, minute: 60, weekdays: [], months: [], monthDays: [] },
  { unit: "monthly", interval: 1201, hour: 24, minute: 60, weekdays: [], months: [], monthDays: [] },
  { hour: 24, minute: 60, weekdays: [], months: [], monthDays: [] },
  { minute: 60, weekdays: [], months: [], monthDays: [] },
  { weekdays: [], months: [], monthDays: [] },
  { months: [], monthDays: [] },
  { unit: "monthly", months: [], monthDays: [] },
  { unit: "weekly", months: [], monthDays: [] },
];

function rule(change: Record<string, unknown>) {
  const input = { ...BASE, ...change };
  try {
    original.assertValidAutomationScheduleRule(input);
    return { kind: "rule", input, error: null };
  } catch (error) {
    return { kind: "rule", input, name: (error as Error).name, error: (error as Error).message };
  }
}

const small = process.argv[2] === "small";
const expressions = Object.entries(EXPRESSIONS).flatMap(([group, list]) =>
  (small ? list.slice(0, 1) : list).map((input) => (
    { kind: "expr", group, input, valid: original.isValidCronExpr(input) }
  )));
const rules = (small ? [{}, { unit: "weekly" }] : RULES).map(rule);
const rows = [...expressions, ...rules];
const text = `${[{ kind: "meta", rows: rows.length }, ...rows]
  .map((row) => JSON.stringify(row)).join("\n")}\n`
  .replace(/[^\n\x20-\x7e]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
if (small) {
  for (const row of expressions) console.log(row.group, row.valid);
  for (const row of rules) console.log(row.error === null, (row.error ?? "").length);
} else if (process.argv[2] === "record") {
  const out = new URL("./session_cron_probe.out", import.meta.url).pathname;
  if (existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`expressions ${expressions.length}, rules ${rules.length}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}

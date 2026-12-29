// Rows of the original for session/automationCron.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home TZ=Europe/Berlin LC_ALL=en_US.UTF-8 /usr/bin/node lanes/t26/automation_cron_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home TZ=Europe/Berlin LC_ALL=en_US.UTF-8 /usr/bin/node lanes/t26/automation_cron_probe.mjs record
//
// Every time is handed in; the zone and the language are the fixture's, or the script stops. A
// `chain` holds the answers one after another, each of them the `from` of the next. No file is read
// or written but this script's own record.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./automation_cron_probe.out", import.meta.url));
const taken = existsSync(out);
const { locale, timeZone } = Intl.DateTimeFormat().resolvedOptions();
if (locale !== "en-US" || timeZone !== "Europe/Berlin") throw new Error("not the fixture's zone and language");
const it = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/session/automationCron.ts");

const rows = [{ kind: "meta", node: process.version, timeZone, locale }];
const at = (year, month, day, hour = 0, minute = 0, second = 0, ms = 0) => new Date(year, month - 1, day, hour, minute, second, ms).getTime();
const attempt = (work) => {
  try {
    return { answer: work() };
  } catch (error) {
    return { error: error.name, message: error.message };
  }
};
const chain = (from, count, next) => {
  const answers = [];
  for (let now = from; answers.length < count && now !== null; answers.push(now)) now = next(now);
  return answers;
};

for (const recurring of [true, false]) for (const maxRuns of [undefined, 0, 1, 2]) rows.push({ kind: "one-shot", recurring, maxRuns, answer: it.isOneShotAutomation({ recurring, maxRuns }) });

// Rules.
const anchor = at(2026, 1, 31, 10, 17, 42, 123);
const rule = (unit, interval, more = {}) => ({ unit, interval, hour: 9, minute: 49, anchorAt: anchor, ...more });
const rules = [
  rule("minute", 1), rule("minute", 10), rule("minute", 90), rule("minute", 0),
  rule("hourly", 1), rule("hourly", 31), rule("hourly", 50, { minute: 5 }), rule("hourly", 0),
  rule("daily", 1), rule("daily", 40), rule("daily", 0), rule("daily", 1, { hour: 0, minute: 0 }),
  rule("weekly", 1), rule("weekly", 2, { weekdays: [5, 1, 3] }), rule("weekly", 1, { weekdays: [] }), rule("weekly", 1, { weekdays: [0, 1] }), rule("weekly", 1, { weekdays: [1, 0] }), rule("weekly", 1, { weekdays: [0, 1, 2, 3, 4, 5, 6] }), rule("weekly", 2, { weekdays: [6, 0] }),rule("weekly", 8, { weekdays: [0] }), rule("weekly", 1, { weekdays: [6, 6] }), rule("weekly", 1, { weekdays: [10, 9] }),
  rule("monthly", 1), rule("monthly", 1, { monthDays: [31, 1, 30] }), rule("monthly", 13, { monthDays: [29] }), rule("monthly", 1, { monthDays: [] }), rule("monthly", 1, { monthDays: [0, 32] }), rule("monthly", 1200, { monthDays: [31] }),
  rule("monthly", 1, { monthlyMode: "date", monthDays: [15], weekdays: [2] }), rule("monthly", 1, { monthlyMode: "weekday", weekdays: [2, 4], monthDays: [15] }), rule("monthly", 1, { monthlyMode: "weekday" }), rule("monthly", 5, { monthlyMode: "weekday", weekdays: [0] }),
  rule("yearly", 1), rule("yearly", 2), rule("yearly", 1, { months: [2], monthDays: [29] }), rule("yearly", 3, { months: [2], monthDays: [29] }), rule("yearly", 1, { months: [2], monthDays: [30] }), rule("yearly", 1, { months: [6, 3], monthDays: [15, 2] }), rule("yearly", 1, { months: [], monthDays: [] }), rule("yearly", 1, { months: [0], monthDays: [1] }), rule("yearly", 1, { months: [14], monthDays: [1] }), rule("yearly", 1, { months: [4] }),
  rule("daily", 1, { hour: 25, minute: 75 }), rule("hourly", 1, { minute: 75 }),
];
for (const each of rules) {
  for (const from of [anchor - 40 * 86_400_000, anchor - 1, anchor, anchor + 1]) rows.push({ kind: "rule", rule: each, from, chain: chain(from, 6, (now) => it.computeScheduleRuleNextRunAt(each, now)) });
}
// The changes of summer time: 02:30 is missing on 29 March 2026 and comes twice on 25 October 2026.
const nights = [at(2026, 3, 27, 12), at(2026, 10, 23, 12)];
for (const from of nights) {
  for (const each of [
    rule("daily", 1, { hour: 2, minute: 30 }), rule("daily", 1, { hour: 3, minute: 0 }), rule("weekly", 1, { hour: 2, minute: 30, weekdays: [0] }), rule("monthly", 1, { hour: 2, minute: 30, monthDays: [25, 29] }),
    rule("yearly", 1, { hour: 2, minute: 30, months: [3], monthDays: [29] }), rule("yearly", 1, { hour: 2, minute: 30, months: [10], monthDays: [25] }),
  ]) rows.push({ kind: "rule", rule: each, from, chain: chain(from, 5, (now) => it.computeScheduleRuleNextRunAt(each, now)) });
}
const second = at(2026, 10, 25, 1, 40) + 5_400_000; // 02:10, the second time
for (const anchorAt of [second - 3_600_000, second, at(2026, 3, 29, 1, 40)]) for (const minute of [0, 30]) {
  const each = rule("hourly", 1, { anchorAt, minute });
  rows.push({ kind: "rule", rule: each, from: anchorAt, chain: chain(anchorAt, 4, (now) => it.computeScheduleRuleNextRunAt(each, now)) });
}
// Each search on both sides of its bound.
const [y, m, d] = [2026, 1, 31];
const monday = 26; // the Monday of the anchor's week
for (const [each, last] of [
  [rule("daily", 1), at(y, m, d + 36_599, 9, 49)],
  [rule("daily", 7), at(y, m, d + 36_599 * 7, 9, 49)],
  [rule("weekly", 1, { weekdays: [1, 5] }), at(y, m, monday + 5_219 * 7 + 4, 9, 49)],
  [rule("weekly", 7, { weekdays: [1] }), at(y, m, monday + 5_215 * 7, 9, 49)],
  [rule("monthly", 1), at(y, m + 1_200, 1, 9, 49)],
  [rule("monthly", 1_200), at(y, m + 1_200, 1, 9, 49)],
  [rule("monthly", 7), at(y, m + 1_197, 1, 9, 49)],
  [rule("yearly", 1), at(y + 399, m, d, 9, 49)],
  [rule("yearly", 399), at(y + 399, m, d, 9, 49)],
  [rule("yearly", 400), at(y, m, d, 9, 49)],
]) for (const from of [last - 1, last]) rows.push({ kind: "rule", rule: each, from, chain: chain(from, 1, (now) => it.computeScheduleRuleNextRunAt(each, now)) });
// Times outside the range of dates.
for (const unit of ["minute", "hourly", "daily", "weekly", "monthly", "yearly"]) {
  const each = rule(unit, 1_000_000_000_000);
  const from = at(2027, 1, 1);
  rows.push({ kind: "far", rule: each, from, chain: chain(from, 1, (now) => it.computeScheduleRuleNextRunAt(each, now)) });
}
for (const each of [...rules, rule("weekly", 1, { weekdays: [10, 9, 1], months: [12, 2], monthDays: [31, 4] })]) rows.push({ kind: "definition", rule: each, answer: it.scheduleRuleDefinition(each) });

// Cron texts.
const crons = ["0 9 * * *", "* * * * *", "0 0 31 * *", "0 0 29 2 *", "30 2 * * *", "0 9 * * 1-5", "@daily", "0 0 30 2 *", "15 30 9 * * *", "2026-06-15T09:00:00", " 0 9 1 1 * "];
for (const cronExpr of crons) for (const from of [at(2026, 1, 1, 9), at(2026, 6, 15, 8, 59, 59, 999), ...nights]) {
  rows.push({ kind: "next", cronExpr, from, chain: chain(from, 4, (now) => it.computeNextRunAt(cronExpr, now)) });
}
const invalid = ["", "0 9", "not a cron", "60 9 * * *", "0 25 * * *", "0 9 0 * *", "*/0 * * * *"];
for (const cronExpr of invalid) rows.push({ kind: "next-error", cronExpr, valid: it.isValidCronExpr(cronExpr), ...attempt(() => it.computeNextRunAt(cronExpr, anchor)) });

const target = at(2026, 6, 15, 9);
const initial = (more, from) => rows.push({ kind: "initial", automation: { cronExpr: "0 9 15 6 *", recurring: false, ...more }, from, ...attempt(() => it.computeInitialAutomationNextRunAt({ cronExpr: "0 9 15 6 *", recurring: false, ...more }, from)) });
for (const age of [-1_800_001, -1_800_000, -60_000, -1, 0, 1, 999, 1_000, 59_999, 60_000, 293_000, 360_000, 1_799_999, 1_800_000, 1_800_001, 5_000_000]) initial({}, target + age);
for (const age of [1_000, 293_000]) {
  initial({ recurring: true }, target + age);
  initial({ scheduleRule: rule("minute", 5, { anchorAt: target }) }, target + age);
  initial({ cronExpr: "  0 9\t15 6 * " }, target + age);
  initial({ cronExpr: "\u00a00 9 15 6 *" }, target + age);
  initial({ cronExpr: "0 9 * * *" }, target + age);
  initial({ cronExpr: "0 9 15 6 1" }, target + age);
  initial({ cronExpr: "0 9 15 6 ?" }, target + age);
  initial({ cronExpr: "0 0 9 15 6 *" }, target + age);
  initial({ cronExpr: "0 9 30 2 *" }, target + age);
  initial({ cronExpr: "0 25 15 6 *" }, target + age);
  initial({ cronExpr: "" }, target + age);
  initial({ cronExpr: "0 9 29 2 *" }, at(2028, 2, 29, 9) + age);
  initial({ cronExpr: "30 2 29 3 *" }, at(2026, 3, 29, 3, 30) + age);
  initial({ cronExpr: "30 2 25 10 *" }, at(2026, 10, 25, 2, 30) + age);
  initial({ cronExpr: "30 2 25 10 *" }, at(2026, 10, 25, 2, 30) + 3_600_000 + age);
  initial({ cronExpr: "5 0 1 1 *" }, at(2026, 1, 1, 0, 5) + age);
  initial({ cronExpr: "0 12 31 12 *" }, at(2026, 12, 31, 12) + age);
  initial({ cronExpr: "59 23 1 9 *" }, at(2026, 9, 1, 23, 59) + age);
}
initial({}, at(2026, 9, 1, 12));

for (const delay of [0, 1, 10, 90, 1_440, 44_640, 525_600]) for (const from of [anchor, at(2026, 2, 28, 23, 59, 30), at(2028, 2, 28, 12), at(2026, 12, 31, 23, 59, 59, 999), at(2026, 3, 29, 1, 59, 59), second - 3_600_000]) {
  rows.push({ kind: "relative", delay, from, answer: it.buildRelativeDelaySchedule(delay, from) });
}
rows.push({ kind: "relative-far", delay: 1_000_000_000_000, from: anchor, answer: it.buildRelativeDelaySchedule(1_000_000_000_000, anchor) });

for (const cronExpr of ["*/5 * * * *", " */5 * * * * ", "*/5\t*  * * *", "\u00a0*/5 * * * *", "*/90 * * * *", "*/1 * * * *", "*/0 * * * *", "*/05 * * * *", "5 * * * *", "*/5 * * * 1", "*/5 * * * * *", "*/5 * * *", "*/9007199254740993 * * * *", "*/99999999999999999999 * * * *", ""]) {
  rows.push({ kind: "infer", cronExpr, anchorAt: anchor, valid: it.isValidCronExpr(cronExpr), answer: it.inferMinuteIntervalScheduleRule(cronExpr, anchor) ?? null });
}

const fields = ["5 9 * * *", "* * * * *", "? ? ? ? ?", "5 9 1,15 3,6 1,3,5", "5 9", "", "*/2 1-3 1#1 JAN MON", "5 9 1,,3 , 2,x", "0x10 1e1 L ? ?", " 5\t9 \u00a0 7 8 0 ", "-1 9 1 1 1", "5 -2 1 1 1", "5 9 -3 1 1", "5 9 1 -4 1", "5 9 1 1 -5", "5 9 1,-2 1 1", "-0 9 1 1 1", "5 9 7 8 1 2030", "1.5 9 7.5 8 1", "70 30 40 13 9", "+5 9.0 1 1 1", "99999999999999999999 9 1 1 1"];
for (const unit of ["minute", "hourly", "daily", "weekly", "monthly", "yearly"]) for (const cronExpr of fields) rows.push({ kind: "interval", unit, interval: 50, cronExpr, anchorAt: anchor, answer: it.buildIntervalScheduleRule(unit, 50, cronExpr, anchor) });
rows.push({ kind: "interval-unknown", unit: "decade", ...attempt(() => it.buildIntervalScheduleRule("decade", 1, "* * * * *", anchor)) });

const both = { cronExpr: "0 9 * * *", scheduleRule: rule("daily", 2) };
for (const automation of [both, { cronExpr: both.cronExpr }, { cronExpr: "no cron", scheduleRule: both.scheduleRule }, { cronExpr: "no cron" }]) rows.push({ kind: "automation", automation, from: anchor, ...attempt(() => it.computeAutomationNextRunAt(automation, anchor)) });

const ascii = (text) => text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map((row) => ascii(JSON.stringify(row)));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\/|[\u007f-\uffff]/.test(line)).length;
const kinds = {};
for (const row of rows) kinds[row.kind] = (kinds[row.kind] ?? 0) + 1;
const summary = `rows ${rows.length} ${JSON.stringify(kinds)}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const find of [(row) => row.error === "StaleOneShotAutomationScheduleError", (row) => row.kind === "rule" && row.rule.weekdays?.join() === "0,1", (row) => row.kind === "relative-far", (row) => row.kind === "interval" && row.cronExpr.startsWith("-1")]) console.log(lines[rows.findIndex(find)]);
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}

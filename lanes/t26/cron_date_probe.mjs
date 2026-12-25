// Rows of croner 10.0.1 for texts that it takes as a date (the first colon beyond index 0) and for
// `#L`: validity, the error, the next and the previous run from instants that the probe hands in.
// Under node, because the engine's Date.parse decides which texts are dates. The original calls
// `new Cron(expression)` without an option, so croner works in the process's zone: the run begins
// in UTC and a row with a zone sets it before it asks. (With croner's `timezone` option the
// milliseconds of "now" are lost, which is not the original's path.)
//
//   HOME=$PWD/lanes/t26/scratch/home TZ=UTC /usr/bin/node lanes/t26/cron_date_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home TZ=UTC /usr/bin/node lanes/t26/cron_date_probe.mjs record
import { existsSync, writeFileSync } from "node:fs";

const { Cron } = await import(
  "/path/to/polybius-dev/ref/ZCodium-build/node_modules/croner/dist/croner.js"
);
if (new Date(0).getTimezoneOffset() !== 0) throw new Error("TZ=UTC is missing");

const NOW = Date.UTC(2028, 0, 15, 12, 0, 0, 250);
const BERLIN = "Europe/Berlin";
const DATES = [
  ["2030-01-01T00:00:00"], ["2030-01-01T00:00:00Z"], ["2030-01-01 00:00:00"], ["2030-01-01T00:00"],
  ["2030-02-30T00:00:00"], ["2030-02-31T00:00:00Z"], ["2030-02-32T00:00:00"], ["2030-04-31T10:00:00"],
  ["2030-01-01T00:00:00+02:00"], ["2030-01-01T00:00:00-0530"], ["2030-01-01T00:00:00+02"],
  ["2020-01-01T00:00:00"], ["2020-01-01T00:00:00Z"], ["2030-01-01T00:00:00.000Z"],
  ["2030-01-01T00:00:00.999Z"], ["2030-01-01T00:00:00.5"], ["2030-13-01T00:00:00"],
  ["2030-01-01T25:00:00"], ["2030-01-01T24:00:00"], ["2030-01-01T23:60:00"], ["2030-01-01T23:59:60"],
  ["2030-1-1T0:0:0"], ["2030-1-1 0:0:0"], ["2030-01-01t00:00:00z"], [" 2030-01-01T00:00:00"],
  ["2030-01-01T00:00:00 "], ["+002030-01-01T00:00:00Z"], ["1969-12-31T23:59:59Z"],
  ["Jan 1 2030 10:00"], ["1 January 2030 10:00:00"], ["Tue, 01 Jan 2030 10:00:00 GMT"],
  ["Tue Jan 01 2030 10:00:00"], ["Jan 1 2030 10:00 +0200"], ["1/2/2030 10:00"], ["2030/01/02 10:00"],
  ["10:30"], [":30"], ["at 10:30"], ["0 0 * * 1:2"], ["* * * * *:"], ["@daily:"], ["x:y"], ["1:"],
  ["2030-07-01T10:00:00", BERLIN], ["2030-07-01T10:00:00Z", BERLIN],
  ["2030-01-01T10:00:00", BERLIN], ["2030-01-01T10:00:00+05:00", BERLIN],
  ["2030-03-31T02:30:00", BERLIN], ["2030-03-31T01:30:00", BERLIN], ["2030-03-31T03:30:00", BERLIN],
  ["2030-10-27T02:30:00", BERLIN], ["2030-10-27T00:30:00Z", BERLIN],
  ["2030-10-27T01:30:00Z", BERLIN], ["2030-10-27T02:00:00Z", BERLIN],
];
const PATTERNS = [
  "0 0 * * MON#L", "0 0 * * mon#l", "0 0 * * 5#L", "0 0 * * 5#l", "0 0 * * 5L", "0 0 * * MON-WED#L",
  "0 0 * * 1#L,3#2", "0 0 * * SUN#L", "0 0 * * 7#L", "0 0 1 * +5#L", "0 0 * * *#L", "0 0 * * #L",
  "0 0 * * 5#LL", "0 0 * * 5#", "0 0 * * MON#", "0 0 * * 5##2", "0 0 * * 5#2#3", "0 0 * * 5#02",
  "0 0 * * 5#6",
];

const iso = (date) => (date ? date.toISOString() : null);

function dateRow([input, zone]) {
  const row = { kind: "date", input, zone: zone ?? "UTC" };
  process.env.TZ = row.zone;
  const summer = new Date(Date.UTC(2030, 6, 1)).getTimezoneOffset();
  if (summer !== (zone ? -120 : 0)) throw new Error("the zone did not change");
  try {
    const cron = new Cron(input);
    // Without a date the text went the way of a pattern.
    const once = cron.getOnce();
    if (once === null) return { ...row, valid: true, once: null, runs: [] };
    const at = once.getTime();
    const runs = [NOW, at - 1000, at - 1, at, at + 1, at + 1000].map((from) => ({
      from,
      next: cron.nextRun(new Date(from))?.getTime() ?? null,
      previous: cron.previousRuns(1, new Date(from))[0]?.getTime() ?? null,
    }));
    return { ...row, valid: true, once: iso(once), runs };
  } catch (error) {
    return { ...row, valid: false, error: `${error.name}: ${error.message}` };
  }
}

function patternRow(input) {
  const row = { kind: "nth", input };
  process.env.TZ = "UTC";
  try {
    const cron = new Cron(input);
    return {
      ...row, valid: true, from: NOW,
      next: cron.nextRuns(4, new Date(NOW)).map((run) => run.getTime()),
      previous: cron.previousRuns(2, new Date(NOW)).map((run) => run.getTime()),
    };
  } catch (error) {
    return { ...row, valid: false, error: `${error.name}: ${error.message}` };
  }
}

const small = process.argv[2] === "small";
const dates = (small ? [DATES[0], DATES[16], DATES[43]] : DATES).map(dateRow);
const patterns = (small ? PATTERNS.slice(2, 3) : PATTERNS).map(patternRow);
const rows = [...dates, ...patterns];
const text = `${[{ kind: "meta", rows: rows.length }, ...rows]
  .map((row) => JSON.stringify(row)).join("\n")}\n`;
if (/[^\n\x20-\x7e]/.test(text)) throw new Error("a row is not ASCII");
if (small) {
  for (const row of rows) console.log(row.input, row.valid, row.once ?? row.error ?? iso(new Date(row.next[0])));
} else if (process.argv[2] === "record" || process.argv[2] === "uncommitted-again") {
  // `uncommitted-again` was used once: the first record was taken with croner's option.
  const out = new URL("./cron_date_probe.out", import.meta.url).pathname;
  if (process.argv[2] === "record" && existsSync(out)) throw new Error("the record stands already");
  writeFileSync(out, text);
  console.log(`dates ${dates.length}, patterns ${patterns.length}, bytes ${text.length}`);
} else {
  throw new Error("small or record");
}

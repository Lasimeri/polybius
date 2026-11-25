// Ground truth for crates/zc-libs/src/tz.rs and cron.rs: offsets from Intl (what croner uses
// for named zones), and croner 10.0.1 next/previous run times across DST gaps and overlaps.
//   ./x js lanes/f10/tz_cron_probe.mjs offsets|cron
import { Cron } from "croner";

const mode = process.argv[2] ?? "cron";

function offsetSeconds(ms, tz) {
  const f = new Intl.DateTimeFormat("en-US", { timeZone: tz, year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric", second: "numeric", hour12: false });
  const p = Object.fromEntries(f.formatToParts(new Date(ms)).map((x) => [x.type, parseInt(x.value, 10)]));
  if (p.hour === 24) p.hour = 0;
  const wall = Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second);
  return Math.round((wall - Math.floor(ms / 1000) * 1000) / 1000);
}

const iso = (ms) => (ms === null || ms === undefined ? "None" : "Some(" + ms + ")");

if (mode === "offsets") {
  const zones = ["UTC", "Europe/Berlin", "America/New_York", "Asia/Kolkata", "Australia/Lord_Howe", "Pacific/Auckland", "America/Sao_Paulo", "Europe/London", "Asia/Tokyo"];
  const instants = [
    "1900-06-01T00:00:00Z", "1969-12-31T23:59:59Z", "1970-01-01T00:00:00Z", "1995-07-01T00:00:00Z", "2020-01-15T12:00:00Z", "2020-07-15T12:00:00Z",
    "2026-03-08T06:59:59Z", "2026-03-08T07:00:00Z", "2026-03-29T00:59:59Z", "2026-03-29T01:00:00Z", "2026-10-25T00:59:59Z", "2026-10-25T01:00:00Z",
    "2026-11-01T05:59:59Z", "2026-11-01T06:00:00Z", "2026-04-04T14:59:59Z", "2026-04-04T15:00:00Z", "2026-10-03T15:59:59Z", "2026-10-03T16:00:00Z",
    "2037-12-31T00:00:00Z", "2040-07-01T00:00:00Z", "2100-01-01T00:00:00Z", "2100-07-01T00:00:00Z", "2262-07-01T00:00:00Z",
  ];
  for (const tz of zones) {
    const row = instants.map((t) => offsetSeconds(Date.parse(t), tz));
    console.log(`    ("${tz}", &[${row.join(", ")}]),`);
  }
  console.log("// instants: " + instants.map((t) => Date.parse(t)).join(", "));
} else {
  const cases = [
    // [pattern, tz, from ISO, count]
    ["30 2 * * *", "Europe/Berlin", "2026-03-28T12:00:00Z", 3],
    ["30 2 * * *", "Europe/Berlin", "2026-10-24T12:00:00Z", 3],
    ["0 * * * *", "Europe/Berlin", "2026-03-29T00:00:00Z", 4],
    ["0 * * * *", "Europe/Berlin", "2026-10-25T00:00:00Z", 5],
    ["30 2 * * *", "America/New_York", "2026-03-07T12:00:00Z", 3],
    ["30 1 * * *", "America/New_York", "2026-10-31T12:00:00Z", 3],
    ["0 2 8 3 *", "America/New_York", "2026-01-01T00:00:00Z", 2],
    ["*/15 * * * *", "America/New_York", "2026-03-08T06:30:00Z", 4],
    ["*/30 * * * *", "Australia/Lord_Howe", "2026-04-04T14:00:00Z", 5],
    ["0 9 * * 1-5", "Europe/Berlin", "2026-03-27T00:00:00Z", 4],
    ["0 0 L * *", "UTC", "2026-01-01T00:00:00Z", 4],
    ["0 0 15W * *", "UTC", "2026-02-01T00:00:00Z", 4],
    ["0 0 LW * *", "UTC", "2026-01-01T00:00:00Z", 3],
    ["0 0 * * 5#2", "UTC", "2026-01-01T00:00:00Z", 3],
    ["0 0 * * 5L", "UTC", "2026-01-01T00:00:00Z", 3],
    ["0 0 13 * 5", "UTC", "2026-01-01T00:00:00Z", 4],
    ["0 0 13 * +5", "UTC", "2026-01-01T00:00:00Z", 3],
    ["0 0 29 2 *", "UTC", "2026-01-01T00:00:00Z", 2],
    ["0 0 31 * *", "UTC", "2026-01-01T00:00:00Z", 5],
    ["*/10 * * * * *", "UTC", "2026-01-01T00:00:05Z", 4],
    ["0 0 0 1 1 * 2030", "UTC", "2026-01-01T00:00:00Z", 2],
    ["@daily", "UTC", "2026-05-05T10:00:00Z", 2],
    ["0 0 * JAN-MAR MON", "UTC", "2026-01-01T00:00:00Z", 3],
    ["5-10/2 8,20 * * *", "Asia/Kolkata", "2026-01-01T00:00:00Z", 6],
    ["0 12 * * *", "Pacific/Auckland", "2026-09-26T00:00:00Z", 3],
    ["59 23 * * *", "America/Sao_Paulo", "2026-01-01T00:00:00Z", 2],
  ];
  console.log("// (pattern, tz, from_ms, [next runs...])");
  // `local`: no timezone option and TZ set to the zone, the path ZCodium takes (JS Date).
  const makeCron = (pattern, tz) => {
    if (process.argv[3] !== "local") return new Cron(pattern, { timezone: tz });
    process.env.TZ = tz;
    return new Cron(pattern);
  };
  for (const [pattern, tz, from, n] of cases) {
    const cron = makeCron(pattern, tz);
    const runs = [];
    let cursor = new Date(from);
    for (let i = 0; i < n; i++) {
      const next = cron.nextRun(cursor);
      if (!next) break;
      runs.push(next.getTime());
      cursor = next;
    }
    console.log(`    (${JSON.stringify(pattern)}, ${JSON.stringify(tz)}, ${Date.parse(from)}, &[${runs.join(", ")}]),`);
  }
  console.log("// previous runs: (pattern, tz, from_ms, [previous...])");
  for (const [pattern, tz, from] of [["30 2 * * *", "Europe/Berlin", "2026-03-30T00:00:00Z"], ["0 * * * *", "Europe/Berlin", "2026-10-25T03:00:00Z"], ["0 0 L * *", "UTC", "2026-03-15T00:00:00Z"], ["*/5 * * * *", "America/New_York", "2026-03-08T07:12:00Z"], ["0 0 1 1 *", "UTC", "2026-06-01T00:00:00Z"]]) {
    const cron = new Cron(pattern, { timezone: tz });
    const runs = [];
    let cursor = new Date(from);
    for (let i = 0; i < 3; i++) {
      const previous = cron.previousRuns(1, cursor)[0];
      if (!previous) break;
      runs.push(previous.getTime());
      cursor = previous;
    }
    console.log(`    (${JSON.stringify(pattern)}, ${JSON.stringify(tz)}, ${Date.parse(from)}, &[${runs.join(", ")}]),`);
  }
  console.log("// invalid patterns");
  for (const p of ["", "* * * *", "* * * * * * * *", "60 * * * *", "* 24 * * *", "* * 32 * *", "* * 0 * *", "* * * 13 *", "* * * * 8", "*/0 * * * *", "5/10 * * * *", "10-5 * * * *", "a b c d e", "@reboot", "* * W * *", "0 0 1,L * *", "0 0 * * 1#6"]) {
    let r; try { new Cron(p); r = "valid"; } catch (e) { r = "invalid"; }
    console.log(`    (${JSON.stringify(p)}, ${r === "valid"}),`);
  }
}

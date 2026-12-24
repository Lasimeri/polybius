// Lane t18 run 26: compares two records ("label<TAB>json" lines) row by row, before a new one
// replaces the old one. For each changed row: its number, its label, its name, then each member
// that differs by its path; of two lists of texts the lines that went (-) and came (+).
// At most 120 lines are printed; the last line is the count.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/compare_records.ts OLD NEW
import "./home_guard.ts";
import { readFileSync } from "node:fs";
type Any = any;
const [before, after] = process.argv.slice(2, 4).map((path) => readFileSync(path, "utf8").trimEnd().split("\n"));
const said: string[] = [];
const same = (a: Any, b: Any) => JSON.stringify(a) === JSON.stringify(b);
const isTexts = (value: Any) => Array.isArray(value) && value.length > 0 && value.every((one) => typeof one === "string");
const walk = (a: Any, b: Any, path: string): void => {
  if (same(a, b)) return;
  if (isTexts(a) && isTexts(b)) {
    said.push(`  ${path}: ${a.length} lines, now ${b.length}`);
    const left = [...b];
    const gone = a.filter((line: string) => { const at = left.indexOf(line); if (at >= 0) left.splice(at, 1); return at < 0; });
    for (const line of gone) said.push(`    - ${line}`);
    for (const line of left) said.push(`    + ${line}`);
    if (gone.length + left.length === 0) said.push("    another order");
  } else if (a && b && typeof a === "object" && typeof b === "object") {
    for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) walk(a[key], b[key], `${path}.${key}`);
  } else said.push(`  ${path}: ${JSON.stringify(a)?.slice(0, 200)} now ${JSON.stringify(b)?.slice(0, 200)}`);
};
let changed = 0;
for (let i = 0; i < Math.max(before.length, after.length); i++) {
  if (before[i] === after[i]) continue;
  changed += 1;
  const [old, now] = [before[i], after[i]].map((line) => (line === undefined ? undefined : [line.slice(0, line.lastIndexOf("\t")).replaceAll("\t", " "), JSON.parse(line.slice(line.lastIndexOf("\t") + 1))]));
  const row = (now ?? old)!;
  said.push(`row ${i + 1} ${row[0]} ${JSON.stringify(row[1].case?.label ?? row[1].label ?? null)}`);
  if (!old || !now) said.push(old ? "  gone" : "  new");
  else walk(old[1], now[1], "");
}
for (const line of said.slice(0, 120)) console.log(line.slice(0, 180));
if (said.length > 120) console.log(`${said.length - 120} more lines`);
console.log(`${before.length} rows, ${after.length} rows, ${changed} changed`);

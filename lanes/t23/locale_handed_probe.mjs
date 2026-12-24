// Lane t23 run 22: for which names a locale that is handed in (the one call is
// packages/shared/src/pluginStoreOrdering.ts line 65) gives the order of the root. It replays the
// `pair` rows and the points of locale_compare_probe.out under real node. One JSON object per line:
//   { locale, what, count, differ, first }   first: up to 3 of the differing pairs, as code points
// what: pairs by the scripts in them (ideographs: one or both texts hold U+4E00-9FFF or a form of one;
//   arabic: U+0600-06FF and no ideograph; other: neither), and "neighbours": each point of the order
//   against the next one, both without ideographs and Arabic letters.
// Run: HOME=$PWD/lanes/t23/scratch/home LC_ALL=en_US.UTF-8 /usr/bin/node lanes/t23/locale_handed_probe.mjs
import fs from "node:fs";

const rows = fs.readFileSync("lanes/t23/locale_compare_probe.out", "utf8").trim().split("\n").map((line) => JSON.parse(line));
const hex = (text) => [...text].map((it) => it.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")).join(" ");
const group = (text) => (/[\u3038-\u303a\u4e00-\u9fff]/.test(text) ? "ideographs" : /[\u0600-\u06ff]/.test(text) ? "arabic" : "other");
const sets = { ideographs: [], arabic: [], other: [], neighbours: [] };
for (const { kind, left, right } of rows) if (kind === "pair") sets[group(left + right)].push([left, right]);
const order = rows.filter((row) => row.kind === "order").flatMap((row) => row.items.split(" "))
  .map((item) => String.fromCodePoint(Number.parseInt(item.slice(1), 16))).filter((text) => group(text) === "other");
order.slice(1).forEach((text, index) => sets.neighbours.push([order[index], text]));
const out = [];
for (const locale of ["en-US", "zh-CN", "fa"])
  for (const [what, pairs] of Object.entries(sets)) {
    const wrong = pairs.filter(([left, right]) => Math.sign(left.localeCompare(right, locale)) !== Math.sign(left.localeCompare(right, "en-US")));
    out.push(JSON.stringify({ locale, what, count: pairs.length, differ: wrong.length, first: wrong.slice(0, 3).map((pair) => pair.map(hex)) }));
  }
fs.writeFileSync("lanes/t23/locale_handed_probe.out", `${out.join("\n")}\n`);
console.log(`${out.length} rows`);

// Looks at the iconv-lite double-byte tables to decide how to embed them compactly.
// Run: ./x js lanes/f11/probe-tables.mjs
import { createRequire } from "node:module";
const require = createRequire("/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/iconv-lite/");
const names = ["cp936", "gbk-added", "gb18030-ranges", "shiftjis", "cp949", "cp950", "eucjp", "big5-added"];
for (const name of names) {
  const table = require(`./encodings/tables/${name}.json`);
  if (name === "gb18030-ranges") {
    console.log(name, JSON.stringify(table).slice(0, 400));
    continue;
  }
  let entries = 0;
  let rows = table.length;
  let nonString = 0;
  let deltaHist = new Map();
  let prev = null;
  let singletons = 0;
  for (const row of table) {
    const [start, chars, ...rest] = row;
    if (typeof chars === "string") {
      const cps = Array.from(chars).map((c) => c.codePointAt(0));
      entries += cps.length;
      for (const cp of cps) {
        if (prev !== null) {
          const d = cp - prev;
          const key = Math.abs(d) < 64 ? d : d > 0 ? "big+" : "big-";
          deltaHist.set(key, (deltaHist.get(key) ?? 0) + 1);
        }
        prev = cp;
      }
    } else {
      nonString++;
      singletons++;
    }
  }
  const top = [...deltaHist.entries()].sort((a, b) => b[1] - a[1]).slice(0, 10);
  console.log(name.padEnd(16), "rows", rows, "entries", entries, "nonString", nonString, "top deltas", JSON.stringify(top));
  console.log("  first rows", JSON.stringify(table.slice(0, 3)).slice(0, 300));
}

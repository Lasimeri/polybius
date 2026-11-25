// Prints the text after each of the sixteen replacers of the `ignore` package for some patterns.
// Run: ./x js lanes/f11/probe-ignore-steps.mjs
import { readFileSync } from "node:fs";
const source = readFileSync("/media/1TB-NVMe/zcode-TUI_RustPort/ref/ZCodium-build/node_modules/ignore/index.js", "utf8");
const patched = source.replace("module.exports = factory", "module.exports = factory; module.exports.REPLACERS = REPLACERS");
const module_ = { exports: {} };
new Function("module", "exports", "require", "process", patched)(module_, module_.exports, () => ({}), { env: {}, platform: "linux" });
const { REPLACERS } = module_.exports;
for (const pattern of process.argv.slice(2).length ? process.argv.slice(2) : ["\\\\*", "\\/a", "a\\/"]) {
  console.log("pattern", JSON.stringify(pattern));
  let text = pattern;
  REPLACERS.forEach(([matcher, replacer], index) => {
    const next = text.replace(matcher, replacer.bind(pattern));
    if (next !== text) console.log("  R" + index, JSON.stringify(text), "->", JSON.stringify(next));
    text = next;
  });
  console.log("  final", JSON.stringify(text));
}

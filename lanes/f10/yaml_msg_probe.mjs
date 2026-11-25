// Error messages (with code frame) of yaml.parse and the front matter regexes of the callers.
import { parse } from "yaml";

process.removeAllListeners("warning");
process.on("warning", () => {});
const inputs = ["a: b: c", "name: x\ndescription: Use when: a thing", "a: [1, 2", "\ta: 1", "a: 1\na: 2", "\"\\q\"", "'unterminated", "a:\n  - b\n c: d",
  "k: v\n---\nk2: v2", "line one\n\nbad: [x, y\nmore: 1", "\u00e9\u00e9: x: y"];
console.log("// parse error messages");
for (const s of inputs) {
  try { parse(s); console.log(`    (${JSON.stringify(s)}, "OK"),`); }
  catch (e) { console.log(`    (${JSON.stringify(s)}, ${JSON.stringify(e.message)}),`); }
}

const re = /^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/u;
const fm = ["---\na: 1\n---\nbody", "---\r\na: 1\r\n---\r\nbody\r\n", "---\na: 1\n---", "no front", "---\n---\nx", "---\n\n---\nx", "---\na: 1\n----\nx\n---\ny", "---\na: 1\n--- \nx", "\u{feff}---\na: 1\n---\nb", "---\na: 1"];
console.log("// front matter: (text, capture, rest) per the callers' regex (no BOM handling)");
for (const s of fm) {
  const m = re.exec(s);
  console.log(`    (${JSON.stringify(s)}, ${m ? "Some(" + JSON.stringify(m[1]) + ")" : "None"}, ${JSON.stringify(m ? s.slice(m[0].length) : s)}),`);
}

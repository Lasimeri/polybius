// Prints the Bash tool description of the captured request as a Rust string literal body.
// Run: ./x js lanes/coord/bash_description_probe.mjs
import { readFileSync } from "node:fs";
const request = JSON.parse(readFileSync("/path/to/polybius-dev/ref/golden/req-001.json", "utf8"));
const body = request.body ?? request;
const tool = body.tools.find((entry) => (entry.function?.name ?? entry.name) === "Bash");
const description = tool.function?.description ?? tool.description;
let out = "";
for (const ch of description) {
  const code = ch.codePointAt(0);
  if (ch === "\n") out += "\\n";
  else if (ch === '"') out += '\\"';
  else if (ch === "\\") out += "\\\\";
  else if (code > 126) out += "\\u{" + code.toString(16) + "}";
  else out += ch;
}
console.log(out);

// Lane f05 helper: print, per tool contract file, the top-level statements an Input JSON Schema
// depends on (the Input schema, every same-file statement it references transitively, and the
// export statement that builds the JSON Schema), so the Rust golden schemas can be written from
// the real definitions. Comments are dropped to keep the output small.
//
// usage: ./x js lanes/f05/extract-defs.mjs <file-stem> [<file-stem> ...]

import { readFileSync } from "node:fs";

const TOOLS = "/media/1TB-NVMe/zcode-TUI_RustPort/ZCodium/apps/zcode-cli/packages/contracts/src/tools";

function splitStatements(text) {
  const lines = text.split("\n");
  const statements = [];
  let current = null;
  for (const line of lines) {
    const startsTop = line.length > 0 && !/^\s/.test(line) && !/^[)}\]]/.test(line);
    if (startsTop) {
      current = { lines: [line] };
      statements.push(current);
    } else if (current) {
      current.lines.push(line);
    }
  }
  return statements.map((s) => {
    const head = s.lines[0];
    const m = head.match(/^(?:export\s+)?(?:const|function|let)\s+([A-Za-z_$][\w$]*)/);
    return { name: m ? m[1] : null, text: s.lines.join("\n").replace(/\n+$/, ""), head };
  });
}

function stripComments(text) {
  return text
    .split("\n")
    .filter((line) => !/^\s*(\/\/|\/\*|\*)/.test(line))
    .join("\n");
}

for (const stem of process.argv.slice(2)) {
  const text = readFileSync(`${TOOLS}/${stem}.ts`, "utf8");
  const statements = splitStatements(text).filter((s) => !s.head.startsWith("import "));
  const byName = new Map(statements.filter((s) => s.name).map((s) => [s.name, s]));
  const wanted = new Set();
  const queue = [];
  for (const s of statements) {
    if (s.name && /Input(Model)?(Json)?Schema$|InputSchema$|InputObjectSchema$|ToolInputSchema$/.test(s.name)) {
      wanted.add(s.name);
      queue.push(s.name);
    }
  }
  while (queue.length > 0) {
    const name = queue.pop();
    const body = byName.get(name)?.text ?? "";
    for (const id of body.match(/[A-Za-z_$][\w$]*/g) ?? []) {
      if (byName.has(id) && !wanted.has(id) && id !== name) {
        const target = byName.get(id);
        if (/^export const [A-Z_]+_NAME/.test(target.head)) continue;
        wanted.add(id);
        queue.push(id);
      }
    }
  }
  console.log(`\n######## ${stem}.ts`);
  for (const s of statements) {
    if (s.name && wanted.has(s.name)) console.log(stripComments(s.text));
  }
}

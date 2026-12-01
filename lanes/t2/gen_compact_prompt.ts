// Lane t2, tenth brief: generates the Rust constants of core/src/compact/prompt.ts
// (NO_TOOLS_PREAMBLE, BASE_COMPACT_PROMPT, NO_TOOLS_TRAILER) from the original's source text,
// checks them against the original's buildCompactPrompt (the control), and writes them as
// concat! pieces of at most 80 source columns, every non-ASCII character as a \u{..} escape.
// No home directory, no network. Run: ./x js lanes/t2/gen_compact_prompt.ts
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
const R = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages";
const prompt = await import(`${R}/core/src/compact/prompt.ts`);
const source = readFileSync(`${R}/core/src/compact/prompt.ts`, "utf8");

const literal = (name: string): string => {
  const start = source.indexOf(`const ${name} =`);
  if (start < 0) throw new Error(`missing ${name}`);
  const end = source.indexOf(";\n", start);
  const expression = source.slice(source.indexOf("=", start) + 1, end);
  return new Function(`return (${expression});`)() as string;
};
const consts: Array<[string, string]> = [
  ["NO_TOOLS_PREAMBLE", literal("NO_TOOLS_PREAMBLE")],
  ["NO_TOOLS_TRAILER", literal("NO_TOOLS_TRAILER")],
  ["BASE_COMPACT_PROMPT", literal("BASE_COMPACT_PROMPT")],
];
const byName = new Map(consts);
const control = prompt.buildCompactPrompt(undefined);
const joined = `${byName.get("NO_TOOLS_PREAMBLE")}${byName.get("BASE_COMPACT_PROMPT")}${byName.get("NO_TOOLS_TRAILER")}`;
if (joined !== control) throw new Error("the extracted constants do not join to buildCompactPrompt(undefined)");

const escape = (text: string): string =>
  [...text]
    .map((ch) => {
      const code = ch.codePointAt(0)!;
      if (ch === "\\") return "\\\\";
      if (ch === '"') return '\\"';
      if (ch === "\n") return "\\n";
      if (ch === "\t") return "\\t";
      if (code < 0x20 || code > 0x7e) return `\\u{${code.toString(16)}}`;
      return ch;
    })
    .join("");

const WIDTH = 80;
const pieces = (text: string): string[] => {
  const out: string[] = [];
  const lines = text.split("\n");
  lines.forEach((line, index) => {
    const end = index < lines.length - 1 ? "\n" : "";
    let rest = line + end;
    if (rest === "") return;
    while (escape(rest).length > WIDTH) {
      let cut = rest.lastIndexOf(" ", WIDTH - 8);
      if (cut <= 0) cut = WIDTH - 8;
      out.push(rest.slice(0, cut + 1));
      rest = rest.slice(cut + 1);
    }
    out.push(rest);
  });
  return out;
};

let rust = "";
let units = 0;
for (const [name, text] of consts) {
  const parts = pieces(text);
  if (parts.join("") !== text) throw new Error(`split of ${name} lost text`);
  rust += `const ${name}: &str = concat!(\n${parts.map((p) => `    "${escape(p)}",`).join("\n")}\n);\n\n`;
  units += text.length;
}
const outDir = `${process.cwd()}/lanes/t2/scratch/gen`;
mkdirSync(outDir, { recursive: true });
writeFileSync(`${outDir}/compact_prompt_consts.rs.txt`, rust);
console.log(`consts\t${consts.length}\tunits\t${units}\tcontrol\t${control.length}\tlines\t${rust.split("\n").length}\tmaxcol\t${Math.max(...rust.split("\n").map((l) => l.length))}`);
console.log(`nonascii\t${[...control].filter((c) => c.codePointAt(0)! > 127).length}`);

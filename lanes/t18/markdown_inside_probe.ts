// Lane t18 run 40, step c3: what the terminal library's highlighter answers to code inside joined text
// and inside the text of a quote: which info strings reach a parser of their own there, where the code
// starts and ends, and code of several lines, whose further lines begin with the marks of the list or
// quote around it.
//   text   {text, highlights: [start, end, group, meta]}
// Writes lanes/t18/markdown_inside_probe.out, read by the tests of crates/zc-term/src/markdown_spans.rs.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_inside_probe.ts [OUT]
import "./home_guard.ts";
import { ask } from "./syntax.ts";
import { record } from "./transcript_frames.ts";
const { out, write } = record("markdown_inside_probe");

const texts = new Set<string>();
/** A block with this info string in a list item. */
const item = (info: string, lines: string[], fence = "```") =>
  ["- a", `  ${fence}${info}`, ...lines.map((line) => `  ${line}`), `  ${fence}`].join("\n");

const words = [
  "ts", "typescript", "tsx", "typescriptreact", "js", "javascript", "jsx", "javascriptreact", "zig",
  "TS", "Js", "Zig", "ts title", " ts", "ts {1}", "ts{1}", "ts,x", "rust", "",
];
for (const word of words) texts.add(item(word, ["const a = 1;"]));

const lines = ["const a = `x", "  ${b} y`;", "", "/* c", "   d */", "if (a) {", "  f(a.b);", "}"];
texts.add(item("ts", lines));
texts.add(item("ts", lines, "~~~"));
texts.add(item("ts", []));
texts.add(item("ts", [""]));
texts.add(item("ts", ["    a();", "  b();"]));
// How a block with tildes ends, and one whose last fence is the longer one.
for (const word of ["ts", "rust"]) {
  for (const end of ["", "\n", "\nb", "\n- b\n"]) texts.add(`${item(word, ["a();"], "~~~")}${end}`);
}
texts.add("- a\n  ~~~~ts\n  a();\n  ~~~~~");
texts.add("- a\n  ```ts\n  a();\n  `````");
// Without a closing fence, and the text that follows one.
for (const end of ["", "\n", "\n  const a", "\n  const a = 1;", "\n  const a = 1;\n", "\n  a();\n\n"]) texts.add(`- a\n  \`\`\`ts${end}`);
texts.add(`${item("ts", ["a();"])}\n  b\n- c`);
texts.add(`${item("ts", ["a();"])}\n\nc\n`);
// Other places: the line of the item itself, a numbered list, a list in a list, a quote in a list.
texts.add("- ```ts\n  a();\n  b();\n  ```");
texts.add("1. a\n   ```ts\n   a();\n   b();\n   ```");
texts.add("- a\n  - b\n    ```ts\n    a();\n    b();\n    ```");
texts.add("- a\n  > ```ts\n  > a();\n  > b();\n  > ```");
// Two blocks, of one language and of two.
texts.add(`${item("ts", ["a();"])}\n${item("ts", ["b();"])}`);
texts.add(`${item("ts", ["a();"])}\n${item("zig", ["b();"])}\n${item("rust", ["c();"])}\n${item("js", ["d();"])}`);
// The text of a quote stands without its marks.
texts.add("# a\n```ts\na();\nb();\n```");
texts.add("```ts\na();\nb();\n```\nc");
// Markdown inside Markdown.
for (const word of ["md", "markdown"]) texts.add(item(word, ["# b"]));
texts.add(item("md", ["# b", "", "c **d** `e`", "", "- f", "- [x] g", "", "> h", "", "---"]));
texts.add(item("md", ["```ts", "a();", "```"], "````"));
texts.add(item("md", ["| a | b |", "|---|---|", "| c | *d* |"]));
texts.add("```md\n# b\n```\n\n# c");

for (const text of texts) out("text", { text, highlights: await ask(text, "markdown") });
write();
process.exit(0);

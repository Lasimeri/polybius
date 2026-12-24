// Lane t18 run 36, part (b): how far a parser by the CommonMark rules (with GFM's tables, struck text and
// tasks) stands from what markdown_frames_probe.out shows for each text. The parser is `micromark`, which
// stands in the original's own packages; it is asked where each construct starts and ends.
//   blocks   code, quote, rule and table of the text: [kind, start], against the lexer's tokens
//   marks    in each part the worker was asked about: emphasis, strong, struck, inline code, link label,
//            address in angle brackets (start, end), heading (level, start), list item, nested quote (start)
//   shown    what such a parser gives as other text than the original shows: a backslash before a mark, an
//            entity the original does not know, the number signs that close a heading
// One line for each text, `same` when nothing differs. Writes lanes/t18/markdown_rules_probe.out.
// Run (repository root): HOME=$PWD/lanes/t18/scratch/home ./x js lanes/t18/markdown_rules_probe.ts
import "./home_guard.ts";
import { readFileSync, writeFileSync } from "node:fs";
import { TUI } from "./react_probe.ts";
type Any = any;
const modules = `${TUI}/../../../../node_modules`;
const { fromMarkdown } = await import(`${modules}/mdast-util-from-markdown/index.js`);
const { gfmTable } = await import(`${modules}/micromark-extension-gfm-table/index.js`);
const { gfmStrikethrough } = await import(`${modules}/micromark-extension-gfm-strikethrough/index.js`);
const { gfmTaskListItem } = await import(`${modules}/micromark-extension-gfm-task-list-item/index.js`);
const { gfmTableFromMarkdown } = await import(`${modules}/mdast-util-gfm-table/index.js`);
const { gfmStrikethroughFromMarkdown } = await import(`${modules}/mdast-util-gfm-strikethrough/index.js`);
const { gfmTaskListItemFromMarkdown } = await import(`${modules}/mdast-util-gfm-task-list-item/index.js`);
const parse = (text: string): Any => fromMarkdown(text, {
  extensions: [gfmTable(), gfmStrikethrough(), gfmTaskListItem()],
  mdastExtensions: [gfmTableFromMarkdown(), gfmStrikethroughFromMarkdown(), gfmTaskListItemFromMarkdown()],
});

const from = (node: Any): number => node.position.start.offset;
const to = (node: Any): number => node.position.end.offset;
const walk = (node: Any, see: (node: Any) => void) => { see(node); for (const child of node.children ?? []) walk(child, see); };
const separate: Record<string, string> = { code: "code", blockquote: "blockquote", thematicBreak: "hr", table: "table" };
const plain: Record<string, string> = { emphasis: "emphasis", strong: "strong", delete: "struck", inlineCode: "code" };
const groups: Record<string, string> = { "markup.italic": "emphasis", "markup.strong": "strong", "markup.strikethrough": "struck", "markup.raw": "code" };
const isLink = /^(link|linkReference|image|imageReference)$/;

const byRules = (text: string): string[] => {
  const marks: string[] = [];
  walk(parse(text), (node) => {
    if (plain[node.type]) marks.push(`${plain[node.type]} ${from(node)}-${to(node)}`);
    else if (node.type === "heading") marks.push(`heading${node.depth} ${from(node)}`);
    else if (node.type === "listItem") marks.push(`item ${from(node)}`);
    else if (node.type === "blockquote") marks.push(`quote ${from(node)}`);
    else if (isLink.test(node.type) && text[from(node)] === "<") marks.push(`address ${from(node)}-${to(node)}`);
    else if (isLink.test(node.type)) {
      const start = from(node) + (node.type.startsWith("image") ? 2 : 1);
      marks.push(`link ${start}`);
    }
  });
  return marks;
};
const byWorker = (text: string, highlights: Any[]): string[] => {
  const marks: string[] = [];
  const struck = highlights.filter(([, , group]) => group === "markup.strikethrough");
  for (const [start, end, group] of highlights) {
    // Two tildes on each side are one struck text in another for the worker; the outer one counts.
    if (group === "markup.strikethrough" && struck.some(([a, b]) => a === start - 1 && b === end + 1)) continue;
    if (groups[group]) marks.push(`${groups[group]} ${start}-${end}`);
    else if (/^markup\.heading\.\d$/.test(group) && !/^(=+|-+)\s*$/.test(text.slice(start, end))) marks.push(`heading${group.at(-1)} ${start}`);
    else if (group === "markup.list") marks.push(`item ${start}`);
    else if (group === "markup.quote") marks.push(`quote ${start}`);
    else if (group === "markup.link.url" && text[start] === "<") marks.push(`address ${start}-${end}`);
    else if (group === "markup.link.label" && text[start - 1] === "[") marks.push(`link ${start}`);
  }
  return marks;
};
const apart = (rules: string[], shown: string[]) => ({
  rules: rules.filter((one) => !shown.includes(one)), original: shown.filter((one) => !rules.includes(one)),
});

const lines: string[] = [];
const ascii = (text: string) => text.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, "0")}`);
const counts = { blocks: 0, marks: 0, shown: 0, any: 0 };
const texts = readFileSync(`${import.meta.dir}/markdown_frames_probe.out`, "utf8").split("\n")
  .filter((line) => line.startsWith("text\t")).map((line) => JSON.parse(line.slice(5)));
for (const { key, text, elements, asked } of texts) {
  const rules = parse(text).children.filter((node: Any) => separate[node.type]).map((node: Any) => {
    // The lexer counts the indent of an indented block as its own.
    let start = from(node);
    while (start > 0 && " \t".includes(text[start - 1])) start -= 1;
    return `${separate[node.type]} ${start}`;
  });
  const lexer = elements.flatMap(({ tokens }: Any) => tokens).filter(([kind]: Any) => /^(code|blockquote|hr|table)$/.test(kind)).map(([kind, start]: Any) => `${kind} ${start}`);
  const blocks = apart(rules, lexer);
  const parts = asked.filter((one: Any) => one.filetype === "markdown" && !key.startsWith("code, markdown"));
  const marks = parts.map((one: Any) => apart(byRules(one.content), byWorker(one.content, one.highlights ?? [])));
  const shown = parts.flatMap(({ content }: Any) => [
    .../\\[!-\/:-@[-`{-~]/.test(content) ? ["a backslash"] : [],
    .../&(copy|#65);/.test(content) ? ["an entity"] : [],
    .../^#{1,6} .* #+ *$/m.test(content) ? ["closing number signs"] : [],
  ]);
  const wrong = {
    blocks: blocks.rules.length + blocks.original.length > 0,
    marks: marks.some((one: Any) => one.rules.length + one.original.length > 0),
    shown: shown.length > 0,
  };
  for (const name of ["blocks", "marks", "shown"] as const) if (wrong[name]) counts[name] += 1;
  const any = wrong.blocks || wrong.marks || wrong.shown;
  if (any) counts.any += 1;
  lines.push(`${key}\t${ascii(JSON.stringify(any ? { ...(wrong.blocks ? { blocks } : {}), ...(wrong.marks ? { marks } : {}), ...(wrong.shown ? { shown } : {}) } : "same"))}`);
}
writeFileSync(`${import.meta.dir}/markdown_rules_probe.out`, `${lines.join("\n")}\n`);
console.log(`markdown_rules_probe: ${texts.length} texts, differ ${counts.any}: blocks ${counts.blocks}, marks ${counts.marks}, shown text ${counts.shown}`);

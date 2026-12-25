// Rows of the original for subagents/subagentMarkdown.ts: a list of MCP servers that are names, in
// the text of the original's writer and with each name in double quotes, read by both of the
// original's readers. node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_names_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_names_probe.mjs record
//
// Every name is invented and no file of an agent is opened. A number that is not finite stands in a
// row as the text `@Infinity@`, `@-Infinity@` or `@NaN@`.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./subagent_markdown_names_probe.out", import.meta.url));
const taken = existsSync(out);
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const { parseSubagentMarkdown, serializeSubagentMarkdown } = await import(`${PACKAGES}/services/src/subagents/subagentMarkdown.ts`);
const { parseAgentFrontmatter, splitMarkdownFrontmatter } = await import(`${PACKAGES}/shared/src/subagent-profile-frontmatter.ts`);
const rows = [{ kind: "meta", node: process.version }];

const both = (content) => ({
  settings: parseSubagentMarkdown({ content, path: "/invented/audit.md", scope: "user" }).agent?.mcpServers ?? null,
  runtime: parseAgentFrontmatter(splitMarkdownFrontmatter(content).frontmatter ?? "").values.mcpServers ?? null,
});
const LAST = "  - z\n";
for (const name of [
  "files", "a b", "a:b", "a: b", "a#b", "a #b", "@a", "*", "a*", "12", "1.5", "1e3", "1e400", "true", "null", "~", "yes", "",
  ".inf", "-.inf", "+.inf", ".Inf", ".INF", ".iNf", ".nan", ".NaN", ".NAN", ".info", ".5", "5.", "1.e3", "0x10", "0xg", "0o17", "0o8", "017", "1_000", "2026-12-25", ".", "..", "a\"b", "a\\b",
]) {
  const text = serializeSubagentMarkdown({ name: "audit", description: "audits", systemPrompt: "Body", mcpServers: [name, "z"] });
  const start = text.indexOf("mcpServers:\n") + "mcpServers:\n".length;
  const line = text.slice(start, text.indexOf(LAST, start));
  const quoted = `${text.slice(0, start)}  - ${JSON.stringify(name)}\n${text.slice(start + line.length)}`;
  rows.push({ kind: "name", name, line, original: both(text), quoted: both(quoted) });
}

const token = (_, value) => (typeof value === "number" && !Number.isFinite(value) ? `@${value}@` : value);
const lines = rows.map((row) => JSON.stringify(row, token));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\/|[\u007f-\uffff]/.test(line)).length;
const back = (form, reader) => rows.filter((row) => JSON.stringify(row[form]?.[reader], token) === JSON.stringify([row.name, "z"])).length;
const summary = `rows ${rows.length}, read back: original's text settings ${back("original", "settings")} runtime ${back("original", "runtime")}, quoted settings ${back("quoted", "settings")} runtime ${back("quoted", "runtime")}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  console.log(lines[1]);
  console.log(JSON.stringify(rows.find(({ name }) => name === ".inf"), token));
  console.log(summary);
} else if (process.argv[2] === "record") {
  if (taken || leaks > 0) {
    console.log(`not written: exists ${taken}, leaks ${leaks}`);
    process.exitCode = 1;
  } else {
    writeFileSync(out, `${lines.join("\n")}\n`);
    console.log(summary);
  }
}

// Rows of the original for subagents/subagentMarkdown.ts: a number of an MCP server's entry that is
// not finite. node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_numbers_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_numbers_probe.mjs record
//
// Every text and path is invented and no file of an agent is opened. A number that is not finite
// stands in a row as the text `@Infinity@`, `@-Infinity@` or `@NaN@`.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./subagent_markdown_numbers_probe.out", import.meta.url));
const taken = existsSync(out);
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { parseSubagentMarkdown, serializeSubagentMarkdown } = await import(`${SERVICES}/subagents/subagentMarkdown.ts`);
const rows = [{ kind: "meta", node: process.version }];
const path = "/invented/audit.md";

const notFinite = (value) => typeof value === "number" && !Number.isFinite(value);
// The place of the first number that is not finite, in the order of the value.
const place = (value, at) => {
  if (notFinite(value)) return at;
  if (typeof value !== "object" || value === null) return null;
  for (const [key, item] of Object.entries(value)) {
    const step = Array.isArray(value) ? `[${key}]` : /^[A-Za-z0-9_-]+$/.test(key) ? `.${key}` : `[${JSON.stringify(key)}]`;
    const found = place(item, at + step);
    if (found !== null) return found;
  }
  return null;
};
const read = (content) => parseSubagentMarkdown({ content, path, scope: "user" });
// `number`: a text, its answer, the place in the servers, the text the writer makes of the answer
// and the place in what that text is read as.
const number = (content) => {
  const answer = read(content);
  const text = answer.agent ? serializeSubagentMarkdown(answer.agent) : null;
  const again = text === null ? null : read(text);
  const servers = (result) => (result?.agent?.mcpServers === undefined ? null : place(result.agent.mcpServers, "mcpServers"));
  rows.push({ kind: "number", content, answer, place: servers(answer), text, againPlace: servers(again) });
};
const HEAD = "name: audit\ndescription: audits";
const file = (text) => number(`---\n${HEAD}\n${text}\n---\nBody`);

// The spellings of a number, and texts that look like one.
for (const value of [
  ".inf", "-.inf", "+.inf", ".Inf", ".INF", ".iNf", ".nan", ".NaN", ".NAN", "-.nan", "1e400", "-1e400", "9".repeat(400), `0x${"f".repeat(300)}`, "1.7976931348623157e308",
  "Infinity", "NaN", "inf", "\".inf\"", "'.nan'", "!!str .inf", "!!float .inf", ".inf # c", "1e308", "1e-400",
]) file(`mcpServers:\n  - files:\n      limit: ${value}`);
// The places.
for (const text of [
  "mcpServers:\n  - .inf", "mcpServers:\n  - a\n  - 1\n  - .nan", "mcpServers: [.inf]", "mcpServers: [a, {b: [1, {c: -.inf}]}]", "mcpServers:\n  - [[.inf]]",
  "mcpServers:\n  - \"a b\": .inf", "mcpServers:\n  - \"\": .inf", "mcpServers:\n  - \"a\\\"b\\nc\": .inf", "mcpServers:\n  - a.b: .inf", "mcpServers:\n  - \\u00e9: 1\n    \u00e9: .inf", "mcpServers:\n  - 12: .inf",
  "mcpServers:\n  - first: .nan\n    second: .inf", "mcpServers:\n  - a: 1\n  - b: null\n    c: .inf", "mcpServers:\n  - a: null", "mcpServers:\n  - a:",
]) file(text);
// As a key.
for (const text of ["mcpServers:\n  - .inf: a", "mcpServers:\n  - -.inf: a", "mcpServers:\n  - a: {.nan: b}", "mcpServers:\n  - 1e400: a", "mcpServers:\n  - .inf: .inf", "mcpServers:\n  - ? [.inf]\n    : a", "mcpServers:\n  - ? &k .inf\n    : *k"]) file(text);
// By an alias.
for (const text of [
  "unknown: &x .inf\nmcpServers:\n  - a: *x", "mcpServers:\n  - a: &x .inf\n  - b: *x", "unknown: &s [.inf]\nmcpServers: *s", "unknown: &x .inf\nother: &x 1\nmcpServers:\n  - a: *x", "unknown: &x 1\nother: &x .inf\nmcpServers:\n  - a: *x", "unknown: &x {a: {b: .nan}}\nmcpServers:\n  - files: *x",
]) file(text);
// Outside of the servers.
for (const text of ["unknown: .inf", "unknown: .inf\nmcpServers:\n  - a: 1", "mcpServers: .inf", "maxTurns: .inf", "mcpServers: {a: .inf}", "mcpServers: {\"a\": 1e400}"]) file(text);
// The loose rule alone, for YAML refuses the line of the tools.
for (const text of [
  "- {\"a\": 1e400}", "- {\"a\": -1e400}", "- {\"a\": {\"b c\": [1, 1e400]}}", "- {\"a\": 1.7976931348623157e308}", "- {\"a\": 1e400, \"a\": 1}", "- {\"a\": 1, \"a\": 1e400}", `- ${"9".repeat(400)}`, "- 12\n  - b\n  - {\"a\": 1e400} # c", "- .inf", "- {a: .inf}", "- {\"a\": \"1e400\"}", "- 1e400",
]) file(`mcpServers:\n  ${text}\ntools: *`);
for (const text of [`mcpServers: [${"9".repeat(400)}]\ntools: *`, "mcpServers:\n  - {\"a\": 1e400}\nmcpServers:\n  - b", "mcpServers:\n  - {\"a\": 1e400}\nmcpServers: a"]) file(text);
// Beside a member that is missing.
number("---\nname: audit\nmcpServers:\n  - a: .inf\n---\nBody");
number("---\ndescription: audits\nmcpServers:\n  - a: .inf\n---\nBody");

const token = (_, value) => (notFinite(value) ? `@${value}@` : value);
const ascii = (value) => JSON.stringify(value, token).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const placed = rows.filter((row) => typeof row.place === "string").length;
const again = rows.filter((row) => typeof row.againPlace === "string").length;
const refused = rows.filter(({ answer }) => answer?.diagnostic).length;
const summary = `rows ${rows.length}, with a place ${placed}, read back with a place ${again}, refused by the original ${refused}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const row of [rows[1], rows.find(({ content }) => content?.endsWith("- {\"a\": 1e400}\ntools: *\n---\nBody"))]) {
    console.log(ascii({ servers: row.answer.agent?.mcpServers, place: row.place, text: row.text, againPlace: row.againPlace }));
  }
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

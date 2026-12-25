// Rows of the original for subagents/subagentMarkdown.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_probe.mjs record
//
// Every text and path is invented and no file of an agent is opened.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./subagent_markdown_probe.out", import.meta.url));
const taken = existsSync(out);
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { parseSubagentMarkdown, serializeSubagentMarkdown } = await import(`${SERVICES}/subagents/subagentMarkdown.ts`);
const rows = [{ kind: "meta", node: process.version }];
const path = "/invented/audit.md";

// `parse`: a whole text, and the answer.
const parse = (content, scope = "user") => rows.push({ kind: "parse", content, scope, answer: parseSubagentMarkdown({ content, path, scope }) });
const HEAD = "name: audit\ndescription: audits";
for (const scope of ["built-in", "user", "workspace"]) parse(`---\n${HEAD}\n---\nBody`, scope);
for (const content of [
  "", "Body", "---", "---\n---\nBody", "---\n\n---\nBody", `---\n${HEAD}\nBody`, `--- \n${HEAD}\n --- \nBody`,
  `----\n${HEAD}\n---\nBody`, `\ufeff---\r\nname: audit\r\ndescription: audits\r\n---\r\n\r\n Body \r\n---\r\nmore\r\n`,
  `\n---\n${HEAD}\n---\n`, `---\n${HEAD}\n---`, `---\n${HEAD}\n---\n\u00a0\ufeff Body \u2028`, `---\rname: audit\r---\n`,
  "---\nname: audit\n---\nBody", "---\ndescription: audits\n---\nBody", "---\nname: 12\ndescription: audits\n---\n",
  "---\nname: true\ndescription: audits\n---\n", "---\nname: \"12\"\ndescription: 'audits it'\n---\n",
  "---\nname: \"\"\ndescription: audits\n---\n", "---\nname: \"  a b \"\ndescription: \"one\\ntwo\\\\nthree \\\"four\\\"\"\n---\n",
  "---\nname: \"\ndescription: audits\n---\n", "---\nname: audit # a comment\ndescription: \"a # b\" # c\n---\n",
  "---\nname: a#b\ndescription: it's # not a comment\n---\n", "---\nname: audit\ndescription: >-\n  folded\n  text\n---\n",
  "---\nname: audit\ndescription: |\n  kept\n---\n", "---\nname: audit\ndescription:\n  - a list\n---\n",
  "---\nname: audit\ndescription: [a, b]\n---\n", "---\nname: audit\ndescription: {a: b}\n---\n",
  "---\nname: audit\ndescription: {\"a\": 1}\n---\n", "---\nname: audit\ndescription: a: b: c\n---\n",
  "---\n\"name\": audit\ndescription: audits\n---\n", "---\n name: audit\ndescription: audits\n---\n",
  "---\nname : audit\ndescription:audits\n---\n", "---\nname: first\nname: second\ndescription: audits\n---\n",
  "---\n# a comment\n\nname: audit\n  # another\ndescription: audits\n---\n", "---\n{name: audit, description: audits}\n---\n",
  "---\n- name\n---\n", "---\nname: audit\ndescription: a\u2028b\n---\n", "---\nname: \u00a0audit\u3000\ndescription: \u00e9\u4e2d\n---\n",
  "---\nname: null\ndescription: ~\n---\n", "---\nname: ]\ndescription: [\n---\n",
]) parse(content);
// The case of the original's own test, and other selections.
for (const value of ["null", "{}", "false"]) parse(`---\nname: audit\ndescription: audit\nmodelSelection: ${value}\nmodel: personal:p/m\nthoughtLevel: high\n---\nAudit`);
for (const text of [
  "model: inherit", "model: p/m", "model: p/m\nthoughtLevel: \"\"", "model: custom:cA:m", "model: 12", "model: p", "model:\nthoughtLevel: high", "thoughtLevel: high",
  "color: red", "color: Red", "color: \" cyan \"", "color: black", "color: [red]", "color: purple # c",
  "permissionMode: acceptEdits", "permissionMode: auto", "permissionMode: bypassPermissions", "permissionMode: default", "permissionMode: dontAsk", "permissionMode: plan", "permissionMode: Plan", "permissionMode: ask",
  "maxTurns: 5", "maxTurns: 0", "maxTurns: 007", "maxTurns: -5", "maxTurns: 5.0", "maxTurns: \"5\"", "maxTurns: \"0\"", "maxTurns: \" 5\"", "maxTurns: 1e3", "maxTurns: 9007199254740993", "maxTurns: 18446744073709551615", "maxTurns: 99999999999999999999", `maxTurns: ${"9".repeat(400)}`, `maxTurns: "${"9".repeat(30)}"`, "maxTurns: 5 # c", "maxTurns:",
  "background: true", "background: false", "background: TRUE", "background: \"False\"", "background: yes", "background: 1", "background: \" true\"", "background:",
  "injectAgentsMd: true", "injectAgentsMd: false", "injectAgentsMd: \"true\"", "injectAgentsMd: no",
  "tools: Read", "tools: Read, Write  Edit", "tools: Bash(git add:*, b), Read", "tools: Bash(a (b) c) Read", "tools: ) a ( b , c", "tools: [Read, \"Bash(a, b)\", 'c,d', 12, true]", "tools: [Bash(a, b), c]", "tools: []", "tools: [ , ]", "tools: \"*\"", "tools: *",
  "tools:\n  - Read\n  - \"Bash(a: b)\"\n  - 12\n  - true\n  - ' '\n  - a # c", "tools:\n- Read\n-\n- Write", "tools:\n  - Read\n\n  # c\n  - Write\nskills:\n  - a", "tools:\n  - [a, b]\n  - {\"a\": 1}", "tools:", "tools: 12", "tools: true", "tools: {\"a\": 1}", "tools: \u00a0a\u3000b", "tools: ,", "tools: a\\ b",
  "disallowedTools: Read Write", "disallowedTools:\n  - Read", "disallowedTools: []",
  "skills: a, b c", "skills: a(b, c)", "skills: [a, b c, '']", "skills:\n  - a b\n  - c", "skills: ,,", "skills: 12", "skills: [\"it's\", b]", "skills: ['a\\'b', c]", "skills: [a #b, c]",
  "mcpServers: [a, b]", "mcpServers:\n  - a\n  - b", "mcpServers: a", "mcpServers: {\"a\": 1}", "mcpServers:", "mcpServers: []",
  "mcpServers:\n  - files:\n      command: run\n      args: [\"-y\", 1, 1.5, null, true]\n      env:\n        MODE: \"on\"\n  - plain", "mcpServers:\n  - {a: 1}\n  - 12\n  - ~\n  - 0x10\n  - 1e400", "mcpServers:\n  - 18446744073709551616\n  - 9007199254740993\n  - 2026-12-25\n  - 1.0",
  "mcpServers:\n  - a: *none", "mcpServers:\n  - a: 1\ntools: *", "mcpServers:\n  - a: &x {b: 1}\n  - c: *x", "mcpServers:\n  - a: 1\nname: again", "mcpServers:\n\t- a", "unknown: value\nmcp-servers: [a]",
]) parse(`---\n${HEAD}\n${text}\n---\nBody`);

// `write`: a config, and the text; `round`: what the text is read as, and the text of that.
const base = { name: "audit", description: "audits", systemPrompt: "Body" };
const read = (content) => parseSubagentMarkdown({ content, path, scope: "user" });
const write = (config) => {
  const text = serializeSubagentMarkdown(config);
  const again = read(text);
  rows.push({ kind: "write", config, text });
  rows.push({ kind: "round", text, answer: again, again: again.agent ? serializeSubagentMarkdown(again.agent) : null });
};
write(base);
write({ ...base, systemPrompt: "" });
write({ ...base, systemPrompt: "  \n one\n\n two \n " });
write({ ...base, systemPrompt: "\ufeff\u00a0a\u2028" });
write({ ...base, systemPrompt: "one\n---\ntwo" });
write({ ...base, name: "a \"b\" \\c", description: "one\ntwo\r\nthree \\n four\ttab" });
write({ ...base, name: "", description: "" });
write({ ...base, name: "\u4e2d", description: "it's # x" });
write({ ...base, color: "red", modelSelection: { providerId: "p", modelId: "m" }, tools: ["Read", "Bash(git add:*)"], disallowedTools: ["Write"], skills: ["a", "b c"], permissionMode: "dontAsk", maxTurns: 5, background: true, injectAgentsMd: false, mcpServers: ["files"] });
write({ ...base, modelSelection: { providerId: "p", modelId: "m", options: { reasoningLevel: "high" } }, background: false, injectAgentsMd: true });
write({ ...base, modelSelection: { providerId: "a/b", modelId: "m", options: {} }, maxTurns: 0 });
write({ ...base, modelSelection: { providerId: "custom:p", modelId: "m$n", options: { reasoningLevel: "" } }, maxTurns: 9007199254740991 });
write({ ...base, tools: [], disallowedTools: [], skills: [], mcpServers: [] });
for (const value of [
  "", " a", "a ", "*", "a*", "@a", "a@b", "?a", ":a", "a:b", "a: b", "a:\tb", "a:", ",a", "a,b", "[a]", "{a}", "&a", "!a", "|a", ">a", "'a'", "\"a\"", "%a", "`a", "-a", "a-b", "/a", ".a", "_a", "a#b", "a (b)", "a(b)", "(a)", "a+b", "a=b", "a\\b",
  "true", "False", "NULL", "~", "nul", "fal\u017fe", "12", "-1", "+1.5", ".5", "1.", "1e3", "1.5E-3", "0x10", "1_000", "1 2", "yes", "a\u00a0b", "a\tb", "a\nb", "a\rb", "a\r\nb", "a\n- b", "a\n---\nb", "a\u2028b", "\u00e9", "a\u4e2d",
]) write({ ...base, skills: [value, "z"] });
for (const mcpServers of [
  ["a", "b: c"], [{ files: { command: "run", args: ["-y", "a b", "12", ""], env: { MODE: "on", TOKEN_NAME: "x: y" } } }, "plain"],
  [{}], [[]], [null, 1, 1.5, true, "12"], [{ a: "one\ntwo\n" }, { b: "x".repeat(200) }, { c: `${"word ".repeat(40)}end` }], [{ a: [{ b: [1, [2]] }], "c d": null, "": "e" }], [{ a: "# b", b: "- c", c: "*d", d: "~", e: "yes", f: " g " }],
]) write({ ...base, mcpServers });

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const counts = Object.entries(Object.groupBy(rows, ({ kind }) => kind)).map(([kind, group]) => `${group.length} ${kind}`).join(", ");
const both = rows.filter(({ answer }) => answer && Number("agent" in answer) + Number("diagnostic" in answer) !== 1).length;
const summary = `rows ${rows.length} (${counts}), leaks ${leaks}, answers that are not one of the two ${both}`;
if (process.argv[2] === "small") {
  const newline = rows.findIndex(({ kind, config }) => kind === "write" && config.skills?.[0] === "a\nb");
  for (const row of [rows[1], rows.find(({ answer }) => answer?.diagnostic), rows[newline], rows[newline + 1]]) console.log(ascii(row));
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

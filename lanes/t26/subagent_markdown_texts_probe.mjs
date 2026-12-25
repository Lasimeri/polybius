// Which texts of a value the ORIGINAL'S readers of an agent's Markdown read back to that value:
// the settings' reader (services/src/subagents/subagentMarkdown.ts) and the command line's
// (shared/src/subagent-profile-frontmatter.ts).
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_texts_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/subagent_markdown_texts_probe.mjs record
//
// Every text and path is invented and no file of an agent is opened.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./subagent_markdown_texts_probe.out", import.meta.url));
const taken = existsSync(out);
const PACKAGES = "/path/to/polybius-dev/ref/ZCodium-build/packages";
const { parseSubagentMarkdown, serializeSubagentMarkdown } = await import(`${PACKAGES}/services/src/subagents/subagentMarkdown.ts`);
const { parseAgentFrontmatter, splitMarkdownFrontmatter } = await import(`${PACKAGES}/shared/src/subagent-profile-frontmatter.ts`);
const rows = [{ kind: "meta", node: process.version }];

const between = (text, start, end) => text.slice(text.indexOf(start) + start.length, text.lastIndexOf(end));
// The text that the original writes for the value.
const originals = {
  name: (name) => between(serializeSubagentMarkdown({ name, description: "DD", systemPrompt: "" }), "name: ", "\ndescription: \"DD\""),
  description: (description) => between(serializeSubagentMarkdown({ name: "NN", description, systemPrompt: "", skills: ["zz"] }), "description: ", "\nskills:\n  - zz"),
  skills: (skill) => between(serializeSubagentMarkdown({ name: "NN", description: "DD", systemPrompt: "", skills: [skill, "zz"] }), "skills:\n  - ", "\n  - zz"),
};
// A whole file around a text; the server behind it shows whether the YAML half still reads.
const documents = {
  name: (text, key = "name") => `${key}: ${text}\ndescription: "DD"`,
  description: (text, key = "description") => `name: "NN"\n${key}: ${text}`,
  skills: (text, key = "skills") => `name: "NN"\ndescription: "DD"\n${key}:\n  - ${text}\n  - zz`,
};
const values = [
  "plain", "say \"hi\"", "\"hi\"", "\"", "it's", "'hi'", "'", "it's \"hi\"", "\"a\" 'b'", "'a' \"b\"", "a\\b", "C:\\new", "a\\", "\\", "\\\"", "a\\\"b", "a\\'b",
  "a \"b\" # c", "it's # c", "\"it's\" # c", "a: \"b\"", "a: it's \"b\"", "# \"a\"", "- \"a\"", "[\"a\"]", "{\"a\": 1}", "[a\\b]", "*\"a\"", "a \"b\":", "@\"a\"", "`\"a\"`", "%\"a\"", "&a \"b\"", "!\"a\"", "| \"a\"", "> \"a\"", "? \"a\"", ", \"a\"", "a, \"b\"",
  "a\nb", "say \"hi\"\nthen", "it's\n\"b\"", "a\n---\nb", "a\n", "a\rb", "a\r\nb", "a\\nb", "a\\n\nb", "a\tb \"c\"", "a\u2028\"b\"", "\u00e9 \"\u4e2d\"", " \"a\"", "\"a\" ", "",
];
for (const field of ["name", "description", "skills"]) {
  for (const value of values) {
    const line = field === "description" ? value.replace(/\n/g, "\\n") : value;
    const original = originals[field](value);
    const forms = { original, single: `'${line}'`, plain: line, double: `"${line}"`, "quoted-key": `"${value.replace(/\\/g, "\\\\").replace(/"/g, "\\\"").replace(/\n/g, "\\n").replace(/\r/g, "\\r")}"` };
    for (const [form, text] of Object.entries(forms)) {
      const front = documents[field](text, form === "quoted-key" ? `"${field}"` : field);
      const content = `---\n${front}\nmcpServers:\n  - a: 1\n---\n\nBody\n`;
      const { agent } = parseSubagentMarkdown({ content, path: "/invented/audit.md", scope: "user" });
      const whole = agent !== undefined && agent.systemPrompt === "Body" && JSON.stringify(agent.mcpServers) === "[{\"a\":1}]";
      let read = agent?.[field] ?? null;
      let runtime = parseAgentFrontmatter(splitMarkdownFrontmatter(content).frontmatter ?? "").values[field] ?? null;
      if (field === "skills") {
        read = read?.length === 2 && read[1] === "zz" ? read[0] : null;
        runtime = Array.isArray(runtime) && runtime.length === 2 && runtime[1] === "zz" ? runtime[0] : null;
      }
      rows.push({ kind: "text", field, value, form, text, read, whole, runtime });
    }
  }
}

const ascii = (value) => JSON.stringify(value).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
const lines = rows.map(ascii);
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\//.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const row of rows.filter(({ value, field }) => value === "say \"hi\"" && field === "description")) console.log(ascii(row));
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

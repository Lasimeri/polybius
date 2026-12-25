// Lane t18, step 4: how the ORIGINAL's host, under node, words a module that is not there, as the model's code
// sees it when it catches the error: `require`, `require.resolve`, `import()` and `importModule` of a package, of
// a part of a package, of a scoped package, of a `node:` name and of a file. `uncaught` rows let the error go:
// the answer that the client receives.
// The original pins node 24.14.0; that version is NOT measured. No path in a row (SCRATCH, ORIGINAL, PROJECT).
//
// Run: HOME=$PWD/lanes/t18/scratch/home /usr/bin/node lanes/t18/node_repl_missing_module_probe.mjs one|record|more|more-record
import { writeFileSync } from "node:fs";
import { asLine, guard } from "./browser_script.mjs";
import { originalHost } from "./node_repl_host_client.mjs";

const { here } = guard("node_repl_missing_module_probe");
const { call, masked, hostVersion, scratch } = await originalHost("node_repl_missing_module");
const FIELDS = `JSON.stringify({ name: e.name, code: e.code, constructor: e.constructor.name, is_an_error: e instanceof Error, keys: Object.keys(e), text: String(e), message: e.message, require_stack: e.requireStack })`;
const ways = {
  require: (name) => `require(${name})`,
  resolve: (name) => `require.resolve(${name})`,
  import: (name) => `await import(${name})`,
  import_module: (name) => `await importModule(${name})`,
};
const specifiers = ["no-such-package", "no-such-package/part", "@no-such/package", "@no-such/package/part", "node:no-such", "./no-such.js"];
const codes = [];
for (const [way, made] of Object.entries(ways))
  for (const specifier of specifiers) {
    const act = made(JSON.stringify(specifier));
    codes.push({ kind: "caught", way, specifier, code: `try { ${act}; return "found"; } catch (e) { return ${FIELDS}; }` });
    if (way !== "import_module") codes.push({ kind: "uncaught", way, specifier, code: `${act}; return "found";` });
  }
const mode = process.argv[2];
if (mode.startsWith("more")) {
  // Beside the first record: the value of `url`, and a module that is missing inside a file that is there.
  codes.length = 0;
  writeFileSync(`${scratch}/asks_for_a_missing_one.cjs`, 'require("no-such-inner");\n');
  writeFileSync(`${scratch}/asks_for_a_missing_one.mjs`, 'import "no-such-inner";\n');
  const fields = FIELDS.replace("message:", "url: e.url, message:");
  const more = [["import", "./no-such.js"], ["import", "../no such.js"], ["require", "./asks_for_a_missing_one.cjs"], ["import", "./asks_for_a_missing_one.cjs"], ["import", "./asks_for_a_missing_one.mjs"]];
  for (const [way, specifier] of more) {
    const act = ways[way](JSON.stringify(specifier));
    codes.push({ kind: "caught", way, specifier, code: `try { ${act}; return "found"; } catch (e) { return ${fields}; }` });
  }
}
const rows = [];
for (const { kind, way, specifier, code } of codes) {
  const small = kind === "caught" && way !== "import_module" && /^(?:no-such-package|node:no-such)$/.test(specifier);
  if (mode === "one" && !small) continue;
  const { answer, stderr } = await call(code);
  const text = answer.result?.content?.[0]?.text;
  const facts = { runtime: "node", runtime_version: process.versions.node, host_version: hostVersion, not_measured: "node 24.14.0" };
  const seen = kind === "caught" && text?.startsWith("=> {") ? { seen: JSON.parse(text.slice(3)) } : { answer };
  rows.push(masked(asLine({ kind, way, specifier, code, ...seen, ...(stderr ? { stderr } : {}), ...facts })));
}
if (mode === "record" || mode === "more-record") {
  writeFileSync(`${here}/node_repl_missing_module_${mode === "record" ? "" : "more_"}probe.out`, `${rows.join("\n")}\n`);
  console.log(`${rows.length} rows written`);
} else {
  for (const row of rows) {
    const { way, specifier, seen, answer } = JSON.parse(row);
    console.log(asLine([way, specifier, seen ?? answer]).slice(0, 520));
  }
}
process.exit(0);

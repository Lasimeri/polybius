// Rows of the original for zcode-agent/zcodeStdioTapDevConfig.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/stdio_tap_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/stdio_tap_probe.mjs record
//
// No file is read or written but this script's own record: doubles stand in the places of node:fs and
// of the function that answers the app's directory, which is the invented /app. The script stops
// before its first case when a double was not taken. The clock stands at one time.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./stdio_tap_probe.out", import.meta.url));
const taken = existsSync(out);

let calls = [];
let file = null; // null: missing; an Error: the read fails; else the bytes
let fail = null;
const refuse = (code) => {
  throw Object.assign(new Error("invented"), { code });
};
globalThis.tapDoubles = {
  existsSync: (path) => (calls.push(["exists", path]), file !== null),
  readFileSync: (path, encoding) => {
    calls.push(["read", path, encoding]);
    if (file instanceof Error) throw file;
    return file.toString(encoding);
  },
  mkdirSync: (path, options) => {
    calls.push(["mkdir", path, options]);
    if (fail === "mkdir") refuse("EACCES");
  },
  writeFileSync: (path, text) => {
    calls.push(["write", path, text]);
    if (fail === "write") refuse("ENOSPC");
    file = Buffer.from(text, "utf8");
  },
  getAppConfigDir: () => "/app",
};
const doubled = new Set();
const module = (names) => `data:text/javascript,${names.map((name) => `export const ${name} = globalThis.tapDoubles.${name};`).join("")}`;
const doubles = { "node:fs": ["existsSync", "mkdirSync", "readFileSync", "writeFileSync"], "#src/paths.js": ["getAppConfigDir"] };
registerHooks({
  resolve: (specifier, context, next) => {
    if (!doubles[specifier] || !context.parentURL?.endsWith("/zcodeStdioTapDevConfig.ts")) return next(specifier, context);
    doubled.add(specifier);
    return { url: module(doubles[specifier]), format: "module", shortCircuit: true };
  },
});
const original = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/zcode-agent/zcodeStdioTapDevConfig.ts");
if (doubled.size !== 2) throw new Error("a double was not taken");

const Real = Date;
globalThis.Date = class extends Real {
  constructor() {
    super(1767225600123);
  }
};
const rows = [{ kind: "meta", node: process.version }];
const environments = {
  development: { ZCODE_RUNTIME_ENV: "development" },
  production: { ZCODE_RUNTIME_ENV: "production" },
  test: { ZCODE_RUNTIME_ENV: "test" },
  "node-env-alone": { NODE_ENV: "development" },
  empty: {},
};
const under = (env) => {
  delete process.env.ZCODE_RUNTIME_ENV;
  delete process.env.NODE_ENV;
  Object.assign(process.env, environments[env]);
};
const attempt = (work) => {
  calls = [];
  try {
    return { answer: work(), calls };
  } catch (error) {
    return { error: error.code ?? error.name, calls };
  }
};

for (const env of Object.keys(environments)) {
  under(env);
  rows.push({ kind: "visible", env, variables: environments[env], answer: original.isZCodeStdioTapDevVisible() });
}
rows.push({ kind: "paths", dir: original.getZCodeStdioTapDevDir(), logDir: original.getZCodeStdioTapDevLogDir(), statePath: original.getZCodeStdioTapDevStatePath() });

const texts = {
  on: '{"enabled":true}',
  off: '{"enabled":false}',
  "text-true": '{"enabled":"true"}',
  one: '{"enabled":1}',
  null: '{"enabled":null}',
  "no-member": "{}",
  "other-case": '{"Enabled":true}',
  "twice-last-on": '{"enabled":false,"enabled":true}',
  "twice-last-off": '{"enabled":true,"enabled":false}',
  "with-others": '{"updatedAt":7,"enabled":true,"more":[1]}',
  "proto-member": '{"__proto__":{"enabled":true}}',
  "in-list": '[{"enabled":true}]',
  "bare-true": "true",
  "bare-null": "null",
  "bare-text": '"enabled"',
  empty: "",
  "no-json": "enabled",
  "trailing-comma": '{"enabled":true,}',
  comment: '{"enabled":true}//',
  spaces: ' \r\n\t{"enabled" : true}\n',
  "other-space": '\u00a0{"enabled":true}',
  "byte-order-mark": '\ufeff{"enabled":true}',
};
const files = Object.entries(texts).map(([name, text]) => [name, Buffer.from(text, "utf8")]);
files.push(["broken-utf8", Buffer.from([...Buffer.from('{"enabled":true,"x":"'), 0xff, ...Buffer.from('"}')])]);
files.push(["missing", null]);
files.push(["unreadable", Object.assign(new Error("invented"), { code: "EACCES" })]);
for (const env of ["development", "production"]) {
  under(env);
  for (const [name, content] of files) {
    file = content;
    const hex = Buffer.isBuffer(content) ? content.toString("hex") : null;
    rows.push({ kind: "read", env, case: name, hex, ...attempt(() => original.readZCodeStdioTapDevState()) });
  }
}
for (const env of Object.keys(environments)) {
  under(env);
  for (const enabled of [true, false]) {
    file = null;
    rows.push({ kind: "set", env, enabled, ...attempt(() => original.setZCodeStdioTapDevEnabled(enabled)) });
  }
}
under("development");
for (fail of ["mkdir", "write"]) {
  file = Buffer.from(texts.on);
  const row = { kind: "set-fails", at: fail, enabled: false, ...attempt(() => original.setZCodeStdioTapDevEnabled(false)) };
  rows.push({ ...row, left: file.toString("utf8") });
}

const lines = rows.map((row) => JSON.stringify(row));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\/|[\u007f-\uffff]/.test(line)).length;
const kinds = {};
for (const row of rows) kinds[row.kind] = (kinds[row.kind] ?? 0) + 1;
const summary = `rows ${rows.length} ${JSON.stringify(kinds)}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const kind of ["visible", "read", "set", "set-fails"]) console.log(lines[rows.findIndex((row) => row.kind === kind)]);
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

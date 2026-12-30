// Rows of the original for startup-storage/index.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/startup_storage_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/startup_storage_probe.mjs record
//
// NO PROGRAM IS STARTED: the original's import of node:child_process is resolved to a double before
// the original is loaded. The double has execFile alone, with node's own promisified form
// (util.promisify.custom), which answers { stdout, stderr } or rejects with the error of the case.
// WHAT THE DOUBLE ANSWERS IS THE PROBE'S CHOICE, the codes and texts of its errors included: the
// rows show what the original asks for and what it does with an answer, not what node does.
// process.env is an invented object while a case runs. Every value is invented. The record refuses
// itself unless the double has taken the call of the plain case, and it is written once.
//
// A member that is undefined is the token @UNDEFINED@ in a row.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

await import("../t23/node_ts_hooks.mjs");

let answerOfTheChild = {};
let calls = [];
const execFileDouble = () => {
  throw new Error("the double is called in its promisified form alone");
};
execFileDouble[promisify.custom] = async (program, args, options) => {
  calls.push({ program, args: [...args], options: { ...options, env: { ...options.env } } });
  if (answerOfTheChild.error) throw answerOfTheChild.error;
  return { stdout: answerOfTheChild.stdout, stderr: answerOfTheChild.stderr ?? "" };
};
globalThis.execFileDouble = execFileDouble;
registerHooks({
  resolve: (specifier, context, next) => specifier === "node:child_process"
    ? { url: "data:text/javascript,export const execFile = globalThis.execFileDouble;", format: "module", shortCircuit: true }
    : next(specifier, context),
});
const { startupStorage } = await import("/path/to/polybius-dev/ref/ZCodium-build/packages/services/src/startup-storage/index.ts");

const PROCESS_ENV = { FROM_PROCESS: "process", SHARED: "process" };
const GOOD = { version: 1, kind: "storage-migrated", applied: ["0020", "0021"], backupSkipped: false };
const COMMAND = { command: "/opt/agent/run", args: ["app-server"] };

const rows = [{ kind: "meta", node: process.version, double: "execFile, promisified form", processEnv: PROCESS_ENV }];
const take = async (kind, name, input, child) => {
  const ownEnv = process.env;
  answerOfTheChild = child;
  calls = [];
  let outcome;
  process.env = { ...PROCESS_ENV };
  try {
    const result = await startupStorage.migrateAgent(input);
    outcome = { ok: true, result, text: JSON.stringify(result) };
  } catch (error) {
    outcome = {
      ok: false,
      message: error.message,
      isTheErrorOfTheChild: error === child.error,
      cause: error.cause?.constructor?.name ?? null,
    };
  } finally {
    process.env = ownEnv;
  }
  const { error, ...given } = child;
  const childRow = error ? { ...given, error: { message: error.message, ...error } } : given;
  rows.push({ kind, name, input, child: childRow, calls, outcome });
};
const good = { stdout: `${JSON.stringify(GOOD)}\n` };
const args = (name, list, more = {}) => take("args", name, { command: { ...COMMAND, args: list, ...more } }, good);
const env = (name, base, own) => take("env", name, { command: { ...COMMAND, env: own }, env: base }, good);
const report = (name, stdout, more = {}) => take("report", name, { command: COMMAND }, { stdout, ...more });
const changed = (more) => JSON.stringify({ ...GOOD, ...more });
const failed = (name, members, output = {}) => {
  const { message, ...rest } = members;
  return take("failed", name, { command: COMMAND }, { ...output, error: Object.assign(new Error(message), rest) });
};

const small = async () => {
  await args("plain", ["/opt/agent/main.js", "app-server", "--stdio"], { cwd: "/work/agent" });
  await env("three-layers", { FROM_BASE: "base", SHARED: "base" }, { FROM_COMMAND: "command", SHARED: "command" });
  await report("unknown-member", changed({ extra: 1 }));
  await failed("exit-1", { message: "invented: exit", code: 1, killed: false, signal: null });
};
const rest = async () => {
  // The cut of the arguments.
  await args("absent", undefined);
  await args("empty", []);
  await args("no-subcommand", ["/opt/agent/main.js", "--stdio"]);
  await args("first", ["app-server", "--stdio"]);
  await args("agent-server", ["/opt/agent/main.js", "agent-server", "--stdio"]);
  await args("both-app-first", ["a", "app-server", "b", "agent-server", "c"]);
  await args("both-agent-first", ["a", "agent-server", "b", "app-server", "c"]);
  await args("twice", ["a", "app-server", "app-server"]);
  await args("other-case", ["App-Server"]);
  await args("with-dashes", ["--app-server"]);
  await args("inside-a-word", ["x-app-server", "app-server-x"]);
  await args("blank-behind", ["app-server "]);
  await args("kept-as-they-are", ["", "two words", "--flag=a b", "storage-migrate", "app-server"]);
  await args("no-cwd", ["app-server"]);
  await args("empty-cwd", ["app-server"], { cwd: "" });
  await take("args", "empty-program", { command: { command: "", args: ["app-server"] } }, good);
  // The environments.
  await env("none-given", undefined, undefined);
  await env("base-alone", { FROM_BASE: "base", SHARED: "base" }, undefined);
  await env("base-empty", {}, undefined);
  await env("base-empty-command-given", {}, { SHARED: "command" });
  await env("command-alone", undefined, { FROM_COMMAND: "command", SHARED: "command" });
  await env("command-empty", { SHARED: "base" }, {});
  await env("empty-value-wins", { SHARED: "base" }, { SHARED: "" });
  await take("difference", "command-takes-a-variable-away", { command: { ...COMMAND, env: { SHARED: undefined } }, env: { SHARED: "base" } }, good);
  // The reports that are read.
  await report("good", changed({}));
  await report("nothing-applied", changed({ applied: [] }));
  await report("with-a-backup", changed({ backupPath: "/data/backup/0020" }));
  await report("empty-backup-path", changed({ backupPath: "" }));
  await report("skipped", changed({ backupSkipped: true }));
  await report("another-order", JSON.stringify({ backupSkipped: true, backupPath: "/b", applied: ["x"], kind: GOOD.kind, version: 1 }));
  await report("blanks-around", ` \t\r\n${changed({})}\r\n \t`);
  await report("version-1.0", changed({}).replace('"version":1', '"version":1.0'));
  await report("version-1e0", changed({}).replace('"version":1', '"version":1e0'));
  await report("member-twice", changed({}).replace('"backupSkipped":false', '"backupSkipped":false,"backupSkipped":true'));
  await report("letters", changed({ applied: ["\u00e9\u4e2d", ""], backupPath: "/data/\u00e9 x" }));
  await report("with-an-error-stream", changed({}), { stderr: "invented: a warning\n" });
  await take("difference", "half-a-pair", { command: COMMAND }, { stdout: changed({}).replace("0020", "\\ud834") });
  // The reports that are refused.
  await report("empty", "");
  await report("blank", "\n");
  await report("no-json", "storage migrated\n");
  await report("line-in-front", `a line\n${changed({})}`);
  await report("line-behind", `${changed({})}\na line`);
  await report("two-reports", `${changed({})}\n${changed({})}\n`);
  await report("mark-of-order-in-front", `\ufeff${changed({})}`);
  await report("cut", changed({}).slice(0, -1));
  await report("null", "null");
  await report("array", `[${changed({})}]`);
  await report("number", "1");
  await report("version-2", changed({ version: 2 }));
  await report("version-text", changed({ version: "1" }));
  await report("version-true", changed({ version: true }));
  await report("no-version", changed({ version: undefined }));
  await report("other-kind", changed({ kind: "storage-migrate" }));
  await report("no-kind", changed({ kind: undefined }));
  await report("no-applied", changed({ applied: undefined }));
  await report("applied-null", changed({ applied: null }));
  await report("applied-text", changed({ applied: "0020" }));
  await report("applied-number-inside", changed({ applied: ["0020", 21] }));
  await report("applied-null-inside", changed({ applied: [null] }));
  await report("backup-path-null", changed({ backupPath: null }));
  await report("backup-path-number", changed({ backupPath: 1 }));
  await report("no-backup-skipped", changed({ backupSkipped: undefined }));
  await report("backup-skipped-null", changed({ backupSkipped: null }));
  await report("backup-skipped-text", changed({ backupSkipped: "false" }));
  await report("backup-skipped-number", changed({ backupSkipped: 0 }));
  await report("unknown-member-null", changed({ extra: null }));
  await report("snake-case-member", changed({ backup_path: "/b" }));
  await report("member-proto", changed({}).replace("{", '{"__proto__":{},'));
  // The child that failed. A good report on its output does not save it.
  await failed("exit-1-with-a-good-report", { message: "invented: exit", code: 1, killed: false, signal: null }, good);
  await failed("exit-1-with-an-error-stream", { message: "invented: exit", code: 1, killed: false, signal: null }, { stdout: "", stderr: "invented: locked\n" });
  await failed("signal", { message: "invented: signal", code: null, killed: false, signal: "SIGKILL" });
  await failed("not-found", { message: "invented: not found", code: "ENOENT", errno: -2, syscall: "spawn" });
  await failed("no-right", { message: "invented: no right", code: "EACCES", errno: -13, syscall: "spawn" });
  await failed("too-much-output", { message: "invented: too much", code: "ERR_CHILD_PROCESS_STDIO_MAXBUFFER" }, { stdout: "{" });
};

const ascii = (row) => JSON.stringify(row, (_, value) => value === undefined ? "@UNDEFINED@" : value)
  .replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);

await small();
const plain = rows[1];
if (plain.calls.length !== 1 || plain.calls[0].program !== COMMAND.command) {
  throw new Error("the double has not taken the call of the plain case");
}
if (process.argv[2] === "small") {
  for (const row of rows.slice(1)) {
    console.log(row.kind, row.name, "calls", row.calls.length, "args", JSON.stringify(row.calls[0]?.args),
      "options", JSON.stringify(row.calls[0]?.options), "outcome", JSON.stringify(row.outcome));
  }
} else if (process.argv[2] === "record") {
  await rest();
  const out = fileURLToPath(new URL("./startup_storage_probe.out", import.meta.url));
  if (existsSync(out)) throw new Error("the record exists and is written once");
  const names = new Set(rows.map((row) => `${row.kind}/${row.name}`));
  if (names.size !== rows.length) throw new Error("two rows have one name");
  const text = `${rows.map(ascii).join("\n")}\n`;
  if (/\/home|\/media/.test(text)) throw new Error("a path of the machine stands in the record");
  writeFileSync(out, text);
  const kinds = {};
  for (const row of rows) kinds[row.kind] = (kinds[row.kind] ?? 0) + 1;
  console.log(`rows ${rows.length} ${JSON.stringify(kinds)}`);
} else {
  throw new Error("small or record");
}

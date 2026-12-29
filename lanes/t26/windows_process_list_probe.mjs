// Rows of the original for process/windowsProcessListAsync.ts on systems that are not win32.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/windows_process_list_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/windows_process_list_probe.mjs record
//
// No program is started: a double stands in the place of node:child_process. The script stops before
// its first case when the double was not taken. The row `control` is win32, whose call shows that the
// double is the one that is asked. The process and its start are invented.
import { existsSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./windows_process_list_probe.out", import.meta.url));
const taken = existsSync(out);

let calls = [];
let script = () => {
  throw new Error("no answer is scripted");
};
let doubled = false;
globalThis.execFileDouble = (program, args, options, done) => {
  calls.push(program);
  script(done);
};
registerHooks({
  resolve: (specifier, context, next) => {
    if (specifier !== "node:child_process" || !context.parentURL?.endsWith("/windowsProcessListAsync.ts")) return next(specifier, context);
    doubled = true;
    return { url: "data:text/javascript,export const execFile = globalThis.execFileDouble;", format: "module", shortCircuit: true };
  },
});
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/process/windowsProcessListAsync.ts`);
if (!doubled) throw new Error("the double was not taken");

const rows = [{ kind: "meta", node: process.version }];
const real = process.platform;
const ask = async (kind, platform, work) => {
  calls = [];
  let warnings = 0;
  const options = { log: { warn: () => (warnings += 1) } };
  Object.defineProperty(process, "platform", { value: platform });
  const answer = await work(options);
  Object.defineProperty(process, "platform", { value: real });
  rows.push({ kind, platform, answer, calls: calls.length, warnings });
};

const identity = { pid: 4242, parentPid: 1, startTime: "windows-utc-us:1" };
const verify = (options) => original.verifyWindowsProcessIdentityAsync(identity, 1000, options);
script = (done) => done(null, "4242 1 621355968000000010\r\n", "");
await ask("control", "win32", verify);
for (const platform of ["aix", "android", "cygwin", "darwin", "freebsd", "haiku", "linux", "netbsd", "openbsd", "sunos"]) await ask("verify", platform, verify);

script = (done) => done(Object.assign(new Error("invented"), { code: "ENOENT" }), "", "");
await ask("read-first", "linux", original.readWindowsProcessListAsync);
await ask("read-again", "linux", original.readWindowsProcessListAsync);
await ask("read-again", "darwin", original.readWindowsProcessListAsync);

const lines = rows.map((row) => JSON.stringify(row));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\/|[\u007f-\uffff]/.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  for (const at of [1, 2, 12, 13]) console.log(lines[at]);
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

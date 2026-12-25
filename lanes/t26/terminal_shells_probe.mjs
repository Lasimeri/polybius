// Rows of the original for system/integratedTerminalShells.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/terminal_shells_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/terminal_shells_probe.mjs record
//
// The environment is invented and the check of a path is a double: no file is touched. The row
// `control` is win32, whose calls show that the double is the one that is asked.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./terminal_shells_probe.out", import.meta.url));
const taken = existsSync(out);
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const { listIntegratedTerminalShellOptions } = await import(`${SERVICES}/system/integratedTerminalShells.ts`);
const rows = [{ kind: "meta", node: process.version }];

const env = { ComSpec: "C:\\invented\\cmd.exe", PATH: "C:\\invented\\cmd;D:\\other", PATHEXT: ".EXE" };
const ask = (kind, platform) => {
  const calls = [];
  const answer = listIntegratedTerminalShellOptions({ env, platform, isExecutable: (path) => (calls.push(path), true) });
  rows.push({ kind, platform, answer, calls: calls.length });
};
ask("control", "win32");
for (const platform of ["aix", "android", "cygwin", "darwin", "freebsd", "haiku", "linux", "netbsd", "openbsd", "sunos"]) ask("platform", platform);

const lines = rows.map((row) => JSON.stringify(row));
const leaks = lines.filter((line) => /1TB|\/home\b|\/media\/|[\u007f-\uffff]/.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}`;
if (process.argv[2] === "small") {
  console.log(lines[1]);
  console.log(lines[2]);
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

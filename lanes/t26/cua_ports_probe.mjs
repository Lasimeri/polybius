// Rows of the original for packages/zcode-cua/broker-ports.js and for the two contracts
// cua-permission-broker/{cuaPermissionService,cuaPipSession}.ts.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/cua_ports_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/cua_ports_probe.mjs record
//
// `available`: the answer of isCuaPermissionStatusAvailable; a row without `result` is undefined.
// `capture`: the answer of shouldRunCuaScreenCaptureProbe; a missing member is undefined.
// `descriptor`: a contract's descriptor and the names its module exports; `same` says that the two
// functions of cuaPermissionService.ts are those of broker-ports.js.
// Two functions that only compare are called. Nothing is started, read or asked for.
import { existsSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

await import("../t23/node_ts_hooks.mjs");
const out = fileURLToPath(new URL("./cua_ports_probe.out", import.meta.url));
const taken = existsSync(out);
const packages = new URL("../../../ref/ZCodium-build/packages/", import.meta.url);
const ports = await import(new URL("zcode-cua/broker-ports.js", packages).href);
const small = process.argv[2] === "small";

const rows = [{ kind: "meta", node: process.version }];
const status = { grantOwner: null, accessibility: "granted", screenRecording: "denied" };
const results = [
  ["undefined", undefined],
  ["null", null],
  ["status-true", { available: true, ...status }],
  ["status-false", { available: false, ...status }],
  ["status-absent", status],
  ["unavailable", { available: false, reason: "not here" }],
  ["unavailable-true", { available: true, reason: "not here" }],
];
for (const [name, result] of small ? results.slice(0, 3) : results) {
  rows.push({ kind: "available", case: name, result, answer: ports.isCuaPermissionStatusAvailable(result) });
}
const states = [undefined, "granted", "stale", "denied", "unknown"];
const options = [undefined, {}, { probeScreenCapture: true }, { probeScreenCapture: false }];
for (const state of small ? states.slice(0, 2) : states) {
  for (const option of small ? options.slice(0, 1) : options) {
    rows.push({ kind: "capture", state, options: option, answer: ports.shouldRunCuaScreenCaptureProbe(state, option) });
  }
}
for (const [file, name] of [
  ["cua-permission-broker/cuaPermissionService.ts", "ICuaPermissionService"],
  ["cua-permission-broker/cuaPipSession.ts", "ICuaPipSessionService"],
]) {
  const contract = await import(new URL(`services/src/${file}`, packages).href);
  const same = Object.keys(ports).filter((key) => contract[key] === ports[key]);
  rows.push({ kind: "descriptor", file, name, values: Object.keys(contract), same, descriptor: contract[name] });
}

const lines = rows.map((row) => JSON.stringify(row).replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`));
const leaks = lines.filter((line) => /1TB|home|\/media\//i.test(line)).length;
const summary = `rows ${rows.length}, leaks ${leaks}, longest ${Math.max(...lines.map(({ length }) => length))}`;
if (small) {
  console.log(lines.join("\n"));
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

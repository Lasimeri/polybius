// What node's os.tmpdir() answers for the variables TMPDIR, TMP and TEMP. Pure: it asks the
// function and writes nothing below the answer.
//
// Run:    HOME=$PWD/lanes/t23/scratch/home /usr/bin/node lanes/t23/os_tmpdir_probe.mjs
//         (a few cases, their fields on the terminal, no record)
// Record: the same line with the argument `record`; writes os_tmpdir_probe.out beside this file.
//
// node 26.15.0; 24.14.0, which the original pins, is not measured. Each case sets the three
// variables in this process (absent = deleted), so a row holds no fact of the machine.
import { writeFileSync } from "node:fs";
import os from "node:os";
import { fileURLToPath } from "node:url";

const NAMES = ["TMPDIR", "TMP", "TEMP"];

function ask(env) {
  for (const name of NAMES) {
    if (Object.hasOwn(env, name)) process.env[name] = env[name];
    else delete process.env[name];
  }
  return { type: "tmpdir", env, answer: os.tmpdir() };
}

// Each variable absent, empty and set: 27 cases.
function matrix() {
  const cases = [];
  const states = [undefined, "", "set"];
  for (const first of states)
    for (const second of states)
      for (const third of states) {
        const env = {};
        for (const [index, state] of [first, second, third].entries())
          if (state !== undefined) env[NAMES[index]] = state === "" ? "" : `/v/${index + 1}`;
        cases.push(env);
      }
  return cases;
}

// The shapes of one value, in each variable alone.
const SHAPES = ["/v/one/", "/v/one//", "/", "//", "///", "v", "v/", "./", " ", "/v/a b/", "/v/\u00e9/", "\\v\\"];
const shapes = NAMES.flatMap((name) => SHAPES.map((value) => ({ [name]: value })));

const small = [
  {},
  { TMPDIR: "" },
  { TMPDIR: "", TMP: "/v/2" },
  { TMP: "", TEMP: "/v/3" },
  { TMPDIR: "/v/one/" },
  { TMPDIR: "/v/one//" },
  { TMPDIR: "/" },
  { TMPDIR: "//" },
];

if (process.argv[2] === "record") {
  const rows = [
    { type: "meta", node: process.versions.node, notMeasured: "24.14.0", os: "linux" },
    ...[...matrix(), ...shapes].map(ask),
  ];
  const ascii = (text) =>
    text.replace(/[\u007f-\uffff]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).padStart(4, "0")}`);
  writeFileSync(
    fileURLToPath(new URL("./os_tmpdir_probe.out", import.meta.url)),
    `${rows.map((row) => ascii(JSON.stringify(row))).join("\n")}\n`,
  );
  console.log(`rows ${rows.length}`);
} else {
  for (const env of small) {
    const row = ask(env);
    console.log("env", JSON.stringify(row.env), "answer", row.answer);
  }
}

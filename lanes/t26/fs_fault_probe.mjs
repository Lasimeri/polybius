// Rows of the original for fs/fsFaultInjection.ts: the rules as the environment holds them, steps of
// checks on one injector each, and the gate of the environment.
// node 26.15.0; 24.14.0, which the original pins, is not measured.
//
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/fs_fault_probe.mjs small
//   HOME=$PWD/lanes/t26/scratch/home /usr/bin/node lanes/t26/fs_fault_probe.mjs record
//
// Every path is invented. The time of a hit is written as its form: true when it is an ISO time.
// The environment of the `env` rows is handed in; the script reads and sets no variable.
import { existsSync, writeFileSync } from "node:fs";

await import("../t23/node_ts_hooks.mjs");
const SERVICES = "/path/to/polybius-dev/ref/ZCodium-build/packages/services/src";
const original = await import(`${SERVICES}/fs/fsFaultInjection.ts`);
const ISO = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/;
const rows = [
  { kind: "meta", node: process.version },
  { kind: "constants", values: [original.ZCODE_E2E_FS_FAULTS_ENV, original.ZCODE_E2E_FS_FAULTS_ALLOW_ENV] },
];

// Raw values that are refused, or taken without a step.
const rule = (more) => JSON.stringify([{ id: "r", code: "EIO", ...more }]);
const raws = [
  "", " ", "{", "{}", "[", "[1,]", "nope", "null", "1", "\"a\"", "[]", "[null]", "[1]", "[[]]", "[\"a\"]", "[{}]",
  "[{\"id\":\"\"}]", "[{\"id\":\" \"}]", "[{\"id\":5}]", "[{\"id\":\"a\"}]", "[{\"id\":\"a\",\"code\":null}]",
  "[{\"code\":\"EIO\"}]", "[{\"id\":\"a\",\"code\":\"EIO\"},{\"id\":\"b\"}]", "[{\"id\":\"a\",\"code\":\"EIO\"},7]",
  rule({}), rule({ operations: null }), rule({ operations: "open" }), rule({ operations: [] }), rule({ operations: ["open", "x"] }),
  rule({ operations: [5] }), rule({ operations: [null] }), rule({ operations: [{}] }), rule({ operations: [[1, 2]] }),
  rule({ operations: ["Open"] }), rule({ operations: ["any", "any"] }),
  rule({ maxMatches: -1 }), rule({ maxMatches: 1.5 }), rule({ maxMatches: "1" }), rule({ maxMatches: null }), rule({ maxMatches: 2 }),
  "[{\"id\":\"r\",\"code\":\"EIO\",\"maxMatches\":2.0}]", "[{\"id\":\"r\",\"code\":\"EIO\",\"maxMatches\":1e3}]",
  rule({ pathIncludes: 5 }), rule({ pathIncludes: null }), rule({ pathEndsWith: [] }), rule({ pathRegex: 5 }), rule({ message: 5 }),
  rule({ pathRegex: "(" }), rule({ pathRegex: "[" }), rule({ pathRegex: "a{2,1}" }), rule({ pathRegex: "\\" }), rule({ pathRegex: "*" }),
  rule({ pathRegex: "a", unknown: true }), rule({ operations: [], maxMatches: -1 }), rule({ maxMatches: -1, pathRegex: "(" }),
];
const attempt = (run) => {
  try {
    return { value: run() };
  } catch (error) {
    return { error: error.message };
  }
};
for (const raw of raws) {
  rows.push({
    kind: "raw", raw,
    answer: attempt(() => original.createFsFaultInjector(original.parseFsFaultRulesFromEnvValue(raw)).isEnabled()),
  });
}

// Steps: a check, or "reset".
const check = (operation, path) => ({ operation, path });
const file = "/w/store/session.json";
const cases = [
  ["no-rules", [], [check("open", file)]],
  ["by-operation-and-path", [{ id: "one", code: "ENOSPC", operations: ["writeFile"], pathIncludes: "\\store\\" }],
    [check("rename", file), check("writeFile", file), check("writeFile", file)]],
  ["once-when-nothing-is-said", [{ id: "two", code: "EACCES", operations: ["writeFile"], pathEndsWith: "/session.json" }],
    [check("writeFile", "/w/store/session.json.bak"), check("writeFile", file), check("writeFile", file), "reset", check("writeFile", file)]],
  ["without-a-limit", [{ id: "three", code: "ENOSPC", maxMatches: 0, operations: ["rename"], pathRegex: "/work/.+\\.part$" }],
    [0, 1, 2].map((it) => check("rename", `/w/work/file-${it}.part`))],
  ["twice", [{ id: " four ", code: " EIO ", maxMatches: 2 }], [check("open", "a"), check("stat", "b"), check("rm", "c")]],
  ["the-first-that-is-left", [{ id: "a", code: "EIO" }, { id: "b", code: "EPERM", message: "said so" }],
    [check("open", "x"), check("open", "x"), check("open", "x")]],
  ["an-empty-message", [{ id: "a", code: "EIO", message: "" }], [check("mkdir", "x")]],
  ["empty-patterns", [{ id: "a", code: "EIO", pathIncludes: "", pathEndsWith: "", pathRegex: "" }], [check("readdir", "")]],
  ["backslashes-in-the-path", [{ id: "a", code: "EIO", pathIncludes: "/b/", pathEndsWith: "\\c" }], [check("readFile", "C:\\b\\c")]],
  ["backslashes-in-the-regex", [{ id: "a", code: "EIO", pathRegex: "\\\\b" }], [check("readFile", "C:\\b\\c")]],
  ["all-patterns-must-match", [{ id: "a", code: "EIO", pathIncludes: "b", pathRegex: "^c" }], [check("sqliteOpen", "bc"), check("sqliteRun", "cb")]],
  ["any-beside-another", [{ id: "a", code: "EIO", maxMatches: 0, operations: ["open", "any"] }], [check("appendFile", "x"), check("createWriteStream", "x")]],
  ["the-check-asks-for-any", [{ id: "a", code: "EIO", operations: ["open"] }], [check("any", "x")]],
];
for (const [name, rules, steps] of cases) {
  const injector = original.createFsFaultInjector(rules);
  const answers = steps.map((step) => {
    let thrown = null;
    if (step === "reset") injector.reset();
    else {
      try {
        injector.maybeThrow(step);
      } catch (error) {
        thrown = {
          message: error.message, code: error.code, path: error.path, syscall: error.syscall, id: error.zcodeFsFaultId,
          injected: original.isInjectedFsFaultError(error),
        };
      }
    }
    const hits = injector.getHits().map((hit) => ({ ...hit, matchedAt: ISO.test(hit.matchedAt) }));
    return { step, thrown, hits };
  });
  rows.push({ kind: "steps", name, rules, enabled: injector.isEnabled(), answers });
}

// The gate of the environment.
const RULES = rule({});
const [FAULTS, ALLOW] = rows[1].values;
for (const env of [
  {}, { [FAULTS]: RULES }, { [FAULTS]: RULES, ZCODE_ENV: "production" }, { [FAULTS]: RULES, ZCODE_ENV: "test" },
  { [FAULTS]: RULES, ZCODE_ENV: "TEST" }, { [FAULTS]: RULES, ZCODE_ENV: "production", [ALLOW]: "1" },
  { [FAULTS]: RULES, [ALLOW]: "1" }, { [FAULTS]: RULES, [ALLOW]: "true" }, { [FAULTS]: RULES, NODE_ENV: "test" },
  { [FAULTS]: "", ZCODE_ENV: "test" }, { [FAULTS]: " \n", ZCODE_ENV: "test" }, { [FAULTS]: ` ${RULES}\n`, ZCODE_ENV: "test" },
  { [FAULTS]: "{" }, { [FAULTS]: "{", ZCODE_ENV: "test" }, { [FAULTS]: "[]", ZCODE_ENV: "test" }, { ZCODE_ENV: "test", [ALLOW]: "1" },
]) {
  rows.push({ kind: "env", env, answer: attempt(() => original.createFsFaultInjectorFromEnv(env).isEnabled()) });
}

const out = new URL("fs_fault_probe.out", import.meta.url);
if (process.argv[2] === "small") {
  for (const row of rows.filter((it) => it.kind === "raw" && it.answer.error)) console.log(JSON.stringify(row.answer.error));
  console.log(JSON.stringify(rows.find((it) => it.name === "twice").answers.at(-1)));
} else if (process.argv[2] === "record" && !existsSync(out)) {
  writeFileSync(out, `${rows.map((row) => JSON.stringify(row)).join("\n")}\n`);
  console.log(`${rows.length} rows`);
} else {
  console.log("nothing written: say small or record, and a record is written once");
}
